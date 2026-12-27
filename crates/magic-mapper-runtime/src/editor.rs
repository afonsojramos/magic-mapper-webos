//! Renderer-independent editor for Magic Mapper. A host renders the focused panel,
//! dispatches [Request] on a worker and calls [Model::complete] on the UI thread.
//! Keep raw status and field values private. They may contain webhook credentials.
mod backup;
mod conflicts;
mod discovery;
mod rules;
#[cfg(test)]
mod rules_tests;
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Request {
    Status,
    Install,
    Start,
    Stop,
    Configure(Value),
    Test(Value),
    Export,
    Import(String),
    Settings(Value),
    Discover { target: bool },
    Apps,
    Logs,
    Uninstall,
}

pub type Reply = Result<Value, String>;

use magic_mapper_core::{BUTTONS, Config, catalog, code};
use rules::Scope;
use serde_json::{Value, json};

pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

// Keep the IDs used by discovery and older backups. A new storage name
// would make existing mappings for these keys unreadable.
const NUMERIC_BUTTONS: &[(&str, &str)] = &[
    ("code_113", "Mute"),
    ("code_164", "Play/Pause"),
    ("code_241", "Inputs"),
    ("code_813", "Previous"),
    ("code_814", "Next"),
];

fn numeric_label(button: &str) -> Option<&'static str> {
    NUMERIC_BUTTONS
        .iter()
        .find(|(id, _)| *id == button)
        .map(|&(_, label)| label)
}

