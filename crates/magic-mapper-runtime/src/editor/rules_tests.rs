use super::*;

fn open(binding: Value) -> Model {
    let mut m = Model::new();
    m.next.take();
    m.complete(
        Request::Status,
        Ok(json!({"status":{"installed":true,"active":true,"config":{"red":binding}}})),
    );
    m.select(2);
    m.activate();
    assert_eq!(m.panels.last().unwrap().eyebrow, "KEY 398");
    m
}

fn choose(m: &mut Model, titles: &[&str]) {
    for title in titles {
        let p = m.panels.last().unwrap();
        let i = p
            .rows
            .iter()
            .position(|row| row.title == *title)
            .unwrap_or_else(|| panic!("Missing {title} on {}", p.title));
        m.select(i);
        m.activate();
    }
}

fn binding(m: &mut Model) -> Value {
    let Some(Request::Configure(edit)) = m.next.take() else {
        panic!("Missing edit: {}", m.error)
    };
    assert_eq!(edit["key"], "red");
    assert_eq!(edit["previous"], m.status["config"]["red"]);
    edit["binding"].clone()
}

fn apps(m: &mut Model) {
    let req = m.next.take().unwrap();
    assert!(matches!(req, Request::Apps));
    m.complete(req,Ok(json!({"apps":[{},{"id":"!"},{"id":"youtube","title":"YouTube"},{"id":"netflix","title":"Netflix"}]})));
    assert_eq!(m.panels.last().unwrap().rows.len(), 2);
}

#[test]
fn legacy_short_is_preserved_when_adding_and_removing_gestures() {
    let short = json!({"function":"screen_off","appId":"youtube"});
    let mut m = open(short.clone());
    choose(&mut m, &["Long press", "Everyday actions", "Disable it"]);
    let both = binding(&mut m);
    assert_eq!(both, json!({"short":short,"long":"disabled"}));
    let mut m = open(both.clone());
    choose(
        &mut m,
        &[
            "Double press",
            "Picture & screen",
            "Turn the screen off",
            "Save action",
        ],
    );
    let all = binding(&mut m);
    assert_eq!(
        all,
        json!({"short":short,"long":"disabled","double":{"function":"screen_off","inputs":{}}})
    );
    let mut m = open(all.clone());
    for name in ["Single press", "Long press", "Double press"] {
        assert!(m.main[2].detail.contains(name));
    }
    choose(&mut m, &["Double press", "Restore default action"]);
    assert_eq!(binding(&mut m), both);
    let mut m = open(both);
    choose(&mut m, &["Restore default action"]);
    m.activate();
    assert!(m.next.is_none());
    choose(
        &mut m,
        &["Restore default action", "Restore default action"],
    );
    let only_long = binding(&mut m);
    assert_eq!(only_long, json!({"long":"disabled"}));
    let mut m = open(only_long);
    choose(&mut m, &["Long press", "Restore default action"]);
    assert!(binding(&mut m).is_null());
}

#[test]
fn app_rule_uses_distinct_foreground_and_destination_apps() {
    let mut m = open(json!("disabled"));
    choose(&mut m, &["App rules", "Choose an app"]);
    apps(&mut m);
    choose(&mut m, &["YouTube", "Everyday actions", "Open an app"]);
    apps(&mut m);
    choose(&mut m, &["Netflix", "Save action"]);
    assert_eq!(
        binding(&mut m),
        json!([
            {"appId":"youtube","function":"launch_app","inputs":{"app_id":"netflix","app_title":"Netflix"}},
            {"appId":"!","function":"disabled","inputs":{}}
        ])
    );
}

#[test]
fn replacement_and_removal_target_one_sequence_item_only() {
    let all = json!({"short":"disabled","double":"disabled","long":[
        {"function":"screen_off","appId":"youtube"},
        {"function":"set_oled_backlight","inputs":{"backlight":37},"appId":"youtube"},
        {"function":"screen_off"},
        {"function":"screen_off","appId":"!"}
    ]});
    let mut m = open(all.clone());
    choose(&mut m, &["Long press", "App rules"]);
    m.select(3);
    m.activate();
    choose(
        &mut m,
        &["Change action", "Picture & screen", "Set OLED light"],
    );
    assert_eq!(m.inputs["backlight"], 37);
    m.move_focus(1, 0);
    choose(&mut m, &["Save action"]);
    let mut expected = all.clone();
    expected["long"][1]["inputs"] = json!({"backlight":38,"notifications":true});
    assert_eq!(binding(&mut m), expected);
    let mut m = open(all.clone());
    choose(
        &mut m,
        &[
            "Long press",
            "App rules",
            "Every app",
            "Change action",
            "Everyday actions",
            "Disable it",
        ],
    );
    let mut expected = all.clone();
    expected["long"][2] = json!({"function":"disabled","inputs":{}});
    assert_eq!(binding(&mut m), expected);
    let mut m = open(all.clone());
    choose(
        &mut m,
        &["Long press", "App rules", "youtube", "Remove rule"],
    );
    let mut expected = all;
    expected["long"].as_array_mut().unwrap().remove(0);
    assert_eq!(binding(&mut m), expected);
}

