#![cfg(not(target_arch = "arm"))]
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    os::unix::net::UnixDatagram,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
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
fn mapper_releases_descriptors_inherited_from_its_launcher() {
    let p = Preview::new("descriptors");
    // The duplicate stands in for a service socket without close-on-exec.
    // The pipe reaches end of file only when every process has released it.
    let mut child = Command::new("/bin/sh")
        .args(["-c", r#"exec "$0" "$@" 9>&1"#])
        .arg(env!("CARGO_BIN_EXE_mapperctl"))
        .arg("--preview")
        .arg(&p.0)
        .arg("install")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reply = String::new();
        out.read_to_string(&mut reply).unwrap();
        let _ = sender.send(reply);
    });
    assert!(child.wait().unwrap().success());
    let reply = receiver
        .recv_timeout(Duration::from_secs(4))
        .expect("the mapper still holds its launcher's descriptor");
    assert_eq!(serde_json::from_str::<Value>(&reply).unwrap()["ok"], true);
    assert_eq!(p.ok(&["status"])["status"]["active"], true);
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
    assert_eq!(first["firstSetup"], false);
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
fn uninstall_keeps_mappings_for_an_installed_but_disabled_luma() {
    let p = Preview::new("uninstall-shared");
    let app =
        p.0.join("media/developer/apps/usr/palm/applications/com.ecklf.luma");
    fs::create_dir_all(&app).unwrap();
    p.ok(&["install"]);
    let mappings = json!({"blue":"disabled"});
    p.ok(&["configure", &encode(mappings.clone())]);
    p.ok(&["export"]);
    p.ok(&["uninstall"]);
    assert!(!p.0.join("init.d/z-magic-mapper").exists());
    assert_eq!(p.ok(&["status"])["status"]["config"], mappings);
    assert!(p.0.join("settings.json").exists());
    assert!(p.0.join("mappings.json").exists());
}

#[test]
fn disabling_startup_keeps_only_the_cleanup_check() {
    let p = Preview::new("uninstall-disabled");
    p.ok(&["install"]);
    // An upgrade can go directly from a pre-cleanup installation to Disable.
    fs::remove_file(p.0.join("init.d/zz-magic-mapper-cleanup")).unwrap();
    fs::remove_file(p.0.join("cleanup-roots")).unwrap();
    let actions = p.ok(&["status", "diagnostics"]);
    p.ok(&[
        "change-startup",
        actions["startupActions"][0]["digest"].as_str().unwrap(),
    ]);
    assert!(!p.0.join("init.d/z-magic-mapper").exists());
    assert!(p.0.join("init.d/zz-magic-mapper-cleanup").is_file());
    assert!(p.0.join("config.json").exists());
    p.ok(&["uninstall"]);
    assert!(!p.0.join("config.json").exists());
    assert!(!p.0.join("init.d/zz-magic-mapper-cleanup").exists());
}

#[test]
fn uninstall_waits_for_optional_app_storage_and_recognizes_other_launchers() {
    let p = Preview::new("other-app-storage");
    let root = p.0.join("media/cryptofs/apps/usr/palm/applications");
    let app = root.join("other.launcher");
    fs::create_dir_all(&app).unwrap();
    let marker = app.join("magic-mapper-runtime");
    fs::write(&marker, "").unwrap();
    p.ok(&["install"]);
    p.ok(&["uninstall"]);
    assert!(p.0.join("config.json").exists());
    fs::rename(&root, p.0.join("offline")).unwrap();
    p.ok(&["install"]);
    p.ok(&["uninstall"]);
    assert!(p.0.join("config.json").exists());
    fs::rename(p.0.join("offline"), &root).unwrap();
    fs::remove_file(&marker).unwrap();
    let link = root.join("broken");
    std::os::unix::fs::symlink("missing", &link).unwrap();
    p.ok(&["install"]);
    p.ok(&["uninstall"]);
    assert!(p.0.join("config.json").exists());
    fs::remove_file(link).unwrap();
    p.ok(&["install"]);
    p.ok(&["uninstall"]);
    assert!(!p.0.join("config.json").exists());
    assert!(app.is_dir());
}

#[test]
fn uncertain_cleanup_never_blocks_the_mapper_or_deletes_data() {
    let p = Preview::new("cleanup-conflict");
    let check = p.0.join("init.d/zz-magic-mapper-cleanup");
    fs::create_dir(p.0.join("init.d")).unwrap();
    fs::write(&check, "foreign").unwrap();
    p.ok(&["install"]);
    p.ok(&["uninstall"]);
    assert_eq!(fs::read(&check).unwrap(), b"foreign");
    assert!(p.0.join("config.json").exists());
    fs::remove_file(&check).unwrap();
    p.ok(&["install"]);
    fs::write(p.0.join("cleanup-roots"), "broken").unwrap();
    p.ok(&["restart"]);
    p.ok(&["uninstall"]);
    assert!(p.0.join("config.json").exists());
    assert!(check.is_file());
}

#[test]
fn stale_discovery_status_cannot_arm_a_stopped_mapper() {
    let p = Preview::new("discovery-stopped");
    p.ok(&["install"]);
    p.ok(&["discover", "a"]);
    p.until(|| p.ok(&["discovery-result", "a"])["armed"] == true);
    let path = p.0.join("status.json");
    let state = fs::read(&path).unwrap();
    p.ok(&["stop"]);
    fs::write(path, state).unwrap();
    assert_eq!(
        p.call(&["discovery-result", "a"])["error"],
        "remote_missing"
    );
}

#[test]
fn discovery_tracks_ownership_while_held_and_after_replacement() {
    let p = Preview::new("discovery-replaced");
    p.ok(&["install"]);
    p.ok(&["discover", "a"]);
    let poll = || p.ok(&["discovery-result", "a"]);
    p.until(|| poll()["armed"] == true);
    p.send("key 398 1");
    p.until(|| poll()["armed"] == false);
    assert_eq!(poll()["current"], true);
    p.ok(&["discover", "b"]);
    p.until(|| poll()["current"] == false);
    p.send("key 398 0");
    p.until(|| p.ok(&["discovery-result", "b"])["armed"] == true);
    assert_eq!(poll()["current"], false);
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
        p.until(|| p.ok(&["discovery-result", id])["armed"] == true);
        assert_eq!(p.ok(&["discovery-result", "other"])["armed"], false);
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
fn existing_settings_do_not_restart_onboarding() {
    let p = Preview::new("preserve-ir");
    fs::write(p.0.join("settings.json"), r#"{"ir_input_enabled":false}"#).unwrap();
    let result = p.ok(&["install"]);
    assert_eq!(result["firstSetup"], false);
    assert_eq!(result["status"]["settings"]["ir_input_enabled"], false);
}

#[test]
fn legacy_default_upgrades_once_and_explicit_opt_out_survives_restarts() {
    let p = Preview::new("upgrade-ir");
    fs::write(
        p.0.join("settings.json"),
        r#"{"block_mouse":true,"ir_input_enabled":false,"ir_exclusive_mode":true}"#,
    )
    .unwrap();
    let first = p.ok(&["install"]);
    assert_eq!(first["firstSetup"], false);
    assert_eq!(
        first["status"]["settings"],
        json!({"block_mouse":true,"ir_input_enabled":true,"ir_exclusive_mode":true})
    );
    let off = p.ok(&[
        "configure-settings",
        &encode(json!({"ir_input_enabled":false})),
    ]);
    assert!(off["status"]["irInputDevice"].is_null());
    p.ok(&["configure-settings", &encode(json!({"block_mouse":false}))]);
    p.ok(&[
        "configure",
        &encode(json!({"red":{"function":"screen_off"},"green":{"function":"show_display_info"}})),
    ]);
    assert_eq!(
        p.ok(&["restart"])["status"]["settings"]["ir_input_enabled"],
        false
    );
    for command in ["398 1 ir", "398 0 ir", "399 1", "399 0"] {
        p.send(&format!("key {command}"));
    }
    let log = || p.ok(&["logs"])["log"].as_str().unwrap().to_owned();
    p.until(|| log().contains("Preview: show_display_info"));
    assert!(!log().contains("Preview: screen_off"));
}

#[test]
fn first_pointer_edit_also_upgrades_legacy_input_without_losing_mappings() {
    let p = Preview::new("upgrade-pointer");
    fs::write(
        p.0.join("settings.json"),
        r#"{"block_mouse":false,"ir_input_enabled":false,"ir_exclusive_mode":true}"#,
    )
    .unwrap();
    fs::write(p.0.join("config.json"), r#"{"home":"disabled"}"#).unwrap();
    let result = p.ok(&["configure-settings", &encode(json!({"block_mouse":true}))]);
    assert_eq!(result["status"]["settings"]["ir_input_enabled"], true);
    assert_eq!(result["status"]["settings"]["block_mouse"], true);
    assert_eq!(result["status"]["config"]["home"], "disabled");
}

#[test]
fn mirrored_keys_run_once_including_conditional_actions_and_double_presses() {
    let p = Preview::new("mirrored");
    p.ok(&["install"]);
    p.ok(&["configure",&encode(json!({
        "red":{"function":"screen_off","appId":"demo.app"},
        "green":{"short":{"function":"toggle_piccap"},"double":{"function":"toggle_eye_comfort"}},
        "blue":{"function":"show_display_info"}
    }))]);
    p.send("foreground demo.app");
    for steps in [
        &["398 1 ir", "398 1", "398 0 ir", "398 0"][..],
        &["398 1", "398 1 ir", "398 0", "398 0 ir"],
        &["398 1 ir", "398 0 ir", "398 1", "398 0"],
        &[
            "399 1 ir", "399 1", "399 0 ir", "399 0", "399 1", "399 1 ir", "399 0", "399 0 ir",
        ],
    ] {
        for step in steps {
            p.send(&format!("key {step}"));
        }
    }
    let log = || p.ok(&["logs"])["log"].as_str().unwrap().to_owned();
    p.until(|| log().contains("Preview: toggle_eye_comfort"));
    p.send("key 401 1");
    p.send("key 401 0");
    p.until(|| log().contains("Preview: show_display_info"));
    let result = log();
    assert_eq!(result.matches("Preview: screen_off").count(), 3, "{result}");
    assert_eq!(
        result.matches("Preview: toggle_eye_comfort").count(),
        1,
        "{result}"
    );
    assert!(!result.contains("Preview: toggle_piccap"));
}

#[test]
fn discovery_uses_either_receiver_without_restarting_or_running_actions() {
    let p = Preview::new("discovery-ir");
    assert_eq!(p.ok(&["install"])["firstSetup"], true);
    assert_eq!(p.ok(&["install"])["firstSetup"], false);
    p.ok(&[
        "configure",
        &encode(json!({"home":{"function":"screen_off"},"back":{"function":"screen_off"},"red":{"function":"show_display_info"}})),
    ]);
    let before = p.ok(&["status"])["status"].clone();
    assert_eq!(before["settings"]["ir_input_enabled"], true);
    for (id, commands) in [
        ("home", &["773 1 ir", "773 0 ir"][..]),
        ("back", &["412 1 ir", "412 0 ir"]),
        ("back-dual", &["412 1 ir", "412 1", "412 0 ir", "412 0"]),
        ("back-bt", &["412 1", "412 1 ir", "412 0", "412 0 ir"]),
        ("dual", &["773 1", "773 1 ir", "773 0", "773 0 ir"]),
        ("dual-ir", &["773 1 ir", "773 1", "773 0 ir", "773 0"]),
        ("dual-late", &["773 1 ir", "773 0 ir", "773 1", "773 0"]),
    ] {
        p.ok(&["discover", id]);
        p.until(|| {
            let d = &p.ok(&["status"])["status"]["discovery"];
            d["requestId"] == id && d["phase"] == "armed"
        });
        for command in commands {
            p.send(&format!("key {command}"));
        }
        let get = || p.call(&["discovery-result", id]);
        p.until(|| get()["pending"] != true);
        let result = get();
        if id.starts_with("back") {
            assert_eq!(result["error"], "cancelled");
        } else {
            assert_eq!(result["button"], "home");
            assert_eq!(
                result["source"],
                if id == "dual" { "bluetooth" } else { "ir" }
            );
        }
        let after = p.ok(&["status"]);
        assert_eq!(after["status"]["settings"], before["settings"]);
        assert_eq!(after["status"]["pid"], before["pid"]);
        assert_eq!(after["status"]["config"], before["config"]);
        assert_eq!(after["status"]["irInputDevice"], "preview");
    }
    for command in ["398 1", "398 0"] {
        p.send(&format!("key {command}"));
    }
    let log = || p.ok(&["logs"])["log"].as_str().unwrap().to_owned();
    p.until(|| log().contains("Preview: show_display_info"));
    assert!(!log().contains("Preview: screen_off"));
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
    assert_eq!(p.call(&["luma-shortcut", "back"])["ok"], false);
    assert_eq!(shortcut("home")["button"], "home");
    assert_eq!(shortcut("status")["button"], "home");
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
fn luma_moves_only_the_tagged_short_press() {
    let p = Preview::new("shortcut-gestures");
    p.ok(&["install"]);
    let shortcut = |key| p.ok(&["luma-shortcut", key]);
    let config = || p.ok(&["status"])["status"]["config"].clone();
    shortcut("red");
    let tagged = config()["red"].clone();
    let siblings = json!({"long":"disabled","double":{"function":"screen_off"}});
    let mut wrapped = siblings.clone();
    wrapped["short"] = tagged.clone();
    p.ok(&[
        "edit-button",
        &encode(json!({"key":"red","previous":tagged,"binding":wrapped})),
    ]);
    assert_eq!(shortcut("status")["button"], "red");
    assert_eq!(shortcut("red")["button"], "red");
    assert_eq!(config()["red"], wrapped);
    assert_eq!(shortcut("green")["button"], "green");
    assert_eq!(config(), json!({"red":siblings,"green":tagged}));
    assert_eq!(shortcut("red")["button"], "red");
    assert_eq!(config(), json!({"red":wrapped}));
    assert_eq!(shortcut("off")["button"], "off");
    assert_eq!(config(), json!({"red":siblings}));

    let mut scoped = tagged.clone();
    scoped["appId"] = json!("com.example.app");
    let manual = json!({"red":{"short":[tagged]},"blue":{"short":scoped},"green":{"long":tagged}});
    p.ok(&["configure", &encode(manual.clone())]);
    assert_eq!(shortcut("status")["button"], "off");
    assert_eq!(shortcut("red")["button"], "conflict");
    assert_eq!(shortcut("blue")["button"], "conflict");
    assert_eq!(shortcut("off")["button"], "off");
    assert_eq!(config(), manual);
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

#[test]
fn launcher_and_cli_share_one_runtime_and_preserve_unrelated_state() {
    let p = Preview::new("runtime");
    let runtime =
        magic_mapper_runtime::Runtime::preview(p.0.clone(), env!("CARGO_BIN_EXE_mapperctl").into())
            .unwrap();
    runtime.install().unwrap();
    let hooks = p.0.join("init.d");
    for path in [
        p.0.join("inputhook"),
        hooks.join("inputhook"),
        hooks.join("66-luma-shortcut"),
    ] {
        fs::write(path, "fixture").unwrap();
    }
    let report = runtime.diagnostics().unwrap();
    assert_eq!(report, p.ok(&["diagnose"])["diagnostics"]);
    for key in ["inputHookMarker", "inputHookStartup", "lumaShortcutHook"] {
        assert_eq!(report[key], true);
    }
    assert_eq!(report["pythonRunning"], false);
    assert_eq!(fs::read(hooks.join("inputhook")).unwrap(), b"fixture");
    let pid = runtime.status().unwrap()["pid"].clone();
    assert_eq!(pid, p.ok(&["status"])["status"]["pid"]);
    runtime
        .edit("red", &Value::Null, &json!("disabled"))
        .unwrap();
    assert_eq!(
        runtime
            .edit("red", &Value::Null, &json!({"function":"screen_off"}))
            .unwrap()["stale"],
        true
    );
    assert_eq!(runtime.luma_shortcut("red").unwrap()["button"], "conflict");
    runtime.stop().unwrap();
    assert_eq!(p.ok(&["status"])["status"]["active"], false);
}

#[test]
fn embedded_launcher_uses_its_own_hook_and_the_shared_mapping_store() {
    let p = Preview::new("embedded");
    let runtime = magic_mapper_runtime::Runtime::embedded_preview(
        p.0.clone(),
        env!("CARGO_BIN_EXE_mapperctl").into(),
    )
    .unwrap();
    assert!(runtime.install().is_err());
    assert!(runtime.start().is_err());
    assert!(!p.0.join("config.json").exists());
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let host = hooks.join("66-luma-shortcut");
    fs::write(&host, b"Luma startup").unwrap();
    let standalone = hooks.join("z-magic-mapper");
    let start = || runtime.luma_shortcut("red").unwrap();
    assert_eq!(start()["button"], "red");
    let state = runtime.status().unwrap();
    assert_eq!(state["installed"], true);
    assert_eq!(state["embedded"], true);
    assert_eq!(runtime.start().unwrap()["pid"], state["pid"]);
    assert_eq!(runtime.diagnostics().unwrap()["lumaShortcutHook"], true);
    let observed = p.ok(&["status"])["status"].clone();
    assert_eq!(observed["installed"], false);
    assert_eq!(observed["embedded"], true);
    assert_eq!(observed["pid"], state["pid"]);
    for cmd in ["install", "restart", "remove", "stop"] {
        assert_eq!(p.call(&[cmd])["ok"], false, "{cmd}");
    }
    assert_eq!(p.call(&["configure", &encode(json!({}))])["ok"], false);
    assert_eq!(runtime.status().unwrap()["pid"], state["pid"]);
    let apps = runtime.apps().unwrap();
    assert_eq!(apps.as_array().unwrap().len(), 2);
    assert_eq!(apps[0]["id"], "com.ecklf.luma");
    assert_eq!(apps[1]["id"], "com.webos.app.browser");
    assert_eq!(runtime.capabilities().unwrap()["piccap"], true);
    let action = json!({"function":"screen_off"});
    assert_eq!(runtime.test_action(&action).unwrap()["preview"], true);
    runtime.edit("blue", &Value::Null, &action).unwrap();
    runtime
        .configure_settings(&json!({"block_mouse":true}))
        .unwrap();
    assert_eq!(runtime.status().unwrap()["settings"]["block_mouse"], true);
    runtime.discover("learn").unwrap();
    p.until(|| runtime.status().unwrap()["discovery"]["phase"] == "armed");
    p.send("key 1037 1");
    p.send("key 1037 0");
    p.until(|| runtime.discovery_result("learn").unwrap()["button"] == "netflix");
    p.send("key 401 1");
    p.send("key 401 0");
    p.until(|| runtime.logs().unwrap().contains("Preview: screen_off"));
    assert_eq!(runtime.export().unwrap()["count"], 2);
    let replacement = runtime.configure(&json!({})).unwrap();
    let digest = replacement["status"]["configDigest"].as_str().unwrap();
    runtime.import(digest).unwrap();
    assert_eq!(runtime.luma_shortcut("status").unwrap()["button"], "red");
    assert_eq!(runtime.stop().unwrap()["stopped"], true);
    assert_eq!(p.call(&["remove"])["ok"], false);
    assert_eq!(start()["button"], "red");
    assert_eq!(runtime.status().unwrap()["active"], true);
    runtime.luma_shortcut("off").unwrap();
    assert!(!standalone.exists());
    assert_eq!(fs::read(&host).unwrap(), b"Luma startup");
    fs::remove_file(host).unwrap();
    assert_eq!(p.call(&["install"])["ok"], false);
    runtime.stop().unwrap();
    let installed = p.ok(&["install"]);
    assert_eq!(installed["status"]["config"], json!({"blue":action}));
    assert_eq!(installed["status"]["settings"]["block_mouse"], true);
    assert_eq!(installed["status"]["embedded"], false);
}

#[test]
fn embedded_launcher_never_takes_over_another_worker_or_hook() {
    let p = Preview::new("host-conflicts");
    let runtime = magic_mapper_runtime::Runtime::embedded_preview(
        p.0.clone(),
        env!("CARGO_BIN_EXE_mapperctl").into(),
    )
    .unwrap();
    let installed = p.ok(&["install"]);
    let hooks = p.0.join("init.d");
    let standalone = hooks.join("z-magic-mapper");
    let before = fs::read(&standalone).unwrap();
    let host = hooks.join("66-luma-shortcut");
    fs::write(&host, b"Luma startup").unwrap();
    assert!(runtime.stop().is_err());
    assert!(runtime.configure(&json!({"red":"disabled"})).is_err());
    assert_eq!(p.ok(&["status"])["status"]["pid"], installed["pid"]);
    p.ok(&["stop"]);
    assert!(runtime.start().is_err());
    assert_eq!(fs::read(&standalone).unwrap(), before);
    fs::remove_file(standalone).unwrap();
    let legacy = hooks.join("start_magic_mapper");
    let python = b"/usr/bin/python3 /home/root/magic_mapper.py\n";
    fs::write(&legacy, python).unwrap();
    assert!(runtime.start().is_err());
    assert_eq!(fs::read(&legacy).unwrap(), python);
    fs::remove_file(legacy).unwrap();
    fs::create_dir(p.0.join("luma-shortcut")).unwrap();
    let worker = fs::File::create(p.0.join("luma-shortcut/worker.lock")).unwrap();
    worker.try_lock().unwrap();
    assert!(runtime.luma_shortcut("netflix").is_err());
    assert_eq!(runtime.status().unwrap()["config"], json!({}));
    // A concurrent test can fork and inherit this descriptor before exec.
    worker.unlock().unwrap();
    drop(worker);
    assert_eq!(runtime.start().unwrap()["started"], true);
    runtime.stop().unwrap();
    assert_eq!(fs::read(&host).unwrap(), b"Luma startup");
}

#[test]
fn paused_launcher_keeps_ownership_until_its_hook_is_removed() {
    let p = Preview::new("other-launcher");
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let host = hooks.join("66-example-launcher");
    fs::write(&host, b"example startup").unwrap();
    let lock = p.0.join("daemon.lock");
    for bad in ["../other", "z-magic-mapper", "50-magic-mapper", "."] {
        fs::write(&lock, bad).unwrap();
        assert_eq!(p.call(&["install"])["ok"], false);
    }
    fs::write(&lock, "66-example-launcher").unwrap();
    assert_eq!(p.call(&["install"])["ok"], false);
    assert_eq!(p.call(&["remove"])["ok"], false);
    assert_eq!(fs::read(&host).unwrap(), b"example startup");
    fs::remove_file(host).unwrap();
    assert_eq!(p.ok(&["install"])["status"]["active"], true);
    assert!(fs::read(lock).unwrap().is_empty());
}

#[test]
fn test_action_validates_without_mutating_state() {
    let p = Preview::new("test-action");
    let before = p.ok(&["install"])["status"].clone();
    let ok = p.ok(&[
        "test-action",
        &encode(json!({"function":"show_display_info"})),
    ]);
    assert_eq!(ok["preview"], true);
    for value in [
        json!({"function":"unknown"}),
        json!({"function":"luna_call","inputs":{"endpoint":"luna://unknown/run","payload":{}}}),
        json!([]),
    ] {
        assert_eq!(p.call(&["test-action", &encode(value)])["ok"], false);
    }
    let after = p.ok(&["status"])["status"].clone();
    for field in ["pid", "config", "settings"] {
        assert_eq!(after[field], before[field]);
    }
}

#[test]
fn backup_validates_before_replacing_and_never_touches_settings() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let p = Preview::new("backup");
    p.ok(&["install"]);
    let old = json!({"red":"disabled"});
    let digest = p.ok(&["configure", &encode(old.clone())])["status"]["configDigest"].clone();
    p.ok(&["export"]);
    let path = p.0.join("mappings.json");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let bytes = fs::read(&path).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), old);
    let current = p.ok(&["configure", &encode(json!({"blue":"disabled"}))])["status"].clone();
    assert_eq!(p.ok(&["import", digest.as_str().unwrap()])["stale"], true);
    for invalid in [
        b"invalid".to_vec(),
        br#"{"red":{"function":"unknown"}}"#.to_vec(),
        vec![b' '; 1024 * 1024 + 1],
    ] {
        fs::write(&path, invalid).unwrap();
        assert_eq!(p.call(&["import"])["ok"], false);
        assert_eq!(p.ok(&["status"])["status"]["pid"], current["pid"]);
    }
    fs::remove_file(&path).unwrap();
    symlink(p.0.join("config.json"), &path).unwrap();
    assert_eq!(p.call(&["import"])["ok"], false);
    fs::remove_file(&path).unwrap();
    fs::write(&path, bytes).unwrap();
    let state = p.ok(&["import", current["configDigest"].as_str().unwrap()])["status"].clone();
    assert_eq!(state["config"], old);
    assert_eq!(state["settings"], current["settings"]);
    p.ok(&["stop"]);
    assert_eq!(p.ok(&["import"])["status"]["active"], false);
    fs::write(&path, br#"{"green":"disabled"}"#).unwrap();
    let paused = p.ok(&["import"]);
    assert_eq!(paused["status"]["active"], false);
    assert_eq!(paused["status"]["config"], json!({"green":"disabled"}));
}

#[test]
fn gestures_reach_workers_while_idle_and_after_foreground_lookup() {
    let p = Preview::new("gestures");
    p.ok(&["install"]);
    let mapping = json!({"red":{
        "short":{"function":"screen_off"},
        "long":{"function":"show_display_info"},
        "double":{"function":"toggle_piccap","appId":"movies"}
    }});
    p.ok(&["configure", &encode(mapping)]);
    let tap = || {
        p.send("key 398 1");
        p.send("key 398 0");
    };
    let log = || p.ok(&["logs"])["log"].as_str().unwrap().to_string();
    p.send("foreground movies");
    tap();
    tap();
    p.until(|| log().contains("Preview: toggle_piccap"));
    tap();
    p.until(|| log().contains("Preview: screen_off"));
    p.send("key 398 1");
    thread::sleep(Duration::from_millis(1100));
    p.send("key 398 0");
    p.until(|| log().contains("Preview: show_display_info"));
    assert_eq!(log().matches("Preview:").count(), 3);
}

#[test]
fn launcher_reaps_daemon_after_stop() {
    let p = Preview::new("reap");
    let runtime =
        magic_mapper_runtime::Runtime::preview(p.0.clone(), env!("CARGO_BIN_EXE_mapperctl").into())
            .unwrap();
    runtime.install().unwrap();
    let pid = runtime.status().unwrap()["pid"]
        .as_u64()
        .unwrap()
        .to_string();
    runtime.stop().unwrap();
    // A zombie still has a process-table entry until the parent waits for it.
    p.until(|| {
        !Command::new("ps")
            .args(["-p", &pid])
            .output()
            .unwrap()
            .status
            .success()
    });
}

#[test]
fn embedded_rejects_input_hook_and_special_locks() {
    use std::os::unix::fs::symlink;
    let p = Preview::new("inputhook");
    let runtime = magic_mapper_runtime::Runtime::embedded_preview(
        p.0.clone(),
        env!("CARGO_BIN_EXE_mapperctl").into(),
    )
    .unwrap();
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    fs::write(hooks.join("66-luma-shortcut"), "host").unwrap();
    let marker = p.0.join("inputhook");
    let boot = hooks.join("inputhook");
    fs::write(&marker, "active").unwrap();
    assert!(runtime.start().is_err());
    fs::remove_file(&marker).unwrap();
    fs::write(&boot, "service").unwrap();
    assert!(runtime.start().is_err());
    fs::remove_file(&boot).unwrap();
    runtime.start().unwrap();
    fs::write(&marker, "active").unwrap();
    runtime.stop().unwrap();
    let lock = p.0.join("daemon.lock");
    fs::remove_file(&lock).unwrap();
    symlink(p.0.join("settings.json"), &lock).unwrap();
    assert!(runtime.status().is_err());
    fs::remove_file(&lock).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&lock)
            .status()
            .unwrap()
            .success()
    );
    assert!(runtime.status().is_err());
    assert!(runtime.stop().is_err());
    fs::remove_file(lock).unwrap();
}

#[test]
fn shared_diagnostics_preserve_hooks_and_distinguish_stale_session_markers() {
    let p = Preview::new("conflict-report");
    let runtime =
        magic_mapper_runtime::Runtime::preview(p.0.clone(), env!("CARGO_BIN_EXE_mapperctl").into())
            .unwrap();
    let hooks = p.0.join("init.d");
    fs::create_dir_all(&hooks).unwrap();
    assert!(!runtime.mapper_diagnostics().unwrap().detected());
    let current = hooks.join("z-magic-mapper");
    fs::write(
        &current,
        r#"APP_DIR=/media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper
/usr/bin/python3 "$APP_DIR/runtime/mapperctl.py" start >/dev/null 2>&1
"#,
    )
    .unwrap();
    assert!(runtime.mapper_diagnostics().unwrap().unknown_startup);
    fs::remove_file(current).unwrap();
    let marker = p.0.join("inputhook");
    fs::write(&marker, "session").unwrap();
    let report = runtime.mapper_diagnostics().unwrap();
    assert!(report.input_hook_marker && !report.input_hook_startup && !report.python_running);
    let input = hooks.join("inputhook");
    let body = r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
    fs::write(&input, body).unwrap();
    fs::write(
        hooks.join("start_magic_mapper"),
        "/usr/bin/python3 -u /home/root/magic_mapper.py",
    )
    .unwrap();
    let report = runtime.mapper_diagnostics().unwrap();
    assert!(report.input_hook_startup && report.python_startup);
    assert_eq!(
        p.ok(&["status", "diagnostics"])["mapperDiagnostics"],
        json!(report)
    );
    assert_eq!(fs::read_to_string(&input).unwrap(), body);
    fs::remove_file(&input).unwrap();
    std::os::unix::fs::symlink(&marker, &input).unwrap();
    let report = runtime.mapper_diagnostics().unwrap();
    assert!(report.unknown_startup && !report.input_hook_startup);
    assert!(input.is_symlink());
    assert_eq!(fs::read_to_string(marker).unwrap(), "session");
}

#[test]
fn boot_requires_installed_hook_and_keeps_interactive_start_separate() {
    let p = Preview::new("boot");
    assert_eq!(p.call(&["boot"])["ok"], false);
    p.ok(&["install"]);
    p.ok(&["stop"]);
    assert_eq!(p.ok(&["boot"])["status"]["active"], true);
    assert_eq!(p.ok(&["boot"])["started"], false);
    p.ok(&["remove"]);
    assert_eq!(p.call(&["boot"])["ok"], false);
    assert!(!p.0.join("init.d/z-magic-mapper").exists());
}

#[test]
fn edits_do_not_interrupt_a_pending_boot() {
    let p = Preview::new("waiting");
    let lock = fs::File::create(p.0.join("daemon.lock")).unwrap();
    lock.try_lock().unwrap();
    fs::write(
        p.0.join("status.json"),
        r#"{"waitingForRemote":true,"active":false}"#,
    )
    .unwrap();
    let result = p.call(&["configure-settings", &encode(json!({"block_mouse":true}))]);
    assert_eq!(
        result["error"],
        "Wait for the remote to connect before making changes."
    );
    assert!(!p.0.join("settings.json").exists());
    drop(lock);
}

#[test]
fn startup_changes_bind_confirmation_to_contents_and_ownership() {
    use magic_mapper_runtime::{Runtime, recovery::Change};
    use std::os::unix::fs::symlink;
    let p = Preview::new("recovery");
    let rt = Runtime::preview(p.0.clone(), env!("CARGO_BIN_EXE_mapperctl").into()).unwrap();
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let python = hooks.join("start_magic_mapper");
    let body = "/usr/bin/python3 -u /home/root/magic_mapper.py";
    fs::write(&python, body).unwrap();
    let proposed = rt.startup_actions().pop().unwrap();
    assert_eq!(proposed.change, Change::Disable);
    fs::write(&python, format!("{body}\n# changed")).unwrap();
    assert!(rt.change_startup(&proposed.digest).is_err());
    assert!(python.exists());
    fs::write(&python, body).unwrap();
    let alias = p.0.join("alias");
    fs::hard_link(&python, &alias).unwrap();
    assert!(rt.startup_actions().is_empty());
    fs::remove_file(&alias).unwrap();
    let fresh = rt.startup_actions().pop().unwrap();
    rt.change_startup(&fresh.digest).unwrap();
    assert!(!python.exists());
    assert!(rt.change_startup(&proposed.digest).is_err());
    let restore = rt.startup_actions().pop().unwrap();
    fs::write(p.0.join("daemon.lock"), "77-launcher").unwrap();
    fs::write(hooks.join("77-launcher"), "launcher").unwrap();
    assert!(rt.startup_actions().is_empty());
    assert!(rt.change_startup(&restore.digest).is_err());
    fs::remove_file(hooks.join("77-launcher")).unwrap();
    assert_eq!(restore.change, Change::Restore);
    symlink(&alias, &python).unwrap();
    assert!(rt.change_startup(&restore.digest).is_err());
    assert!(python.is_symlink());
    fs::remove_file(&python).unwrap();
    fs::write(&python, "foreign script").unwrap();
    assert!(rt.change_startup(&restore.digest).is_err());
    assert_eq!(fs::read_to_string(&python).unwrap(), "foreign script");
    fs::remove_file(&python).unwrap();
    rt.change_startup(&restore.digest).unwrap();
    assert_eq!(fs::read_to_string(&python).unwrap(), body);
    rt.change_startup(&rt.startup_actions()[0].digest).unwrap();
    let backup = fs::read_dir(p.0.join("paused-startup"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(&backup, format!("{body}\n# altered")).unwrap();
    assert!(rt.startup_actions().is_empty());
    assert!(rt.change_startup(&restore.digest).is_err());
    assert!(!python.exists());
}

#[test]
fn startup_disable_preserves_mappings_and_allows_restore_only_after_stopping() {
    let p = Preview::new("disable");
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let hook = hooks.join("inputhook");
    let script = r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
    fs::write(&hook, script).unwrap();
    let status = || p.ok(&["status", "diagnostics"]);
    assert_eq!(p.call(&["install", "diagnostics"])["ok"], false);
    assert!(hook.exists());
    let disable = status()["startupActions"][0]["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    p.ok(&["change-startup", &disable]);
    let restore = status()["startupActions"][0]["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    p.ok(&["install"]);
    let config = json!({"red":"disabled"});
    p.ok(&["configure", &encode(config.clone())]);
    assert_eq!(p.call(&["change-startup", &restore])["ok"], false);
    let actions = status()["startupActions"].clone();
    assert_eq!(actions.as_array().unwrap().len(), 1);
    let own = actions[0]["digest"].as_str().unwrap();
    let result = p.ok(&["change-startup", own]);
    assert_eq!(result["status"]["config"], config);
    assert_eq!(result["status"]["installed"], false);
    assert_eq!(result["status"]["active"], false);
    p.ok(&["change-startup", &restore]);
    assert_eq!(fs::read_to_string(hook).unwrap(), script);
    assert_eq!(p.ok(&["install"])["status"]["config"], config);
    p.ok(&["stop"]);
    p.ok(&[
        "change-startup",
        status()["startupActions"][1]["digest"].as_str().unwrap(),
    ]);
    assert_eq!(status()["status"]["installed"], false);
}

#[test]
fn startup_recovery_survives_invalid_state() {
    for file in ["config.json", "settings.json"] {
        let p = Preview::new(file);
        p.ok(&["install"]);
        fs::write(p.0.join(file), "{").unwrap();
        let error = p.call(&["status"])["error"].clone();
        assert!(error.is_string());
        let reply = p.ok(&["status", "diagnostics"]);
        assert_eq!(reply["statusError"], error);
        assert!(reply["status"].is_null());
        let result = p.ok(&[
            "change-startup",
            reply["startupActions"][0]["digest"].as_str().unwrap(),
        ]);
        assert_eq!(result["startupChanged"], "DisableMapper");
        assert_eq!(result["statusError"], error);
        assert!(!p.0.join("init.d/z-magic-mapper").exists());
        assert_eq!(fs::read_to_string(p.0.join(file)).unwrap(), "{");
    }
}

#[test]
fn startup_custom_native_hook_survives_controller_operations() {
    let p = Preview::new("custom-native");
    p.ok(&["install"]);
    p.ok(&["stop"]);
    let hook = p.0.join("init.d/z-magic-mapper");
    let script = fs::read_to_string(&hook).unwrap() + "echo custom\n";
    fs::write(&hook, &script).unwrap();
    let reply = p.ok(&["status", "diagnostics"]);
    assert_eq!(reply["status"]["installed"], false);
    assert_eq!(reply["startupActions"], json!([]));
    p.ok(&["start"]);
    assert_eq!(p.call(&["install"])["ok"], false);
    p.ok(&["uninstall"]);
    assert_eq!(fs::read_to_string(hook).unwrap(), script);
}

#[test]
fn startup_backup_inspection_holds_the_lock_through_launcher_cleanup() {
    use magic_mapper_runtime::Runtime;
    use std::os::unix::fs::symlink;
    let p = Preview::new("backup-lock");
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_mapperctl"));
    let host = Runtime::embedded_preview(p.0.clone(), exe.clone()).unwrap();
    let rt = Runtime::preview(p.0.clone(), exe).unwrap();
    let name = "start_magic_mapper";
    let inspect = || host.inspect_startup_backup(name).unwrap();
    for invalid in ["", "../inputhook", "z-magic-mapper", "/tmp/inputhook"] {
        assert!(host.inspect_startup_backup(invalid).is_err());
    }
    let hooks = p.0.join("init.d");
    fs::create_dir(&hooks).unwrap();
    let live = hooks.join(name);
    let absent = inspect();
    assert!(!absent.is_present() && !absent.hook_present());
    assert!(!p.0.join("paused-startup").exists());
    drop(absent);
    fs::write(&live, "/usr/bin/python3 -u /home/root/magic_mapper.py").unwrap();
    let disable = rt.startup_actions().pop().unwrap();
    let current = inspect();
    assert!(current.hook_present() && !current.is_present());
    assert!(rt.change_startup(&disable.digest).is_err());
    drop(current);
    rt.change_startup(&disable.digest).unwrap();
    let restore = rt.startup_actions().pop().unwrap();
    let paused = inspect();
    assert!(paused.is_present() && !paused.hook_present());
    assert!(rt.inspect_startup_backup(name).is_err());
    assert!(rt.change_startup(&restore.digest).is_err());
    drop(paused);
    assert!(
        !host
            .inspect_startup_backup("inputhook")
            .unwrap()
            .is_present()
    );
    symlink("missing", &live).unwrap();
    let occupied = inspect();
    assert!(occupied.hook_present() && occupied.is_present());
    drop(occupied);
    fs::remove_file(&live).unwrap();
    rt.change_startup(&restore.digest).unwrap();
    fs::remove_file(live).unwrap();
    let gone = inspect();
    assert!(!gone.is_present() && !gone.hook_present());
}

#[test]
fn startup_backup_inspection_fails_closed_on_unsafe_or_corrupt_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let p = Preview::new("backup-unsafe");
    let rt =
        magic_mapper_runtime::Runtime::preview(p.0.clone(), env!("CARGO_BIN_EXE_mapperctl").into())
            .unwrap();
    let inspect = || rt.inspect_startup_backup("inputhook");
    let dir = p.0.join("paused-startup");
    symlink("missing", &dir).unwrap();
    assert!(inspect().is_err());
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(inspect().is_err());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let bad = dir.join("inputhook.bad");
    symlink("missing", &bad).unwrap();
    assert!(inspect().is_err());
    fs::remove_file(&bad).unwrap();
    fs::write(&bad, "damaged").unwrap();
    assert!(inspect().is_err());
    fs::remove_file(bad).unwrap();
    assert!(!inspect().unwrap().is_present());
}

#[test]
fn debugging_is_explicit_scoped_and_temporary() {
    let p = Preview::new("debug");
    assert_eq!(p.call(&["debug", "actions"])["ok"], false);
    let summary = p.ok(&["debug", "apps"]);
    assert_eq!(summary, json!({"ok":true,"count":2,"preview":true}));
    assert_eq!(p.ok(&["apps"])["apps"].as_array().unwrap().len(), 2);
    p.ok(&["start"]);
    let debug = || p.ok(&["status"])["status"]["debugActions"] == true;
    assert!(!debug());
    for invalid in [&["debug"][..], &["debug", "forever"]] {
        assert_eq!(p.call(invalid)["ok"], false);
    }
    p.ok(&["debug", "actions"]);
    p.until(debug);
    p.ok(&["debug", "off"]);
    p.until(|| !debug());
    p.ok(&["debug", "actions"]);
    p.until(debug);
    p.ok(&["restart"]);
    assert!(!debug());
    assert!(
        !p.ok(&["status"])["status"]["settings"]
            .as_object()
            .unwrap()
            .contains_key("debugActions")
    );
}

#[test]
fn legacy_mapper_cannot_acknowledge_debug_requests() {
    let p = Preview::new("legacy-debug");
    let lock = fs::File::create(p.0.join("daemon.lock")).unwrap();
    lock.try_lock().unwrap();
    let _socket = UnixDatagram::bind(p.0.join("control.sock")).unwrap();
    fs::write(
        p.0.join("status.json"),
        br#"{"active":true,"version":"1.3.2"}"#,
    )
    .unwrap();
    for mode in ["off", "actions"] {
        let reply = p.call(&["debug", mode]);
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].as_str().unwrap().contains("Restart"));
    }
    fs::write(
        p.0.join("status.json"),
        br#"{"active":false,"waitingForRemote":true}"#,
    )
    .unwrap();
    let reply = p.call(&["debug", "actions"]);
    assert_eq!(reply["error"], "Wait for the remote to connect first.");
}
