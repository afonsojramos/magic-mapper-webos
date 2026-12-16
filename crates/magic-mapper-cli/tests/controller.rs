#![cfg(not(target_arch = "arm"))]
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::net::UnixDatagram,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Preview(PathBuf);
impl Preview {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(format!("/tmp/mm-test-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn call(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_mapperctl"))
            .arg("--preview")
            .arg(&self.0)
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let v = self.call(args);
        assert_eq!(v["ok"], true, "{}: {v}", args[0]);
        v
    }
    fn send(&self, msg: &str) {
        UnixDatagram::unbound()
            .unwrap()
            .send_to(msg.as_bytes(), self.0.join("control.sock"))
            .unwrap();
    }
    #[track_caller]
    fn until(&self, mut test: impl FnMut() -> bool) {
        let start = Instant::now();
        while !test() {
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.call(&["remove"]);
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn encode(v: Value) -> String {
    STANDARD.encode(v.to_string())
}

#[test]
fn legacy_install_configure_restart_and_remove() {
    let p = Preview::new("migration");
    fs::write(
        p.0.join("legacy.json"),
        r#"{"red":"disabled","settings_unknown":false}"#,
    )
    .unwrap();
    let first = p.ok(&["install"]);
    assert_eq!(first["migrated"], true);
    assert_eq!(first["status"]["config"], json!({"red":"disabled"}));
    assert_eq!(first["status"]["installed"], true);
    assert_eq!(first["status"]["active"], true);
    assert_eq!(p.ok(&["start"])["pid"], first["pid"]);
    assert_eq!(p.ok(&["install"])["migrated"], false);
    for invalid in [
        json!({"wrong":"disabled"}),
        json!({"red":{"function":"screen_off","inputs":{"bad":true}}}),
    ] {
        assert_eq!(p.call(&["configure", &encode(invalid)])["ok"], false);
        assert_eq!(p.ok(&["status"])["status"]["pid"], first["pid"]);
    }
    let mapping = json!({"netflix":[{"function":"launch_app","inputs":{"app_id":"com.ecklf.luma","app_title":"Música 📺"}},{"function":"press_button","inputs":{"button":"ok"}}]});
    let changed = p.ok(&["configure", &encode(mapping.clone())]);
    assert_eq!(changed["status"]["config"], mapping);
    assert_ne!(changed["pid"], first["pid"]);
    assert_eq!(
        p.ok(&["configure", &encode(mapping)])["pid"],
        changed["pid"]
    );
    p.ok(&[
        "configure-settings",
        &encode(json!({"ir_input_enabled":true})),
    ]);
    let state = p.ok(&["configure-settings", &encode(json!({"block_mouse":true}))]);
    assert_eq!(
        state["settings"],
        json!({"block_mouse":true,"ir_input_enabled":true,"ir_exclusive_mode":true})
    );
    assert_eq!(state["status"]["irInputDevice"], "preview");
    p.send("key 1037 1");
    p.send("key 1037 0");
    p.until(|| {
        p.ok(&["logs"])["log"]
            .as_str()
            .unwrap()
            .contains("Preview: press_button")
    });
    assert_eq!(p.ok(&["stop"])["stopped"], true);
    assert_eq!(p.ok(&["stop"])["stopped"], false);
    assert_eq!(p.ok(&["restart"])["status"]["active"], true);
    assert_eq!(p.ok(&["uninstall"])["uninstalling"], true);
    let status = p.ok(&["status"]);
    assert_eq!(status["status"]["installed"], false);
    assert_eq!(status["status"]["config"], json!({}));
    assert!(p.0.join("legacy.json").exists());
}

#[test]
fn discovery_uses_the_running_mapper_and_suppresses_actions() {
    let p = Preview::new("discovery");
    assert_eq!(p.call(&["discover", "a"])["ok"], false);
    p.ok(&["install"]);
    p.ok(&[
        "configure",
        &encode(json!({"netflix":{"function":"screen_off"}})),
    ]);
    for (id, key) in [("a", 1037), ("b", 412)] {
        p.ok(&["discover", id]);
        p.until(|| p.ok(&["status"])["status"]["discovery"]["phase"] == "armed");
        p.send(&format!("key {key} 1"));
        p.send(&format!("key {key} 0"));
        let get = || p.call(&["discovery-result", id]);
        p.until(|| get()["pending"] != true);
        if key == 412 {
            assert_eq!(get()["error"], "cancelled")
        } else {
            let result = get();
            assert_eq!(result["button"], "netflix");
            assert_eq!(result["code"], 1037);
            assert_eq!(result["source"], "bluetooth");
        }
        assert_eq!(p.ok(&["discovery-result", "other"])["pending"], true);
    }
    assert!(
        !p.ok(&["logs"])["log"]
            .as_str()
            .unwrap()
            .contains("screen_off")
    );
}

#[test]
fn regional_ir_discovery_ignores_pointer_and_roundtrips_a_mapping() {
    let p = Preview::new("regional");
    p.ok(&["install"]);
    p.ok(&[
        "configure-settings",
        &encode(json!({"ir_input_enabled":true})),
    ]);
    p.ok(&["discover", "region"]);
    p.until(|| p.ok(&["status"])["status"]["discovery"]["phase"] == "armed");
    for key in [0, 272, 1198, 65535, 1040] {
        p.send(&format!("key {key} 1 ir"));
        p.send(&format!("key {key} 0 ir"));
    }
    let get = || p.call(&["discovery-result", "region"]);
    p.until(|| get()["pending"] != true);
    let result = get();
    assert_eq!(result["button"], "code_1040");
    assert_eq!(result["source"], "ir");
    assert_eq!(result["code"], 1040);
    let binding = json!({"function":"press_button","inputs":{"button":"code_1041"}});
    p.ok(&[
        "edit-button",
        &encode(json!({"key": result["button"], "previous":null,"binding":binding})),
    ]);
    assert_eq!(p.ok(&["restart"])["status"]["config"]["code_1040"], binding);
    for key in ["code_1037", "code_01040", "code_1198"] {
        assert_eq!(
            p.call(&[
                "edit-button",
                &encode(json!({"key":key,"previous":null,"binding":"disabled"}))
            ])["ok"],
            false
        );
    }
    p.send("key 1040 1 ir");
    p.send("key 1040 0 ir");
    p.until(|| {
        p.ok(&["logs"])["log"]
            .as_str()
            .unwrap()
            .contains("Preview: press_button")
    });
}

#[test]
fn install_refuses_an_unrelated_hook_and_preserves_existing_files() {
    let p = Preview::new("hook");
    fs::create_dir(p.0.join("init.d")).unwrap();
    let path = p.0.join("init.d/z-magic-mapper");
    fs::write(&path, "unrelated").unwrap();
    fs::write(p.0.join("legacy.json"), r#"{"red":"disabled"}"#).unwrap();
    assert_eq!(p.ok(&["status"])["status"]["installed"], false);
    assert_eq!(p.call(&["install"])["ok"], false);
    assert!(!p.0.join("config.json").exists());
    p.ok(&["remove"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "unrelated");
    fs::remove_file(path).unwrap();
    let installed = p.ok(&["install"]);
    assert_eq!(installed["migrated"], true);
    assert_eq!(installed["status"]["config"], json!({"red":"disabled"}));
}

#[test]
fn start_only_migrates_owned_hooks() {
    let p = Preview::new("old-hooks");
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let foreign = hooks.join("70-magic-mapper");
    let script = "# unrelated to com.github.afonsojramos.magicmapper\nexit 0\n";
    fs::write(&foreign, script).unwrap();
    assert_eq!(p.ok(&["start"])["status"]["installed"], false);
    assert!(!hooks.join("z-magic-mapper").exists());
    let old = hooks.join("50-magic-mapper");
    fs::write(
        &old,
        r#"#!/bin/sh
APP_DIR=/media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper
/usr/bin/python3 "$APP_DIR/runtime/mapperctl.py" start >/dev/null 2>&1
"#,
    )
    .unwrap();
    assert_eq!(p.ok(&["status"])["status"]["installed"], true);
    assert_eq!(p.ok(&["start"])["status"]["installed"], true);
    assert!(!old.exists());
    assert!(hooks.join("z-magic-mapper").is_file());
    p.ok(&["remove"]);
    assert_eq!(fs::read_to_string(foreign).unwrap(), script);
}

#[test]
fn install_removes_only_the_upstream_start_script() {
    let p = Preview::new("upstream-hook");
    fs::create_dir(p.0.join("init.d")).unwrap();
    let hook = p.0.join("init.d/start_magic_mapper");
    let unrelated = "echo /home/root/magic_mapper.py\n";
    fs::write(&hook, unrelated).unwrap();
    p.ok(&["install"]);
    assert_eq!(fs::read_to_string(&hook).unwrap(), unrelated);
    let backup = "SCRIPT=/home/root/magic_mapper.py\ncp \"$SCRIPT\" /tmp/copy";
    fs::write(&hook, backup).unwrap();
    p.ok(&["install"]);
    assert_eq!(fs::read_to_string(&hook).unwrap(), backup);
    p.ok(&["remove"]);
    assert_eq!(fs::read_to_string(&hook).unwrap(), backup);
    let supervisor = r#"#!/bin/bash
SCRIPT=/home/root/magic_mapper.py
start() {
  nohup "$0" run >> "$LOG" 2>&1 &
}
run() {
  "$PYTHON" -u "$SCRIPT" &
}
"#;
    fs::write(&hook, supervisor).unwrap();
    p.ok(&["remove"]);
    assert_eq!(fs::read_to_string(&hook).unwrap(), supervisor);
    p.ok(&["install"]);
    assert!(!hook.exists());
    fs::write(
        &hook,
        "  nohup /usr/bin/python3 -u /home/root/magic_mapper.py > /tmp/magic_mapper.log 2>&1 &\n",
    )
    .unwrap();
    p.ok(&["install"]);
    assert!(!hook.exists());
}

#[test]
fn dangling_hook_is_a_conflict() {
    let p = Preview::new("hook-link");
    fs::create_dir(p.0.join("init.d")).unwrap();
    let hook = p.0.join("init.d/z-magic-mapper");
    std::os::unix::fs::symlink("missing", &hook).unwrap();
    assert_eq!(p.call(&["install"])["ok"], false);
    p.ok(&["remove"]);
    assert!(hook.is_symlink());
}

#[test]
fn unreachable_owner_prevents_cleanup() {
    let p = Preview::new("occupied");
    let lock = fs::File::create(p.0.join("daemon.lock")).unwrap();
    lock.try_lock().unwrap();
    fs::write(p.0.join("config.json"), "{}").unwrap();
    assert_eq!(p.call(&["remove"])["ok"], false);
    assert!(p.0.join("config.json").exists());
    assert!(p.0.join("daemon.lock").exists());
    drop(lock);
    p.ok(&["remove"]);
}

#[test]
fn failed_status_writes_recover_without_losing_actions() {
    let p = Preview::new("degraded");
    p.ok(&["install"]);
    let state = p.ok(&[
        "configure",
        &encode(json!({"red":{"function":"screen_off","appId":"a"}})),
    ]);
    let status = p.0.join("status.json");
    fs::remove_file(&status).unwrap();
    fs::create_dir(&status).unwrap();
    p.ok(&["discover", "retry"]);
    let log = || p.ok(&["logs"])["log"].as_str().unwrap().to_owned();
    p.until(|| log().contains("Cannot save"));
    fs::remove_dir(&status).unwrap();
    p.until(|| p.call(&["status"])["status"]["discovery"]["phase"] == "armed");
    p.send("key 412 1");
    p.send("key 412 0");
    for id in ["a", "b", "a"] {
        p.send(&format!("foreground {id}"));
        p.send("key 398 1");
        p.send("key 398 0");
    }
    p.until(|| log().matches("Preview: screen_off").count() == 2);
    assert_eq!(p.ok(&["status"])["status"]["pid"], state["pid"]);
    assert_eq!(log().matches("Cannot save").count(), 1);
}

#[test]
fn discovery_reused_after_restart_waits_for_a_new_press() {
    let p = Preview::new("new-session");
    p.ok(&["install"]);
    for (name, code) in [("red", 398), ("green", 399)] {
        p.ok(&["discover", "pair"]);
        p.until(|| p.ok(&["status"])["status"]["discovery"]["phase"] == "armed");
        let result = || p.ok(&["discovery-result", "pair"]);
        assert_eq!(result()["pending"], true);
        p.send(&format!("key {code} 1"));
        p.send(&format!("key {code} 0"));
        p.until(|| result()["pending"] != true);
        assert_eq!(result()["button"], name);
        if name == "red" {
            p.ok(&["restart"]);
        }
    }
}

#[test]
fn preview_keeps_queued_keys_while_foreground_replies_arrive() {
    let p = Preview::new("foreground-burst");
    p.ok(&["install"]);
    p.ok(&[
        "configure",
        &encode(json!({"red":{"function":"screen_off","appId":"a"},"green":{"function":"toggle_piccap"}})),
    ]);
    for round in 1..=5 {
        for app in ["a", "b", "a", "b"] {
            p.send(&format!("foreground {app}"));
            p.send("key 398 1");
            p.send("key 398 0");
            p.send("key 399 1");
            p.send("key 399 0");
        }
        p.until(|| {
            let response = p.ok(&["logs"]);
            let log = response["log"].as_str().unwrap();
            log.matches("Preview: toggle_piccap").count() == round * 4
                && log.matches("Preview: screen_off").count() == round * 2
        });
    }
}

#[test]
fn luma_only_moves_its_own_shortcut() {
    let p = Preview::new("shortcut");
    assert_eq!(p.call(&["luma-shortcut", "red"])["ok"], false);
    fs::create_dir_all(p.0.join("init.d")).unwrap();
    let hook = p.0.join("init.d/66-luma-shortcut");
    fs::write(&hook, "owned by Luma").unwrap();
    assert_eq!(p.call(&["install"])["ok"], false);
    fs::remove_file(hook).unwrap();
    p.ok(&["install"]);
    let manual = json!({"netflix":{"function":"launch_app","inputs":{"app_id":"com.ecklf.luma","app_title":"Luma"}},"blue":"disabled"});
    p.ok(&["configure", &encode(manual.clone())]);
    let shortcut = |key| p.ok(&["luma-shortcut", key]);
    assert_eq!(shortcut("status"), json!({"ok":true,"button":"off"}));
    assert_eq!(p.call(&["luma-shortcut", "home"])["ok"], false);
    assert_eq!(shortcut("red")["button"], "red");
    assert_eq!(shortcut("blue")["button"], "conflict");
    assert_eq!(shortcut("netflix")["button"], "conflict");
    assert_eq!(shortcut("status")["button"], "red");
    assert_eq!(shortcut("green")["button"], "green");
    assert_eq!(shortcut("status")["button"], "green");
    assert_eq!(shortcut("off")["button"], "off");
    assert_eq!(p.ok(&["status"])["status"]["config"], manual);
}

#[test]
fn editor_merges_other_buttons_and_preserves_a_paused_mapper() {
    let p = Preview::new("editor");
    p.ok(&["install"]);
    let edit = |key| {
        p.ok(&[
            "edit-button",
            &encode(json!({"key":key,"previous":null,"binding":"disabled"})),
        ])
    };
    let shortcut = |key| p.ok(&["luma-shortcut", key]);
    shortcut("red");
    assert_eq!(edit("green")["status"]["config"]["green"], "disabled");
    assert_eq!(edit("red")["stale"], true);
    assert_eq!(shortcut("status")["button"], "red");
    p.ok(&["stop"]);
    assert_eq!(shortcut("status")["button"], "inactive");
    assert_eq!(shortcut("blue")["button"], "inactive");
    assert_eq!(shortcut("off")["button"], "off");
    let status = p.ok(&["status"]);
    assert_eq!(status["status"]["config"], json!({"green":"disabled"}));
    assert_eq!(status["status"]["active"], false);
}
