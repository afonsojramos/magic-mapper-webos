use super::*;

pub(super) const GESTURES: [(&str, &str, &str); 3] = [
    ("short", "Single press", "Press once"),
    ("long", "Long press", "Hold for more than 1 second"),
    ("double", "Double press", "Press twice within 300 ms"),
];

pub(super) fn gestures(binding: &Value) -> bool {
    GESTURES
        .iter()
        .any(|(key, _, _)| binding.get(key).is_some())
}

fn gesture<'a>(binding: &'a Value, key: &str) -> &'a Value {
    if gestures(binding) {
        &binding[key]
    } else if key == "short" {
        binding
    } else {
        &Value::Null
    }
}

fn actions(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        Value::Null => &[],
        item => std::slice::from_ref(item),
    }
}

fn rule_action(mut action: Value, app: Option<&str>) -> Value {
    // The disabled shorthand is only legal as an entire legacy binding.
    if action == "disabled" {
        action = json!({"function":"disabled","inputs":{}});
    }
    if let Some(app) = app {
        action["appId"] = json!(app);
    }
    action
}

#[derive(Clone, Debug, Default)]
enum Rule {
    #[default]
    Whole,
    Item(usize),
    Add(String),
}

// Only the panel that changes the editing scope owns it. Back automatically
// restores the enclosing scope, including through app and button pickers.
#[derive(Clone, Debug, Default)]
pub(super) struct Scope {
    gesture: usize,
    rule: Rule,
}

impl Scope {
    fn current<'a>(&self, binding: &'a Value) -> &'a Value {
        let value = gesture(binding, GESTURES[self.gesture].0);
        match self.rule {
            Rule::Whole => value,
            Rule::Item(index) => &actions(value)[index],
            Rule::Add(_) => &Value::Null,
        }
    }

    fn change(&self, binding: &Value, replacement: Option<Value>) -> Option<Value> {
        let key = GESTURES[self.gesture].0;
        let old = gesture(binding, key);
        let mut next = replacement;
        if !matches!(self.rule, Rule::Whole) {
            let mut items = actions(old).to_vec();
            match &self.rule {
                Rule::Item(i) => match next {
                    Some(action) => {
                        items[*i] = rule_action(action, items[*i]["appId"].as_str());
                    }
                    None => {
                        items.remove(*i);
                    }
                },
                Rule::Add(app) => {
                    let action =
                        rule_action(next.expect("A new rule requires an action"), Some(app));
                    // A simple button becomes the default for other apps. Existing
                    // sequences retain their unconditional steps and order.
                    if !old.is_null() && !old.is_array() && old.get("appId").is_none() {
                        items[0] = rule_action(old.clone(), Some("!"));
                    }
                    // The engine resolves fallback in order, at the point it occurs.
                    let at = items
                        .iter()
                        .position(|v| v["appId"] == "!")
                        .unwrap_or(items.len());
                    items.insert(at, action);
                }
                Rule::Whole => unreachable!(),
            }
            next = match items.len() {
                0 => None,
                1 if !old.is_array() => items.pop(),
                _ => Some(Value::Array(items)),
            };
        }
        if !gestures(binding) && key == "short" {
            return next;
        }
        let mut map = if gestures(binding) {
            binding.clone()
        } else if binding.is_null() {
            json!({})
        } else {
            json!({"short":binding})
        };
        if let Some(value) = next {
            map[key] = value;
        } else {
            map.as_object_mut()?.remove(key);
        }
        (!map.as_object()?.is_empty()).then_some(map)
    }
}

impl Model {
    pub(super) fn scope(&self) -> Scope {
        self.panels
            .iter()
            .rev()
            .find_map(|p| p.scope.clone())
            .unwrap_or_default()
    }

    pub(super) fn current_action(&self) -> &Value {
        self.scope().current(&self.status["config"][&self.source])
    }

    pub(super) fn save(&mut self, action: Option<Value>) {
        let previous = &self.status["config"][&self.source];
        let binding = self.scope().change(previous, action);
        if let Some(value) = &binding
            && let Err(error) = Config::parse(&json!({&self.source:value}))
        {
            self.error = error;
            return;
        }
        self.request(Request::Configure(
            json!({"key":self.source,"previous":previous,"binding":binding}),
        ));
    }

    pub(super) fn context_label(&self) -> String {
        self.context_for(&self.scope())
    }

    pub(super) fn context_for(&self, scope: &Scope) -> String {
        let mut title = format!("{} · {}", label(&self.source), GESTURES[scope.gesture].1);
        let app = match &scope.rule {
            Rule::Whole => None,
            Rule::Add(app) => Some(app.as_str()),
            Rule::Item(_) => scope.current(&self.status["config"][&self.source])["appId"].as_str(),
        };
        if let Some(app) = app {
            title.push_str(" · ");
            title.push_str(if app == "!" { "Default action" } else { app });
        }
        title
    }

    pub(super) fn extra_rows(&self, rows: &mut Vec<Row>, scope: &Scope, include_rules: bool) {
        if scope.gesture == 0 {
            for (index, &(key, title, hint)) in GESTURES.iter().enumerate().skip(1) {
                let value = gesture(&self.status["config"][&self.source], key);
                let detail = if value.is_null() {
                    hint.to_owned()
                } else {
                    describe(value)
                };
                rows.push(Row::new(title, detail, Op::Gesture(index)));
            }
        }
        if include_rules {
            rows.push(Row::new(
                "App rules",
                "Choose what happens in each app.",
                Op::Rules,
            ));
        }
    }

