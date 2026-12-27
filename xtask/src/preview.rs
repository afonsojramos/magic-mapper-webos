use crate::{Result, command};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const HOME: &str = "expect=Remote buttons";
const DONE: &str = "click=1460:755";
const CAPTURES: &str = "build/preview";

pub fn run() -> Result<()> {
    // Keep the controller's Unix socket path short, including on macOS.
    let dir = tempfile::Builder::new()
        .prefix("mm-ui-")
        .tempdir_in("/tmp")?;
    let preview = Preview(dir.path());
    let result = preview.first_install().and_then(|_| preview.exercise());
    // Stop the detached daemon before the temporary directory disappears,
    // including on a failed script, timeout, or unexpected saved mapping.
    let cleanup = preview.controller("remove");
    result?;
    cleanup?;
    println!("Native SDL navigation, mapping, settings and controller lifecycle passed.");
    Ok(())
}

fn check(label: &str, actual: &Value, expected: impl Into<Value>) -> Result<()> {
    let expected = expected.into();
    if actual != &expected {
        return Err(format!("{label}: expected {expected}, got {actual}").into());
    }
    Ok(())
}

struct Preview<'a>(&'a Path);

impl Preview<'_> {
    fn controller(&self, verb: &str) -> Result<Value> {
        let out = command(
            Command::new("target/debug/mapperctl")
                .arg("--preview")
                .arg(self.0)
                .arg(verb),
            60,
        )?;
        let reply: Value = serde_json::from_slice(&out.stdout)?;
        check(verb, &reply["ok"], true)?;
        Ok(reply)
    }

    fn status(&self) -> Result<Value> {
        Ok(self.controller("status")?["status"].take())
    }

    fn ui(&self, steps: &[&str]) -> Result<()> {
        command(
            Command::new("target/debug/magic-mapper")
                .arg("--preview")
                .arg(self.0)
                .arg("--script")
                .arg(steps.join(",")),
            60,
        )?;
        Ok(())
    }

    fn first_install(&self) -> Result<()> {
        fs::create_dir_all(CAPTURES)?;
        self.ui(&[
            "capture=build/preview/intro.bmp,ok,capture=build/preview/first.bmp",
            "key=ir:773,expect=What should it do?,capture=build/preview/home.bmp",
            "right,expect=Open an app,capture=build/preview/apps.bmp",
            "right,expect=Open an app,ok",
            HOME,
            "capture=build/preview/mapped.bmp",
        ])?;
        let state = self.status()?;
        check(
            "IR on first setup",
            &state["settings"]["ir_input_enabled"],
            true,
        )?;
        check(
            "quick app",
            &state["config"]["home"]["inputs"]["app_id"],
            "com.ecklf.luma",
        )?;
        self.controller("remove")?;
        Ok(())
    }

    fn exercise(&self) -> Result<()> {
        fs::create_dir_all(CAPTURES)?;
        let capture = |name: &str| format!("capture={CAPTURES}/{name}.bmp");
        let hooks = self.0.join("init.d");
        fs::create_dir_all(&hooks)?;
        let fixtures = [
            (
                hooks.join("start_magic_mapper"),
                "/usr/bin/python3 -u /home/root/magic_mapper.py",
            ),
            (hooks.join("66-luma-shortcut"), "fixture"),
            (self.0.join("inputhook"), "fixture"),
        ];
        for (file, body) in &fixtures {
            fs::write(file, body)?;
        }
        self.ui(&[
            &capture("conflict-home"),
            "up,right,expect=Settings",
            &capture("warning-first"),
            "right,expect=Startup and conflicts,right,expect=Disable at startup?,down,right,expect=Disable at startup?,left,expect=Startup and conflicts",
            &capture("conflicts"),
            "left,left",
            HOME,
        ])?;
        for (file, body) in fixtures {
            if fs::read_to_string(&file)? != body {
                return Err("Diagnostics changed a fixture".into());
            }
            fs::remove_file(file)?;
        }
        let hook = hooks.join("inputhook");
        let body =
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
        fs::write(&hook, body)?;
        self.ui(&[
            "ok,expect=Startup and conflicts,right,expect=Disable at startup?,down,ok,expect=Startup and conflicts",
            &capture("restore-startup"),
        ])?;
        if hook.exists() {
            return Err("Input Hook was not paused".into());
        }
        self.ui(&["up,right,down,down,right,right,expect=Restore at startup?,down,ok,expect=Startup and conflicts"])?;
        if fs::read_to_string(&hook)? != body {
            return Err("Input Hook changed on restore".into());
        }
        fs::remove_file(hook)?;
        fs::write(
            self.0.join("legacy.json"),
            serde_json::to_vec(&json!({
                "netflix":"disabled",
                "alexa":"disabled",
                "prime":{"function":"launch_app","inputs":{"app_id":"cdp-30","app_title":"Plex"}}
            }))?,
        )?;
        self.ui(&[
            "up,ok,expect=Settings",
            &capture("setup"),
            "ok,expect=Settings",
            &capture("settings"),
            "click=1300:762,expect=Settings,click=1300:820,expect=Uninstall Magic Mapper?",
            &capture("uninstall"),
            "left,up,right,expect=Startup and conflicts,left,up,right,expect=What the mapper sees,left,left",
            HOME,
        ])?;
        let state = self.status()?;
        check("import Netflix", &state["config"]["netflix"], "disabled")?;
        check("install", &state["installed"], true)?;

        self.ui(&[
            HOME,
            &capture("buttons"),
            "down,right,expect=Alexa,right,expect=What should it do?",
            &capture("catalog"),
            "down,down,ok,expect=Picture & screen,down,down,ok,expect=Set OLED light,right",
            &capture("level"),
            "back,expect=Picture & screen,back,expect=What should it do?,left,expect=Alexa,left",
            HOME,
            "click=1690:207",
            &capture("map-button"),
            "key=1044,expect=What should it do?,down,ok,expect=Basic,ok",
            HOME,
        ])?;
        check("Rakuten", &self.status()?["config"]["rakuten"], "disabled")?;
        self.ui(&[
            "down,ok,ok,down,down,ok,down,down,ok,right,down,down,ok",
            HOME,
        ])?;
        check(
            "OLED light",
            &self.status()?["config"]["alexa"]["inputs"]["backlight"],
            51,
        )?;

        self.ui(&[
            "ok,key=399,down,ok,down,ok,expect=Open an app,ok,expect=Open Luma,down,ok",
            HOME,
        ])?;
        check(
            "open Luma",
            &self.status()?["config"]["green"]["inputs"]["app_id"],
            "com.ecklf.luma",
        )?;
        self.ui(&["ok,key=400,down,ok,down,down,ok,key=207", HOME])?;
        check(
            "copy Play",
            &self.status()?["config"]["yellow"]["inputs"]["button"],
            "play",
        )?;

        self.ui(&[
            "click=1790:84,expect=Settings,right,ok,expect=Settings",
            "ok,expect=Settings,down,down,down,down,right,expect=What the mapper sees",
            "back,down,down,ok,expect=Uninstall Magic Mapper?,back,back",
            HOME,
        ])?;
        let state = self.status()?;
        check(
            "IR stays enabled",
            &state["settings"]["ir_input_enabled"],
            true,
        )?;
        check(
            "re-enable pointer",
            &state["settings"]["block_mouse"],
            false,
        )?;
        self.ui(&[
            "up,right,ok,expect=Settings,left,down,down,right,expect=Alexa,down,down,down,down,right,ok",
            HOME,
        ])?;
        let state = self.status()?;
        check("disable pointer", &state["settings"]["block_mouse"], true)?;
        if state["config"].get("alexa").is_some() {
            return Err("Alexa mapping still present after removal".into());
        }
        self.ui(&["up,ok,down,down,ok,back", HOME, "down,ok", HOME])?;
        check("restart mapper", &self.status()?["active"], true)?;

        self.ui(&[
            "ok,key=401,down,down,down,ok,down,ok,expect=Call a URL,ok,text=http://localhost/,click=375:487",
            &capture("keyboard"),
            DONE,
            "down,right,down,ok,text=X-Test: yes",
            DONE,
            "down,ok,text=evening",
            DONE,
            "down,ok",
            HOME,
        ])?;
        check(
            "webhook",
            &self.status()?["config"]["blue"]["inputs"],
            json!({
                "url":"http://localhost/q", "method":"POST", "headers":["X-Test: yes"], "data":"evening"
            }),
        )?;
        self.ui(&[
            "up,ok,down,ok,expect=Choose a button",
            "ok,expect=What should it do?,down,ok,down,down,down,down,ok,expect=Copy a button,down,ok",
            HOME,
        ])?;
        check(
            "copy 1",
            &self.status()?["config"]["0"]["inputs"]["button"],
            "1",
        )?;

        self.ui(&[
            "ok,key=1040,expect=What should it do?",
            &capture("regional"),
            "down,down,down,ok,down,down,down,down,down,down,ok,expect=Call a Luna service,right,right,right",
            &capture("luna"),
            "down,down,ok",
            HOME,
        ])?;
        check(
            "regional key and Luna payload",
            &self.status()?["config"]["code_1040"]["inputs"],
            json!({"endpoint":"luna://com.webos.audio/setVolume","payload":{"volume":20}}),
        )?;
        self.catalog()?;
        let original = self.status()?["config"].clone();
        let backup = "up,ok,down,down,down,ok,expect=Mapping backup";
        self.ui(&[
            backup,
            "ok,expect=Mapping backup",
            &capture("export"),
            "left,left",
            HOME,
        ])?;
        let preset = "ok,key=398,down,down,down,ok,down,down,down,down,down,down,down,ok,expect=Home Assistant,ok,text=demo";
        self.ui(&[
            preset,
            DONE,
            "down,down,down,down,down,ok,expect=Run test?,down,ok,expect=Home Assistant",
        ])?;
        check(
            "test without saving",
            &self.status()?["config"],
            original.clone(),
        )?;
        self.ui(&[preset, DONE, "down,down,down,down,ok", HOME])?;
        check(
            "webhook preset",
            &self.status()?["config"]["red"]["inputs"],
            json!({"method":"POST","url":"http://homeassistant.local:8123/api/webhook/demo"}),
        )?;
        self.ui(&[
            "ok,key=398,expect=Red,down,right,expect=What should it do?,down,ok,ok",
            HOME,
        ])?;
        self.ui(&[
            "ok,key=398,down,down,right,down,down,ok,down,down,ok,right,down,down,ok",
            HOME,
        ])?;
        self.ui(&[
            "ok,key=398,expect=Red",
            &capture("gestures"),
            "down,down,down,right,expect=App rules",
            &capture("rules"),
            "ok,ok,expect=What should it do?,down,ok,ok",
            HOME,
        ])?;
        let red = &self.status()?["config"]["red"];
        check("long press", &red["long"], "disabled")?;
        check("double press", &red["double"]["inputs"]["backlight"], 51)?;
        check("app rule", &red["short"][0]["appId"], "com.ecklf.luma")?;
        check("fallback", &red["short"][1]["appId"], "!")?;
        self.ui(&[
            backup,
            "down,ok,expect=Mapping backup,back,expect=Settings,back",
            HOME,
        ])?;
        check("import snapshot", &self.status()?["config"], original)?;
        let saved = self.status()?["config"].clone();
        self.controller("stop")?;
        self.ui(&[
            "up,right,down,down,down,down,down,right,right,expect=Disable Magic Mapper?",
            &capture("disable-mapper"),
            "down,ok,expect=Startup and conflicts",
        ])?;
        check("disable startup", &self.status()?["installed"], false)?;
        check(
            "saved while disabled",
            &self.status()?["config"],
            saved.clone(),
        )?;
        self.ui(&["ok", HOME])?;
        check("reenable", &self.status()?["config"], saved.clone())?;
        let luma = self
            .0
            .join("media/developer/apps/usr/palm/applications/com.ecklf.luma");
        fs::create_dir_all(&luma)?;
        let uninstall =
            "up,ok,down,down,down,down,down,down,ok,expect=Uninstall Magic Mapper?,down,ok";
        self.ui(&[uninstall])?;
        let shared = self.status()?;
        check("standalone removed", &shared["installed"], false)?;
        check("preserve Luma mappings", &shared["config"], saved)?;
        fs::remove_dir(&luma)?;
        self.ui(&["ok", HOME])?;
        self.ui(&[uninstall])?;
        let state = self.status()?;
        check("uninstall", &state["installed"], false)?;
        check("clear mappings", &state["config"], json!({}))?;
        for name in ["buttons", "catalog", "level", "keyboard"] {
            let bitmap = fs::read(format!("{CAPTURES}/{name}.bmp"))?;
            if !bitmap.starts_with(b"BM") || bitmap.len() <= 54 {
                return Err(format!("Invalid bitmap for {name}").into());
            }
            let mut seen = [false; 256];
            for &byte in &bitmap[54..] {
                seen[usize::from(byte)] = true;
            }
            if seen.into_iter().filter(|v| *v).count() <= 50 {
                return Err(format!("Too few distinct pixel values for {name}").into());
            }
        }
        Ok(())
    }

    fn catalog(&self) -> Result<()> {
        let catalog: Value =
            serde_json::from_slice(&fs::read("crates/magic-mapper-core/action_catalog.json")?)?;
        let categories = catalog["categories"]
            .as_array()
            .ok_or("Missing categories")?;
        let actions = catalog["actions"].as_array().ok_or("Missing actions")?;
        let mut count = 0;
        // Reopen the first mapping for each editor and read back its saved defaults.
        for (index, category) in categories.iter().enumerate() {
            let title = if category["id"] == "common" {
                "Basic"
            } else {
                category["title"].as_str().ok_or("Missing category title")?
            };
            let rows = actions.iter().filter(|a| a["category"] == category["id"]);
            for (row, action) in rows.enumerate() {
                let id = action["id"].as_str().ok_or("Missing action ID")?;
                let inputs = action["inputs"].as_array().ok_or("Missing action inputs")?;
                let mut script = format!(
                    "down,ok,expect=0,ok{},ok,expect={title}{},ok",
                    ",down".repeat(index + 1),
                    ",down".repeat(row)
                );
                match action["editor"].as_str() {
                    Some("apps") => script.push_str(",ok,down,ok"),
                    Some("button") => script.push_str(",key=207"),
                    Some("instant") if id != "disabled" => script.push_str(",ok"),
                    Some("instant") => (),
                    Some("fields") => {
                        script.push_str(",expect=");
                        script.push_str(action["title"].as_str().ok_or("Missing action title")?);
                        for field in inputs {
                            let text = match field["name"].as_str() {
                                Some("url") => Some("https://example.test"),
                                Some("ip") => Some("127.0.0.1"),
                                Some("address") => Some("aa:bb:cc:dd:ee:ff"),
                                Some("port") => Some("1234"),
                                Some("command") => Some("hello"),
                                _ => None,
                            };
                            if let Some(text) = text {
                                script.push_str(&format!(",ok,text={text},{DONE}"));
                            }
                            script.push_str(",down");
                        }
                        script.push_str(",ok");
                    }
                    _ => return Err(format!("Unknown editor for {id}").into()),
                }
                self.ui(&[&script, HOME])?;
                let state = self.status()?;
                let saved = &state["config"]["0"];
                check(id, saved.get("function").unwrap_or(saved), id)?;
                if action["editor"] == "fields" {
                    for field in inputs {
                        if let Some(default) = field.get("default") {
                            let name = field["name"].as_str().ok_or("Missing field name")?;
                            check(
                                &format!("{id}.{name}"),
                                &saved["inputs"][name],
                                default.clone(),
                            )?;
                        }
                    }
                }
                count += 1;
            }
        }
        if count != actions.len() {
            return Err("Catalog includes actions outside the tested categories".into());
        }
        println!("Saved and read back all {count} native actions.");
        Ok(())
    }
}