#[test]
fn back_restores_the_parent_gesture_and_app_context() {
    let mut m = open(json!("disabled"));
    choose(&mut m, &["Double press", "App rules", "Choose an app"]);
    apps(&mut m);
    choose(&mut m, &["YouTube", "Picture & screen", "Set OLED light"]);
    assert!(m.context_label().contains("youtube"));
    for _ in 0..5 {
        m.back();
    }
    assert_eq!(m.context_label(), "Red · Double press");
    m.back();
    assert_eq!(m.context_label(), "Red · Single press");
    choose(
        &mut m,
        &[
            "Change action",
            "Picture & screen",
            "Turn the screen off",
            "Save action",
        ],
    );
    assert_eq!(
        binding(&mut m),
        json!({"function":"screen_off","inputs":{}})
    );
}

#[test]
fn testing_is_confirmed_and_keeps_the_draft_on_error_or_success() {
    let mut m = open(json!("disabled"));
    choose(
        &mut m,
        &["Long press", "Picture & screen", "Set OLED light"],
    );
    m.move_focus(1, 0);
    let before = m.status.clone();
    let draft = m.inputs.clone();
    choose(&mut m, &["Test action"]);
    m.activate();
    assert!(m.next.is_none());
    for reply in [
        Err("Offline".into()),
        Ok(json!({"preview":true,"status":{}})),
        Ok(json!({"status":null})),
    ] {
        choose(&mut m, &["Test action", "Run test"]);
        let req = m.next.take().unwrap();
        assert!(
            matches!(&req,Request::Test(action) if *action==json!({"function":"set_oled_backlight","inputs":draft}))
        );
        m.complete(req, reply.clone());
        assert_eq!(m.inputs, draft);
        assert_eq!(m.status, before);
        assert!(matches!(m.selected(), Some(Op::Test)));
        match reply {
            Err(message) => assert_eq!(m.error, message),
            Ok(value) if value["preview"] == true => {
                assert_eq!(m.toast, "Action validated in preview")
            }
            _ => assert_eq!(m.toast, "Test action sent"),
        }
    }
    m.inputs["backlight"] = json!(101);
    choose(&mut m, &["Test action"]);
    assert!(!m.error.is_empty());
    assert!(m.next.is_none());
    assert!(matches!(m.selected(), Some(Op::Test)));
}

#[test]
fn home_assistant_needs_a_webhook_id_before_saving_or_testing() {
    for submit in ["Save action", "Test action"] {
        let mut m = open(json!("disabled"));
        choose(
            &mut m,
            &["Change action", "Devices & automation", "Home Assistant"],
        );
        for suffix in ["", "?x=42", "#tag", "/", "  "] {
            m.inputs["url"] = json!(format!(
                "http://homeassistant.local:8123/api/webhook/{suffix}"
            ));
            choose(&mut m, &[submit]);
            assert!(
                m.error.contains("webhook ID"),
                "accepted {submit} with suffix {suffix:?}"
            );
            assert!(m.next.is_none());
            assert_eq!(m.panels.last().unwrap().title, "Home Assistant");
        }
        m.inputs["url"] = json!("https://example.test/ha/api/webhook/living-room");
        choose(&mut m, &[submit]);
        if submit == "Save action" {
            assert_eq!(binding(&mut m)["inputs"]["method"], "POST");
        } else {
            assert_eq!(m.panels.last().unwrap().title, "Run test?");
            m.back();
            m.back();
            choose(&mut m, &["Call a URL"]);
            m.inputs["url"] = json!("https://example.test/api/webhook/");
            choose(&mut m, &["Save action"]);
            assert_eq!(binding(&mut m)["inputs"]["method"], "GET");
        }
    }
}

#[test]
fn app_rules_show_only_saved_default_actions() {
    let specific = json!({"appId":"youtube","function":"screen_off"});
    let mut m = open(specific.clone());
    choose(&mut m, &["App rules"]);
    assert_eq!(
        m.rows()
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["Choose an app", "youtube"]
    );
    let mut m = open(json!([specific,{"appId":"!","function":"screen_off"}]));
    choose(&mut m, &["App rules", "Default action"]);
    assert_eq!(m.panels.last().unwrap().title, "Default action");
}