    pub(super) fn edit(&mut self, key: &str) {
        self.source = key.to_owned();
        self.edit_gesture(0);
    }

    pub(super) fn edit_gesture(&mut self, index: usize) {
        let scope = Scope {
            gesture: index,
            rule: Rule::Whole,
        };
        let binding = &self.status["config"][&self.source];
        let value = scope.current(binding);
        if value.is_null() && index != 0 {
            self.action_choices(scope, true);
            return;
        }
        let custom = value.is_array() || value.get("appId").is_some();
        let title = if index == 0 {
            label(&self.source)
        } else {
            GESTURES[index].1.into()
        };
        let eyebrow = if index == 0 {
            code(&self.source)
                .map(|n| format!("Key {n}"))
                .unwrap_or_else(|| "Remote button".into())
        } else {
            label(&self.source)
        };
        if index == 0 && !self.launcher {
            let mut rows = Vec::new();
            for (i, &(key, name, _)) in GESTURES.iter().enumerate() {
                let action = gesture(binding, key);
                let detail = if action.is_null() {
                    "Not set".into()
                } else {
                    describe(action)
                };
                let op = if i != 0 {
                    Op::Gesture(i)
                } else if custom {
                    Op::ConfirmReplacement
                } else {
                    Op::Categories
                };
                rows.push(Row::new(name, detail, op));
            }
            rows.push(Row::new("App rules", "", Op::Rules));
            if !value.is_null() {
                rows.push(Row::new(
                    "Restore default action",
                    "",
                    if custom || binding.get("long").is_some() || binding.get("double").is_some() {
                        Op::ConfirmRestore
                    } else {
                        Op::Restore
                    },
                ));
            }
            let mut panel = Panel::new(&eyebrow, &title, "", rows);
            panel.scope = Some(scope);
            self.panels.push(panel);
            return;
        }
        let hint = if value.is_null() {
            "Single press uses the original button.".into()
        } else {
            describe(value)
        };
        let mut rows = vec![];
        if custom {
            rows.push(Row::new(
                "App rules",
                "Change one action without replacing the others.",
                Op::Rules,
            ));
            rows.push(Row::new(
                "Replace all actions",
                GESTURES[index].1,
                Op::ConfirmReplacement,
            ));
        } else {
            rows.push(Row::new("Change action", GESTURES[index].1, Op::Categories));
        }
        if !value.is_null() {
            rows.push(Row::new(
                "Restore default action",
                format!("Remove this {} mapping", GESTURES[index].1.to_lowercase()),
                if custom {
                    Op::ConfirmRestore
                } else {
                    Op::Restore
                },
            ));
        }
        self.extra_rows(&mut rows, &scope, !custom);
        let mut panel = Panel::new(&eyebrow, &title, &hint, rows);
        panel.scope = Some(scope);
        self.panels.push(panel);
    }

    pub(super) fn app_rules(&mut self) {
        let value = self.current_action();
        let items = actions(value);
        let simple = !value.is_null() && !value.is_array() && value.get("appId").is_none();
        let mut rows = vec![Row::new(
            "Choose an app",
            "Set an action while that app is open.",
            Op::PickApp,
        )];
        let fallback = items
            .iter()
            .position(|v| v["appId"] == "!")
            .or(simple.then_some(0));
        if let Some(i) = fallback {
            rows.push(Row::new(
                "Default action",
                describe(&items[i]),
                Op::EditRule(i),
            ));
        }
        for (i, item) in items.iter().enumerate() {
            if Some(i) == fallback {
                continue;
            }
            let title = match item["appId"].as_str() {
                Some("!") => "Default action",
                Some(name) => name,
                None => "Every app",
            };
            rows.push(Row::new(title, describe(item), Op::EditRule(i)));
        }
        let hint = if simple {
            "Adding an app keeps the current action for other apps."
        } else if items.iter().any(|item| item.get("appId").is_none()) {
            "Actions marked “Every app” also run when an app rule matches."
        } else if fallback.is_some() {
            "The default action runs when the current app is known and no earlier rule matches."
        } else {
            "Without a matching app rule, the button keeps its usual behavior."
        };
        self.panels
            .push(Panel::new(&self.context_label(), "App rules", hint, rows));
    }

    pub(super) fn add_rule(&mut self, app: String) {
        if let Some(i) = actions(self.current_action())
            .iter()
            .position(|v| v["appId"] == app)
        {
            self.edit_rule(i);
        } else {
            self.action_choices(
                Scope {
                    gesture: self.scope().gesture,
                    rule: Rule::Add(app),
                },
                false,
            );
        }
    }

    pub(super) fn edit_rule(&mut self, index: usize) {
        let scope = Scope {
            gesture: self.scope().gesture,
            rule: Rule::Item(index),
        };
        let item = scope.current(&self.status["config"][&self.source]);
        let title = match item["appId"].as_str() {
            Some("!") => "Default action",
            Some(name) => name,
            None if !self.current_action().is_array() => "Default action",
            None => "Every app",
        };
        let mut panel = Panel::new(
            &self.context_label(),
            title,
            &describe(item),
            vec![
                Row::new("Change action", "Only this rule changes.", Op::Categories),
                Row::new("Remove rule", "Keep the other actions.", Op::Restore),
            ],
        );
        panel.scope = Some(scope);
        self.panels.push(panel);
    }
}