pub fn label(button: &str) -> String {
    if let Some(raw) = button.strip_prefix("code_") {
        return numeric_label(button).map_or_else(|| format!("Key {raw}"), String::from);
    }
    match button {
        "..." => "More actions",
        "...alt" => "More actions (alternate)",
        "ch_down" => "Channel down",
        "ch_up" => "Channel up",
        "channels_alt" => "Channels (alternate)",
        "disney" => "Disney+",
        "fastforward" => "Fast-forward",
        "google" => "Google Assistant",
        "lg_channels" => "LG Channels",
        "prime" => "Prime Video",
        "rakuten" => "Rakuten TV",
        "search_alt" => "Search (alternate)",
        "vol_down" => "Volume down",
        "vol_up" => "Volume up",
        "ok" => "OK",
        "tv" => "TV",
        "sap" => "SAP",
        _ => {
            return button
                .split('_')
                .map(|word| {
                    let mut chars = word.chars();
                    chars
                        .next()
                        .map(|ch| ch.to_uppercase().collect::<String>() + chars.as_str())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    .into()
}
fn has_webhook_id(url: &str) -> bool {
    // A query or fragment cannot supply the missing path segment.
    let path = url.split(['?', '#']).next().unwrap_or_default();
    path.rsplit_once("/api/webhook/").is_some_and(|(_, id)| {
        !id.trim().is_empty() && !id.starts_with('/') && !id.contains(char::is_whitespace)
    })
}

fn action(id: &str) -> &'static Value {
    list(&catalog()["actions"])
        .iter()
        .find(|a| a["id"] == id)
        .unwrap_or(&Value::Null)
}
pub fn describe(mapping: &Value) -> String {
    if rules::gestures(mapping) {
        return rules::GESTURES
            .iter()
            .filter_map(|(key, title, _)| {
                mapping
                    .get(key)
                    .map(|v| format!("{title} · {}", describe(v)))
            })
            .collect::<Vec<_>>()
            .join(" / ");
    }
    if mapping == "disabled" {
        return "Disabled, default action blocked".into();
    }
    if let Some(items) = mapping.as_array() {
        if items.len() == 1 {
            return describe(&items[0]);
        }
        return format!("{} custom actions", items.len());
    }
    let v = &mapping["inputs"];
    let result = match text(&mapping["function"]) {
        "launch_app" => format!(
            "Opens {}",
            v["app_title"]
                .as_str()
                .unwrap_or_else(|| text(&v["app_id"]))
        ),
        "press_button" => format!("Acts like {}", label(text(&v["button"]))),
        "set_oled_backlight" => format!("Set OLED light to {}", v["backlight"]),
        "increase_oled_light" | "reduce_oled_light" => format!(
            "{} by {}",
            text(&action(text(&mapping["function"]))["title"]),
            v["increment"].as_i64().unwrap_or(10)
        ),
        "set_energy_mode" => format!("Energy saving · {}", label(text(&v["mode"]))),
        "set_sound_output" => list(&action("set_sound_output")["inputs"][0]["options"])
            .iter()
            .find(|option| option["value"] == v["output"])
            .map(|option| format!("Sound output · {}", text(&option["label"])))
            .unwrap_or_else(|| "Set sound output".into()),
        "set_dynamic_tone_mapping" => format!("Dynamic Tone Mapping · {}", text(&v["value"])),
        "send_ir_command" => format!("IR · {}", text(&v["keycode"])),
        "luna_call" => list(&action("luna_call")["inputs"][0]["options"])
            .iter()
            .find(|option| option["value"] == v["endpoint"])
            .map(|option| format!("Luna · {}", text(&option["label"])))
            .unwrap_or_else(|| "Call a Luna service".into()),
        "curl" => format!("Webhook · {}", v["method"].as_str().unwrap_or("GET")),
        "send_tcp_command" => format!("TCP · {}:{}", text(&v["ip"]), v["port"]),
        "send_cec_button" => format!("HDMI-CEC key {}", v["code"]),
        id => text(&action(id)["title"]).to_owned(),
    };
    match mapping["appId"].as_str() {
        Some("!") => format!("{result} (fallback)"),
        Some(app) => format!("{result} in {app}"),
        None => result,
    }
}

#[derive(Clone)]
pub enum Op {
    Request(Request),
    Settings,
    Backup,
    HomeAssistant,
    Pointer,
    Uninstall,
    Edit(String),
    ListButtons(bool),
    Pick(&'static str, bool),
    Restore,
    ConfirmReplacement,
    ConfirmRestore,
    Gesture(usize),
    Rules,
    PickApp,
    EditRule(usize),
    AddRule(String),
    Test,
    RunTest(Value),
    Categories,
    Category(String),
    Choose(String),
    App(Value),
    Field(&'static Value),
    Save,
    Back,
    Close,
    Info,
}
pub struct Row {
    pub title: String,
    pub detail: String,
    pub op: Op,
}
impl Row {
    /// Right follows a chevron. Writes, tests and confirmations require OK.
    pub fn opens_menu(&self) -> bool {
        match &self.op {
            Op::Request(
                Request::Discover { target: false }
                | Request::Apps
                | Request::Logs
                | Request::Status,
            )
            | Op::Settings
            | Op::Backup
            | Op::HomeAssistant
            | Op::Edit(_)
            | Op::ListButtons(_)
            | Op::Pick(_, false)
            | Op::ConfirmRestore
            | Op::ConfirmReplacement
            | Op::Gesture(_)
            | Op::Rules
            | Op::PickApp
            | Op::EditRule(_)
            | Op::AddRule(_)
            | Op::Test
            | Op::Categories
            | Op::Category(_)
            | Op::Uninstall
            | Op::Pointer => true,
            Op::App(app) => app["quick"] != true,
            // Target discovery saves the next key immediately, including a navigation key.
            Op::Choose(id) => !matches!(id.as_str(), "disabled" | "press_button"),
            Op::Field(f) => !matches!(
                text(&f["type"]),
                "integer" | "number" | "choice" | "boolean"
            ),
            _ => false,
        }
    }

    fn new(title: impl Into<String>, detail: impl Into<String>, op: Op) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            op,
        }
    }
}
pub const PANEL_ROWS: usize = 7;
pub const HOME_ROWS: usize = 6;

// Pointer hover must never move a visible row out from under the pointer.
fn scroll_start(current: usize, focus: usize, visible: usize) -> usize {
    current.clamp(focus.saturating_sub(visible - 1), focus)
}

pub enum DiscoveryPrompt {
    Source,
    Target,
}

impl DiscoveryPrompt {
    pub fn copy(&self) -> (&'static str, &'static str) {
        match self {
            Self::Source => (
                "Press one remote button",
                "Press and release the button you want to change. Back cancels.",
            ),
            Self::Target => (
                "Press the target button",
                "The first button will act like this one. Back cancels.",
            ),
        }
    }
}

pub struct Panel {
    settings: bool,
    startup: Vec<crate::recovery::Action>,
    confirmation: Option<crate::recovery::Action>,
    scope: Option<Scope>,
    requires_webhook_id: bool,
    retry_discovery: bool,
    pub eyebrow: String,
    pub title: String,
    pub hint: String,
    pub rows: Vec<Row>,
    pub start: usize,
    pub focus: usize,
}
impl Panel {
    pub fn is_settings(&self) -> bool {
        self.settings
    }

    pub fn opens_startup(&self, index: usize) -> bool {
        index < self.startup.len()
    }

    /// Settings and standalone action choices fit all groups without scrolling.
    pub fn visible_rows(&self) -> usize {
        if self.settings
            || matches!(
                self.rows.first().map(|r| &r.op),
                Some(Op::Request(Request::Apps))
            )
        {
            8
        } else {
            PANEL_ROWS
        }
    }

    fn new(eyebrow: &str, title: &str, hint: &str, rows: Vec<Row>) -> Self {
        Self {
            scope: None,
            settings: false,
            startup: vec![],
            confirmation: None,
            requires_webhook_id: false,
            retry_discovery: false,
            eyebrow: eyebrow.to_uppercase(),
            title: title.to_owned(),
            hint: hint.to_owned(),
            rows,
            start: 0,
            focus: 0,
        }
    }
}

pub struct Keyboard {
    pub field: &'static Value,
    pub value: String,
    pub focus: usize,
    pub shift: bool,
    pub symbols: bool,
}

impl Keyboard {
    pub fn keys(&self) -> Vec<String> {
        let letters = if self.symbols {
            r#"!@#$%^&*()[]{}<>\|~`_+-=;:'",.?/12345678"#
        } else {
            "1234567890qwertyuiopasdfghjkl-zxcvbnm./:"
        };
        let mut keys: Vec<_> = letters
            .chars()
            .map(|ch| {
                if self.shift {
                    ch.to_ascii_uppercase().to_string()
                } else {
                    ch.to_string()
                }
            })
            .collect();
        keys.resize(40, String::new());
        keys.extend(
            [
                "Shift",
                if self.symbols { "ABC" } else { "#+=" },
                "Space",
                "New line",
                "Delete",
                "Done",
            ]
            .map(String::from),
        );
        keys
    }
    pub fn move_focus(&mut self, dx: i32, dy: i32) {
        let col = if self.focus < 40 {
            self.focus % 10
        } else {
            self.focus - 40
        };
        let row = (self.focus / 10) as i32;
        let next = (row + dy).clamp(0, 4);
        let width = if next == 4 { 6 } else { 10 };
        self.focus = (next * 10 + (col as i32 + dx).clamp(0, width - 1)) as usize;
    }
}

pub struct Model {
    log_wrap: fn(&str) -> Vec<&str>,
    launcher: bool,
    pub status: Value,
    pub main: Vec<Row>,
    pub start: usize,
    pub focus: usize,
    pub panels: Vec<Panel>,
    pub keyboard: Option<Keyboard>,
    pub error: String,
    pub toast: String,
    pub exit: bool,
    pub busy: bool,
    pub discovery: Option<DiscoveryPrompt>,
    pub next: Option<Request>,
    source: String,
    pending_target: Option<String>,
    diagnostics: Option<crate::diagnostics::Report>,
    startup: Vec<crate::recovery::Action>,
    startup_request: Option<String>,
    piccap: bool,
    function: String,
    inputs: Value,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    /// Launchers do not own the standalone package and must not offer its uninstall operation.
    pub fn launcher() -> Self {
        Self {
            launcher: true,
            ..Self::new()
        }
    }

    pub fn with_log_wrap(mut self, wrap: fn(&str) -> Vec<&str>) -> Self {
        self.log_wrap = wrap;
        self
    }

    /// The current menu, including actions outside the visible scroll window.
    pub fn rows(&self) -> &[Row] {
        self.panels.last().map_or(&self.main, |p| &p.rows)
    }

    pub fn new() -> Self {
        let mut model = Self {
            log_wrap: |line| vec![line],
            launcher: false,
            status: Value::Null,
            main: vec![],
            start: 0,
            focus: 1,
            panels: vec![],
            keyboard: None,
            error: String::new(),
            toast: String::new(),
            exit: false,
            busy: true,
            discovery: None,
            next: Some(Request::Status),
            source: String::new(),
            pending_target: None,
            diagnostics: None,
            startup: vec![],
            startup_request: None,
            piccap: false,
            function: String::new(),
            inputs: json!({}),
        };
        model.rebuild();
        model
    }
    pub fn running(&self) -> bool {
        self.status["active"] == true
    }
    pub fn waiting_for_remote(&self) -> bool {
        self.status["waitingForRemote"] == true
    }
    pub fn installed(&self) -> bool {
        self.status["installed"] == true
    }
    fn rebuild(&mut self) {
        let (primary, job) = if self.status.is_null() {
            ("Retry", Request::Status)
        } else if !self.installed() {
            if !self.launcher && self.diagnostics.is_some_and(|d| d.detected()) {
                ("Review startup", Request::Status)
            } else {
                ("Set up mapper", Request::Install)
            }
        } else if !self.running() {
            if self.waiting_for_remote() {
                ("Check again", Request::Status)
            } else {
                ("Start mapper", Request::Start)
            }
        } else {
            (
                if self.launcher {
                    "Add button"
                } else {
                    "Map Button"
                },
                Request::Discover { target: false },
            )
        };
        self.main = vec![
            Row::new("Settings", "", Op::Settings),
            Row::new(primary, "", Op::Request(job)),
        ];
        // Saved mappings survive disabling startup, but editing one starts
        // the daemon. Require setup before making them interactive again.
        if (self.launcher || self.installed())
            && let Some(config) = self.status["config"].as_object()
        {
            let mut buttons: Vec<_> = config
                .iter()
                .map(|(key, value)| Row::new(label(key), describe(value), Op::Edit(key.clone())))
                .collect();
            buttons.sort_by(|a, b| a.title.cmp(&b.title));
            self.main.extend(buttons);
        }
        self.select_home(self.focus);
    }
    pub fn selection(&self) -> usize {
        self.panels.last().map_or(self.focus, |p| p.focus)
    }
    fn select_home(&mut self, index: usize) {
        self.focus = index.min(self.main.len() - 1);
        // Settings and the primary action are pinned above the list.
        let count = self.main.len() - 2;
        self.start = scroll_start(self.start, self.focus.saturating_sub(2), HOME_ROWS)
            .min(count.saturating_sub(HOME_ROWS));
    }
    pub fn select(&mut self, index: usize) {
        if let Some(panel) = self.panels.last_mut() {
            panel.focus = index.min(panel.rows.len().saturating_sub(1));
            panel.start = scroll_start(panel.start, panel.focus, panel.visible_rows());
        } else {
            self.select_home(index);
        }
    }
    fn selected(&self) -> Option<Op> {
        let rows = self.panels.last().map_or(&self.main, |p| &p.rows);
        rows.get(self.selection()).map(|r| r.op.clone())
    }
    pub fn back(&mut self) {
        if self.busy {
            return;
        }
        self.error.clear();
        if self.keyboard.take().is_none() && self.panels.pop().is_none() {
            self.exit = true;
        }
    }
    pub fn move_focus(&mut self, dx: i32, dy: i32) {
        if self.busy {
            return;
        }
        if let Some(k) = &mut self.keyboard {
            k.move_focus(dx, dy);
            return;
        }
        if dx != 0
            && let Some(Op::Field(field)) = self.selected()
            && self.adjust(field, dx)
        {
            return;
        }
        if dx != 0 && !self.launcher {
            if dx < 0 && !self.panels.is_empty() {
                self.back();
            } else if dx > 0
                && (self
                    .rows()
                    .get(self.selection())
                    .is_some_and(Row::opens_menu)
                    || self.panels.last().is_some_and(|p| p.opens_startup(p.focus)))
            {
                self.activate();
            }
        } else if dx == 0 || self.panels.is_empty() {
            self.select(self.selection().saturating_add_signed((dx + dy) as isize));
        }
    }
    /// Hosts that can report readiness should take work here, then call
    /// [Self::discovery_ready] only for the matching armed request. Until
    /// then, Home and Back still belong to webOS.
    pub fn take_request(&mut self) -> Option<Request> {
        let request = self.next.take()?;
        if matches!(request, Request::Discover { .. }) {
            self.discovery = None;
        }
        Some(request)
    }

    pub fn discovery_ready(&mut self, target: bool) {
        self.discovery = Some(if target {
            DiscoveryPrompt::Target
        } else {
            DiscoveryPrompt::Source
        });
    }

    fn request(&mut self, request: Request) {
        if let Request::Discover { target } = request {
            // Synchronous hosts (including desktop previews) can accept a
            // button as soon as the request is queued.
            self.discovery_ready(target);
        }
        self.busy = true;
        self.next = Some(request);
    }
    pub fn complete(&mut self, request: Request, reply: Reply) {
        self.discovery = None;
        self.busy = false;
        let pending_target = self.pending_target.take();
        let checking = !self.launcher
            && matches!(request, Request::Status)
            && self.panels.first().is_some_and(|p| p.settings);
        let changing = self.startup_request.take().is_some();
        if checking {
            self.startup.clear();
            self.diagnostics = None;
        }
        let reply = match reply {
            Err(e) => {
                if matches!(request, Request::Uninstall) {
                    // The service can refuse removal after the daemon has stopped.
                    self.panels.clear();
                    self.status = Value::Null;
                    self.rebuild();
                    self.select_home(1);
                    self.request(Request::Status);
                }
                if changing {
                    self.request(Request::Status);
                } else if checking {
                    self.show_diagnostics();
                }
                if let Request::Discover { target } = request
                    && self.discovery_failure(target, &e)
                {
                    return;
                }
                self.error = match e.as_str() {
                    "cancelled" => String::new(),
                    "timeout" => "No button detected. Try again.".to_string(),
                    _ => e,
                };
                return;
            }
            Ok(r) => r,
        };
        if !self.launcher
            && let Some(data) = reply.get("mapperDiagnostics")
        {
            self.diagnostics = serde_json::from_value(data.clone()).ok();
            self.startup =
                serde_json::from_value(reply["startupActions"].clone()).unwrap_or_default();
        }
        if !matches!(&request, Request::Test(_))
            && let Some(status) = reply.get("status")
        {
            self.status = status.clone();
            self.rebuild();
        }
        match request {
            Request::Status => {
                if let Some(error) = reply["statusError"].as_str() {
                    self.error = format!("Cannot read mapper state. {error}");
                }
                if let Some(piccap) = reply["piccap"].as_bool() {
                    self.piccap = piccap;
                }
                if changing {
                    self.toast = match reply["startupChanged"].as_str() {
                        Some("DisableMapper") => "Startup disabled. Your mappings are saved.",
                        Some("Restore") => "Startup restored. Fully restart the TV.",
                        _ => "Startup disabled. Fully restart the TV.",
                    }
                    .into();
                }
                if checking {
                    self.show_diagnostics();
                }
            }
            Request::Discover { target } => self.detected(target, &reply),
            Request::Install if self.running() && reply["firstSetup"] == true => {
                self.panels.clear();
                self.select_home(1);
                self.request(Request::Discover { target: false });
            }
            Request::Apps => {
                let choosing_rule = matches!(self.selected(), Some(Op::PickApp));
                let quick =
                    !self.launcher && matches!(self.selected(), Some(Op::Request(Request::Apps)));
                let mut rows: Vec<_> = list(&reply["apps"])
                    .iter()
                    .filter_map(|app| {
                        let id = app["id"]
                            .as_str()
                            .filter(|s| !s.trim().is_empty() && *s != "!")?;
                        let title = app["title"]
                            .as_str()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(id);
                        Some(Row::new(
                            title,
                            id,
                            if choosing_rule {
                                Op::AddRule(id.into())
                            } else if quick {
                                Op::App(json!({"id":id,"title":title,"quick":true}))
                            } else {
                                Op::App(json!({"id":id,"title":title}))
                            },
                        ))
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(Row::new(
                        "No apps found",
                        "Go back and try again.",
                        Op::Back,
                    ));
                }
                self.panels.push(Panel::new(
                    &self.context_label(),
                    if choosing_rule {
                        "Choose an app"
                    } else {
                        "Open an app"
                    },
                    if choosing_rule {
                        "Use the action while this app is open."
                    } else if quick {
                        "Select an app to save this action."
                    } else {
                        "Choose an app installed on this TV."
                    },
                    rows,
                ));
            }
            Request::Logs => {
                let mut rows: Vec<_> = text(&reply["log"])
                    .lines()
                    .rev()
                    .flat_map(self.log_wrap)
                    .map(|line| Row::new(line, "", Op::Info))
                    .collect();
                if rows.is_empty() {
                    rows.push(Row::new("No log entries yet", "", Op::Back));
                }
                self.panels.push(Panel::new(
                    "Magic Mapper",
                    "What the mapper sees",
                    "Most recent entries first.",
                    rows,
                ));
            }
            Request::Uninstall => self.exit = true,
            Request::Export | Request::Import(_) => self.backup_complete(&request, &reply),
            Request::Test(_) => {
                self.toast = if reply["preview"] == true {
                    "Action validated in preview"
                } else {
                    "Test action sent"
                }
                .into()
            }
            Request::Configure(_) => {
                self.panels.clear();
                let index = self
                    .main
                    .iter()
                    .position(|r| matches!(&r.op,Op::Edit(k) if k==&self.source))
                    .unwrap_or(1);
                self.select_home(index);
                if reply["stale"] == true {
                    self.toast = "This button changed. Review it and try again.".into();
                } else {
                    self.toast = pending_target.unwrap_or_else(|| "Remote buttons updated".into());
                }
            }
            Request::Settings(_) | Request::Start | Request::Stop | Request::Install => {
                if !self.panels.is_empty() {
                    let focus = self.panels[0].focus;
                    self.panels.clear();
                    self.settings();
                    self.select(focus);
                }
                self.toast = if reply["migrated"] == true {
                    "Existing mappings imported"
                } else if self.running() {
                    "Mapper running"
                } else {
                    "Mapper stopped"
                }
                .into();
            }
        }
    }
    fn settings(&mut self) {
        let settings = &self.status["settings"];
        let logs = Row::new("View recent log", "", Op::Request(Request::Logs));
        let uninstall = Row::new("Uninstall Magic Mapper", "", Op::Uninstall);
        let done = Row::new("Done", "", Op::Close);
        let mut rows = if !self.launcher && self.status.is_null() {
            vec![logs]
        } else if !self.installed() {
            vec![
                Row::new(
                    "Set up mapper",
                    if self.launcher {
                        "Import existing mappings and start at boot."
                    } else {
                        "Run as root and check for removal at startup."
                    },
                    Op::Request(Request::Install),
                ),
                logs,
                if self.launcher { done } else { uninstall },
            ]
        } else {
            let blocked = settings["block_mouse"] == true;
            let toggle = if self.running() || self.waiting_for_remote() {
                Row::new("Stop mapper", "", Op::Request(Request::Stop))
            } else {
                Row::new("Start mapper", "", Op::Request(Request::Start))
            };
            let buttons = Row::new(
                "Choose a button by name",
                "Includes Back and alternate buttons",
                Op::ListButtons(false),
            );
            let backup = Row::new(
                "Backup and restore",
                "Save or restore your remote settings.",
                Op::Backup,
            );
            if self.launcher {
                // Launchers adapt the original row order and pointer operation themselves.
                let pointer = Row::new(
                    "Magic Remote pointer",
                    if blocked {
                        "Blocked across the TV"
                    } else {
                        "Allowed across the TV"
                    },
                    Op::Pointer,
                );
                vec![pointer, toggle, logs, buttons, backup, done]
            } else {
                let pointer = Row::new(
                    "Magic Remote pointer",
                    if blocked { "Off" } else { "On" },
                    Op::Request(Request::Settings(json!({"block_mouse": !blocked}))),
                );
                vec![pointer, buttons, toggle, backup, logs, uninstall]
            }
        };
        if !self.launcher {
            let first = self.diagnostics.is_some_and(|d| d.detected());
            rows.insert(
                if first { 0 } else { rows.len() - 1 },
                self.diagnostics_row(),
            );
        }
        let mut panel = Panel::new(
            "Magic Mapper",
            "Settings",
            if self.launcher {
                "The mapper runs locally on this TV."
            } else {
                ""
            },
            rows,
        );
        panel.settings = !self.launcher;
        self.panels.push(panel);
    }
    fn action_choices(&mut self, scope: Scope, extras: bool) {
        let mut rows: Vec<_> = list(&catalog()["categories"])
            .iter()
            .map(|c| {
                if !self.launcher && c["id"] == "common" {
                    return Row::new(
                        "Basic",
                        "Disable or copy a button, play media, or pass app parameters.",
                        Op::Category("common".into()),
                    );
                }
                Row::new(
                    text(&c["title"]),
                    text(&c["summary"]),
                    Op::Category(text(&c["id"]).to_owned()),
                )
            })
            .collect();
        if !self.launcher {
            rows.insert(0, Row::new("Open an app", "", Op::Request(Request::Apps)));
        }
        if extras {
            self.extra_rows(&mut rows, &scope, true);
        }
        let mut panel = Panel::new(
            &self.context_for(&scope),
            "What should it do?",
            if self.launcher {
                "Choose a group. Back returns one level."
            } else {
                "Choose an action. Back returns one level."
            },
            rows,
        );
        panel.scope = Some(scope);
        self.panels.push(panel);
    }
    fn buttons(&mut self, target: bool) {
        let numeric = NUMERIC_BUTTONS
            .iter()
            .filter_map(|&(id, _)| Some((code(id)?, id)));
        let mut rows: Vec<_> = BUTTONS
            .iter()
            .copied()
            .chain(numeric)
            .map(|(code, key)| Row::new(label(key), format!("Key {code}"), Op::Pick(key, target)))
            .collect();
        rows.sort_by(|a, b| a.title.cmp(&b.title));
        let (title, hint) = if target {
            (
                "Copy a button",
                "The first button will act like the one you choose.",
            )
        } else {
            (
                "Choose a button",
                "Changing navigation buttons can prevent you from controlling the TV. Keep another way to navigate available.",
            )
        };
        self.panels.push(Panel::new("", title, hint, rows));
    }

    fn picked(&mut self, key: &str, target: bool) {
        if target {
            self.save(Some(
                json!({"function":"press_button","inputs":{"button":key}}),
            ));
        } else if self.status["config"].get(key).is_some() {
            self.edit(key);
        } else {
            self.source = key.into();
            self.action_choices(Scope::default(), true);
        }
    }

    fn category(&mut self, id: &str) {
        let category = list(&catalog()["categories"])
            .iter()
            .find(|c| c["id"] == id)
            .unwrap();
        let mut rows: Vec<_> = list(&catalog()["actions"])
            .iter()
            .filter(|a| a["category"] == id)
            .map(|a| {
                let missing = a["requires"] == "piccap" && !self.piccap;
                Row::new(
                    if !self.launcher && a["id"] == "launch_app" {
                        "Open an app with parameters"
                    } else {
                        text(&a["title"])
                    },
                    if missing {
                        "PicCap is unavailable"
                    } else {
                        text(&a["summary"])
                    },
                    if missing {
                        Op::Info
                    } else {
                        Op::Choose(text(&a["id"]).into())
                    },
                )
            })
            .collect();
        if id == "automation" {
            rows.push(Row::new(
                "Home Assistant",
                "Send a POST request to a webhook.",
                Op::HomeAssistant,
            ));
        }
        if id == "common" {
            rows.push(Row::new(
                "Copy a button by name",
                "Choose from every supported button.",
                Op::ListButtons(true),
            ));
        }
        self.panels.push(Panel::new(
            &self.context_label(),
            if !self.launcher && id == "common" {
                "Basic"
            } else {
                text(&category["title"])
            },
            text(&category["summary"]),
            rows,
        ));
    }
    fn editor(&mut self, id: &str, app: Option<Value>) {
        self.function = id.to_owned();
        self.inputs = json!({});
        let definition = action(id);
        let mut rows = vec![];
        for field in list(&definition["inputs"]) {
            let name = text(&field["name"]);
            if let Some(value) = field.get("default") {
                self.inputs[name] = value.clone();
            }
            if let Some(title) = field["label"].as_str() {
                rows.push(Row::new(title, "", Op::Field(field)));
            }
        }
        let current = self.current_action().clone();
        if current["function"] == id
            && app
                .as_ref()
                .is_none_or(|a| a["id"] == current["inputs"]["app_id"])
            && let Some(map) = current["inputs"].as_object()
        {
            for (key, value) in map {
                self.inputs[key] = value.clone();
            }
        }
        if id == "play_media"
            && let Some(media) = self.inputs["media_type"].as_str()
        {
            self.inputs["media_type"] = json!(media.to_ascii_uppercase());
        }
        let title = if let Some(app) = app {
            self.inputs["app_id"] = app["id"].clone();
            self.inputs["app_title"] = app["title"].clone();
            format!("Open {}", text(&app["title"]))
        } else {
            text(&definition["title"]).into()
        };
        rows.push(Row::new("Save action", "", Op::Save));
        rows.push(Row::new(
            "Test action",
            "Try it once without saving.",
            Op::Test,
        ));
        self.panels.push(Panel::new(
            &self.context_label(),
            &title,
            definition["warning"]
                .as_str()
                .unwrap_or_else(|| text(&definition["summary"])),
            rows,
        ));
        self.refresh_fields();
    }

    fn refresh_fields(&mut self) {
        for row in &mut self.panels.last_mut().unwrap().rows {
            let Op::Field(field) = row.op else { continue };
            let v = &self.inputs[text(&field["name"])];
            row.detail = match text(&field["type"]) {
                "boolean" => {
                    if *v == true {
                        "On".into()
                    } else {
                        "Off".into()
                    }
                }
                "choice" => list(&field["options"])
                    .iter()
                    .find(|o| o["value"] == *v)
                    .map(|o| text(&o["label"]).to_owned())
                    .unwrap_or_default(),
                _ if v.is_null() => field["placeholder"]
                    .as_str()
                    .unwrap_or("Select to enter text")
                    .into(),
                _ if field["name"] == "headers" => "Headers saved".into(),
                _ => v
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string()),
            };
        }
    }

    fn adjust(&mut self, field: &Value, direction: i32) -> bool {
        let name = text(&field["name"]);
        let value = &self.inputs[name];
        self.inputs[name] = match text(&field["type"]) {
            "boolean" => json!(*value != true),
            "choice" => {
                let opts = list(&field["options"]);
                let index = opts
                    .iter()
                    .position(|o| o["value"] == *value)
                    .unwrap_or_default() as i32;
                let next = &opts[(index + direction).rem_euclid(opts.len() as i32) as usize];
                if self.function == "luna_call" && name == "endpoint" {
                    let payload = &self.inputs["payload"];
                    if (payload.is_null()
                        || payload.as_object().is_some_and(|o| o.is_empty())
                        || *payload == opts[index as usize]["example"])
                        && next["example"].is_object()
                    {
                        self.inputs["payload"] = next["example"].clone();
                    }
                }
                next["value"].clone()
            }
            "integer" | "number" => {
                let min = field["min"].as_f64().unwrap_or(0.);
                let max = field["max"].as_f64().unwrap_or(1e9);
                let next = (value.as_f64().unwrap_or(min)
                    + f64::from(direction) * field["step"].as_f64().unwrap_or(1.))
                .clamp(min, max);
                if field["type"] == "integer" {
                    json!(next as i64)
                } else {
                    json!((next * 100.).round() / 100.)
                }
            }
            _ => return false,
        };
        self.refresh_fields();
        true
    }

    fn enter(&mut self, field: &'static Value) {
        if matches!(text(&field["type"]), "boolean" | "choice") {
            self.adjust(field, 1);
            return;
        }
        let value = &self.inputs[text(&field["name"])];
        let value = match value {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            Value::Array(a) => a.iter().map(text).collect::<Vec<_>>().join("\n"),
            _ => value.to_string(),
        };
        self.keyboard = Some(Keyboard {
            field,
            value,
            focus: 0,
            shift: false,
            symbols: false,
        });
    }
    pub fn finish_input(&mut self) -> Result<(), String> {
        let k = self.keyboard.as_ref().ok_or("The keyboard is closed.")?;
        let name = text(&k.field["name"]);
        let raw = &k.value;
        if raw.is_empty() && k.field["allowEmpty"] != true {
            if k.field["required"] == true {
                return Err(format!("Enter {}.", text(&k.field["label"])));
            }
            self.inputs.as_object_mut().unwrap().remove(name);
        } else {
            self.inputs[name] = match text(&k.field["type"]) {
                "integer" => json!(
                    raw.trim()
                        .parse::<i64>()
                        .map_err(|_| "Enter a whole number.")?
                ),
                "number" => json!(raw.trim().parse::<f64>().map_err(|_| "Enter a number.")?),
                "object" => serde_json::from_str::<Value>(raw)
                    .ok()
                    .filter(|v| v.is_object())
                    .ok_or("Enter a JSON object.")?,
                "stringList" => json!(
                    raw.lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                ),
                _ => json!(raw),
            }
        }
        self.keyboard = None;
        self.refresh_fields();
        Ok(())
    }
    fn type_key(&mut self) {
        let k = self.keyboard.as_mut().unwrap();
        match k.keys()[k.focus].as_str() {
            "Shift" => k.shift = !k.shift,
            "#+=" | "ABC" => k.symbols = !k.symbols,
            "Space" => k.value.push(' '),
            "New line" => k.value.push('\n'),
            "Delete" => {
                k.value.pop();
            }
            "Done" => {
                if let Err(message) = self.finish_input() {
                    self.error = message
                }
            }
            ch => k.value.push_str(ch),
        }
    }

    pub fn activate(&mut self) {
        if self.busy {
            return;
        }
        self.error.clear();
        self.toast.clear();
        if self.keyboard.is_some() {
            self.type_key();
            return;
        }
        let Some(op) = self.selected() else { return };
        // Replace recovery with the requested screen. Back returns to the
        // original action, even after several failed attempts.
        if self.panels.last().is_some_and(|p| p.retry_discovery) {
            self.panels.pop();
        }
        match op {
            Op::Request(job) => {
                if !self.launcher
                    && self.panels.is_empty()
                    && matches!(job, Request::Status)
                    && !self.installed()
                    && !self.status.is_null()
                    && self.diagnostics.is_some_and(|d| d.detected())
                {
                    self.settings();
                }
                if !self.launcher && matches!(job, Request::Export | Request::Import(_)) {
                    self.refresh_backup();
                }
                self.request(job)
            }
            Op::Settings if !self.status.is_null() || !self.launcher => self.settings(),
            Op::Settings => self.request(Request::Status),
            Op::Backup => self.backup(),
            Op::HomeAssistant => {
                self.home_assistant();
                self.panels.last_mut().unwrap().requires_webhook_id = true;
            }
            Op::Pointer => {
                let block = self.status["settings"]["block_mouse"] != true;
                self.panels.push(Panel::new(
                    "Magic Remote",
                    if block {
                        "Disable the pointer?"
                    } else {
                        "Enable the pointer?"
                    },
                    "This applies across the TV. You can still navigate with the arrow buttons.",
                    vec![
                        Row::new("Cancel", "", Op::Back),
                        Row::new(
                            if block {
                                "Disable pointer"
                            } else {
                                "Enable pointer"
                            },
                            "",
                            Op::Request(Request::Settings(json!({"block_mouse":block}))),
                        ),
                    ],
                ));
            }
            Op::Uninstall => self.panels.push(Panel::new(
                "Magic Mapper",
                "Uninstall Magic Mapper?",
                "Mappings are deleted when the last compatible app is removed.",
                vec![
                    Row::new("Cancel", "", Op::Back),
                    Row::new(
                        "Uninstall Magic Mapper",
                        "",
                        Op::Request(Request::Uninstall),
                    ),
                ],
            )),
            Op::ListButtons(target) => self.buttons(target),
            Op::Pick(key, target) => self.picked(key, target),
            Op::Edit(key) => self.edit(&key),
            Op::Gesture(i) => self.edit_gesture(i),
            Op::Rules => self.app_rules(),
            Op::PickApp => self.request(Request::Apps),
            Op::EditRule(i) => self.edit_rule(i),
            Op::AddRule(id) => self.add_rule(id),
            Op::Restore => self.save(None),
            Op::ConfirmRestore => self.panels.push(Panel::new(
                &self.context_label(),
                "Restore default action?",
                "This removes all actions and app conditions for this press only.",
                vec![
                    Row::new("Cancel", "", Op::Back),
                    Row::new("Restore default action", "", Op::Restore),
                ],
            )),
            Op::ConfirmReplacement => self.panels.push(Panel::new(
                &self.context_label(),
                "Replace custom rule?",
                "Saving a new action replaces all actions and app conditions for this press only.",
                vec![
                    Row::new("Cancel", "", Op::Back),
                    Row::new("Change action", "", Op::Categories),
                ],
            )),
            Op::Categories => self.action_choices(self.scope(), false),
            Op::Category(id) => self.category(&id),
            Op::Choose(id) => match text(&action(&id)["editor"]) {
                "apps" => self.request(Request::Apps),
                "button" => self.request(Request::Discover { target: true }),
                _ if id == "disabled" => self.save(Some(json!("disabled"))),
                _ => self.editor(&id, None),
            },
            Op::App(app) if app["quick"] == true => self.save(Some(json!({
                "function":"launch_app","inputs":{"app_id":app["id"],"app_title":app["title"]}
            }))),
            Op::App(app) => self.editor("launch_app", Some(app)),
            Op::Field(field) => self.enter(field),
            Op::Save | Op::Test
                if self.panels.last().is_some_and(|p| p.requires_webhook_id)
                    && !has_webhook_id(text(&self.inputs["url"])) =>
            {
                self.error = "Add your webhook ID after /api/webhook/ in the URL.".into();
            }
            Op::Save => self.save(Some(json!({"function":self.function,"inputs":self.inputs}))),
            Op::Test => {
                let value = json!({"function": self.function,"inputs":self.inputs});
                if let Err(error) = magic_mapper_core::Action::parse(&value) {
                    self.error = error;
                    return;
                }
                self.panels.push(Panel::new(&self.context_label(), "Run test?",
                "This runs the action now. It can change TV settings or control other devices. Your mapping stays unchanged.",
                vec![Row::new("Cancel","",Op::Back),Row::new("Run test","",Op::RunTest(value))]));
            }
            Op::RunTest(value) => {
                self.panels.pop();
                self.request(Request::Test(value));
            }
            Op::Back => self.back(),
            Op::Close => self.panels.clear(),
            Op::Info => self.activate_startup(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(config: Value) -> Model {
        let mut m = Model::new();
        m.next.take();
        m.complete(
            Request::Status,
            Ok(json!({"status":{"installed":true, "active":true, "config":config}})),
        );
        m
    }

    #[test]
    fn failed_uninstall_refreshes_the_stopped_mapper() {
        let mut m = model(json!({}));
        m.settings();
        m.complete(Request::Uninstall, Err("TV refused removal".into()));
        assert!(m.panels.is_empty());
        assert!(matches!(m.next.take(), Some(Request::Status)));
        m.complete(
            Request::Status,
            Ok(json!({"status":{"installed":true, "active":false}})),
        );
        assert_eq!(m.error, "TV refused removal");
        assert!(matches!(m.main[1].op, Op::Request(Request::Start)));
        m.settings();
        assert!(
            m.rows()
                .iter()
                .any(|r| matches!(r.op, Op::Request(Request::Start)))
        );
    }

    #[test]
    fn waiting_at_boot_can_be_rechecked_or_stopped() {
        let mut m = model(json!({}));
        m.complete(
            Request::Status,
            Ok(json!({"status":{"installed":true, "active":false,"waitingForRemote":true}})),
        );
        assert!(matches!(m.main[1].op, Op::Request(Request::Status)));
        m.settings();
        assert!(
            m.rows()
                .iter()
                .any(|r| matches!(r.op, Op::Request(Request::Stop)))
        );
    }

    #[test]
    fn settings_return_to_the_opening_row_and_then_the_settings_button() {
        let mut m = model(json!({}));
        m.select(0);
        m.move_focus(1, 0);
        assert!(m.rows().len() <= m.panels[0].visible_rows());
        for (i, title) in [
            "Magic Remote pointer",
            "Choose a button by name",
            "Stop mapper",
            "Backup and restore",
            "View recent log",
            "Startup and conflicts",
            "Uninstall Magic Mapper",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(m.rows()[i].title, *title);
            m.select(i);
            m.move_focus(1, 0);
            if i == 5 {
                let request = m.next.take().unwrap();
                assert!(matches!(request, Request::Status));
                m.complete(
                    request,
                    Ok(json!({"mapperDiagnostics":crate::diagnostics::Report::default()})),
                );
            }
            if i == 4 {
                let request = m.next.take().unwrap();
                assert!(matches!(request, Request::Logs));
                m.complete(request, Ok(json!({"log":""})));
            }
            if matches!(i, 1 | 3..=6) {
                assert_eq!(m.panels.len(), 2);
                m.move_focus(-1, 0);
            } else {
                assert!(m.next.is_none());
            }
            assert_eq!(m.panels.len(), 1);
            assert_eq!(m.selection(), i);
        }
        m.back();
        assert!(matches!(m.selected(), Some(Op::Settings)));
    }

    #[test]
    fn settings_keep_focus_when_the_mapper_stops_and_restarts() {
        let mut m = model(json!({}));
        m.select(0);
        m.activate();
        m.select(2);
        for active in [false, true] {
            m.activate();
            let request = m.next.take().unwrap();
            assert!(matches!(
                (active, &request),
                (true, Request::Start) | (false, Request::Stop)
            ));
            m.complete(
                request,
                Ok(json!({"status":{"installed":true,"active":active,"config":{}}})),
            );
            assert_eq!(m.selection(), 2);
            assert_eq!(
                m.rows()[2].title,
                if active {
                    "Stop mapper"
                } else {
                    "Start mapper"
                }
            );
        }
    }

    #[test]
    fn discovery_identifies_the_key_before_saving() {
        let mut m = model(json!({}));
        let source = Request::Discover { target: false };
        m.complete(
            source.clone(),
            Ok(json!({"button":"netflix","code":1037,"source":"ir"})),
        );
        let panel = m.panels.last().unwrap();
        assert_eq!(panel.eyebrow, "KEY 1037");
        assert!(panel.hint.contains("Often labeled Netflix"));
        m.back();
        m.complete(
            source.clone(),
            Ok(json!({"button":"code_1040","code":1040,"source":"bluetooth"})),
        );
        assert_eq!(m.panels.last().unwrap().eyebrow, "KEY 1040");
        assert_eq!(label("code_1040"), "Key 1040");
        m.complete(
            Request::Discover { target: true },
            Ok(json!({"button":"code_1041","code":1041,"source":"ir"})),
        );
        let Some(Request::Configure(edit)) = m.next.take() else {
            panic!()
        };
        assert_eq!(edit["key"], "code_1040");
        assert_eq!(edit["binding"]["inputs"]["button"], "code_1041");
        m.complete(Request::Configure(edit), Ok(json!({})));
        assert_eq!(m.toast, "Copies Key 1041");
        for bad in [
            json!({"button":"netflix","code":1040}),
            json!({"button":"code_1198","code":1198}),
        ] {
            m.complete(source.clone(), Ok(bad));
            assert!(!m.error.is_empty());
            assert!(m.panels.is_empty());
        }
    }

    #[test]
    fn endpoint_changes_suggest_an_example_without_erasing_custom_payloads() {
        let mut m = model(json!({}));
        m.editor("luna_call", None);
        let field = list(&action("luna_call")["inputs"])
            .iter()
            .find(|f| f["name"] == "endpoint")
            .unwrap();
        let options = list(&field["options"])
            .windows(2)
            .find(|pair| {
                pair[0]["example"]
                    .as_object()
                    .is_some_and(|o| !o.is_empty())
                    && pair[0]["example"] != pair[1]["example"]
            })
            .unwrap();
        for payload in [
            None,
            Some(json!({})),
            Some(options[0]["example"].clone()),
            Some(json!({"custom":42})),
        ] {
            m.inputs = json!({"endpoint":options[0]["value"]});
            if let Some(value) = payload {
                m.inputs["payload"] = value;
            }
            let custom = m.inputs["payload"].get("custom").is_some();
            m.adjust(field, 1);
            assert_eq!(m.inputs["endpoint"], options[1]["value"]);
            assert_eq!(
                m.inputs["payload"],
                if custom {
                    json!({"custom":42})
                } else {
                    options[1]["example"].clone()
                }
            );
        }
    }

    #[test]
    fn media_editor_matches_a_lowercase_saved_type_to_its_choice() {
        let mut m = model(json!({"red":{"function":"play_media","inputs":{"media_type":"video"}}}));
        m.edit("red");
        m.editor("play_media", None);
        assert_eq!(m.inputs["media_type"], "VIDEO");
        assert!(m.panels.last().unwrap().rows.iter().any(
            |row| matches!(row.op,Op::Field(f) if f["name"]=="media_type")
                && !row.detail.is_empty()
        ));
        assert_eq!(m.status["config"]["red"]["inputs"]["media_type"], "video");
    }

    #[test]
    fn sound_output_description_uses_the_option_label() {
        assert_eq!(
            describe(&json!({"function":"set_sound_output","inputs":{"output":"external_arc"}})),
            "Sound output · HDMI ARC"
        );
    }

    #[test]
    fn color_buttons_can_copy_tv_and_playback_controls_by_name() {
        for (color, title, id, number) in [
            ("red", "Previous", "code_813", 813),
            ("green", "Play", "play", 207),
            ("yellow", "Pause", "pause", 119),
            ("blue", "Next", "code_814", 814),
            ("red", "Mute", "code_113", 113),
            ("green", "Play/Pause", "code_164", 164),
            ("blue", "Inputs", "code_241", 241),
        ] {
            let mut m = model(json!({}));
            m.picked(color, false);
            m.buttons(true);
            let index = m
                .rows()
                .iter()
                .position(|row| row.title == title)
                .unwrap_or_else(|| panic!("missing {title}"));
            assert_eq!(m.rows()[index].detail, format!("Key {number}"));
            m.select(index);
            m.activate();
            let Some(Request::Configure(edit)) = m.next else {
                panic!("expected to save {color}");
            };
            assert_eq!(edit["key"], color);
            assert_eq!(
                edit["binding"],
                json!({"function":"press_button","inputs":{"button":id}})
            );
            assert_eq!(describe(&edit["binding"]), format!("Acts like {title}"));
            assert_eq!(code(id), Some(number));
        }
    }

    #[test]
    fn discovered_numeric_buttons_match_their_saved_bindings() {
        for &(id, title) in NUMERIC_BUTTONS {
            let number = code(id).unwrap();
            let mut m = model(json!({}));
            m.complete(
                Request::Discover { target: false },
                Ok(json!({"button":id,"code":number,"source":"ir"})),
            );
            assert!(m.panels.last().unwrap().hint.contains(title));

            let mut m = model(json!({id:"disabled"}));
            m.buttons(false);
            let i = m.rows().iter().position(|r| r.title == title).unwrap();
            m.select(i);
            m.activate();
            assert_eq!(m.panels.last().unwrap().title, title);
            assert_eq!(m.source, id);
        }
    }

    #[test]
    fn every_button_is_accessible_even_when_back_cancels_discovery() {
        for &(_, key) in BUTTONS {
            let mut m = model(json!({}));
            for target in [false, true] {
                m.buttons(target);
                let rows = &m.panels.last().unwrap().rows;
                let i = rows
                    .iter()
                    .position(|row| matches!(row.op,Op::Pick(k,t) if k==key && target==t))
                    .unwrap();
                m.select(i);
                m.activate();
            }
            let Some(Request::Configure(config)) = m.next else {
                panic!()
            };
            assert_eq!(config["key"], key);
            assert_eq!(config["binding"]["inputs"]["button"], key);
        }
    }
    #[test]
    fn changing_custom_rules_warns_before_replacing_them() {
        let action = json!({"function":"screen_off","inputs":{}, "appId":"youtube"});
        for binding in [
            action.clone(),
            json!([action, {"function":"screen_off","inputs":{}}]),
        ] {
            let mut m = model(json!({"red":binding}));
            m.select(2);
            m.activate();
            assert_eq!(m.rows()[0].title, "Single press");
            m.activate();
            let panel = m.panels.last().unwrap();
            assert!(panel.hint.contains("replaces"));
            assert!(matches!(panel.rows[panel.focus].op, Op::Back));
            m.activate();
            assert_eq!(m.status["config"]["red"], binding);
            assert!(m.next.is_none());
            m.activate();
            m.select(1);
            m.activate();
            assert_eq!(m.panels.last().unwrap().title, "What should it do?");
        }
    }

    #[test]
    fn long_log_entries_can_be_read_end_to_end() {
        let mut m = model(json!({}));
        m = m.with_log_wrap(|line| line.split_inclusive(' ').collect());
        let entry = "接続 failed ".repeat(100) + &"W".repeat(90);
        m.complete(Request::Logs, Ok(json!({"log":format!("older\n{entry}")})));
        let rows = &m.panels.last().unwrap().rows;
        assert!(rows.len() > 2);
        assert_eq!(rows.last().unwrap().title, "older");
        assert_eq!(
            rows[..rows.len() - 1]
                .iter()
                .map(|r| r.title.as_str())
                .collect::<String>(),
            entry
        );
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn recovery_remains_accessible_without_editable_state() {
        let mut m = Model::new();
        m.complete(
            Request::Status,
            Ok(json!({"status":{"installed":false,"config":{"red":"disabled"}}})),
        );
        assert_eq!(m.rows().len(), 2);
        m.complete(
            Request::Status,
            Ok(json!({"status":null,"statusError":"Invalid settings"})),
        );
        assert!(m.error.contains("Invalid settings"));
        m.select(0);
        m.activate();
        assert_eq!(
            m.rows()
                .iter()
                .map(|r| r.title.as_str())
                .collect::<Vec<_>>(),
            ["Startup and conflicts", "View recent log"]
        );
    }

    #[test]
    fn hovering_a_visible_row_keeps_the_same_click_target() {
        let mut m = Model::new();
        m.status = json!({"installed":true,"active":true,"config": {"red":"disabled","green":"disabled","yellow":"disabled","blue":"disabled","alexa":"disabled","netflix":"disabled","prime":"disabled"}});
        m.rebuild();
        m.select(8);
        assert_eq!(m.start, 1);
        m.select(7);
        assert_eq!(m.start, 1);
        m.select(2);
        assert_eq!(m.start, 0);
        m.category("picture");
        m.select(7);
        assert_eq!(m.panels.last().unwrap().start, 1);
        m.select(6);
        assert_eq!(m.panels.last().unwrap().start, 1);
        m.select(0);
        assert_eq!(m.panels.last().unwrap().start, 0);
    }

    #[test]
    fn discovery_explains_the_second_press_and_clears_after_cancel() {
        let mut m = Model::new();
        for (target, title) in [
            (false, "Press one remote button"),
            (true, "Press the target button"),
        ] {
            let job = Request::Discover { target };
            m.request(job.clone());
            assert_eq!(m.discovery.as_ref().unwrap().copy().0, title);
            m.complete(job, Err("cancelled".into()));
            assert!(m.discovery.is_none());
            assert!(m.error.is_empty());
        }
    }
}

#[test]
fn launcher_keeps_setup_and_never_offers_package_removal() {
    for installed in [false, true] {
        let mut model = Model::launcher();
        assert!(model.finish_input().is_err());
        let initial = model.next.take().unwrap();
        model.complete(
            initial,
            Ok(json!({"status":{"installed":installed,"active":installed,"config":{}}})),
        );
        model.select(0);
        model.activate();
        assert!(!model.rows().iter().any(|r| matches!(r.op, Op::Uninstall)));
        assert!(
            model
                .rows()
                .iter()
                .any(|r| matches!(r.op, Op::Request(Request::Logs)))
        );
    }
}
