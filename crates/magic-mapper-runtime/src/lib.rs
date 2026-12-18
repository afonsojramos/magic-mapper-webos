#![doc = include_str!("../README.md")]

mod cleanup;
mod controller;
mod daemon;
pub mod diagnostics;
pub mod editor;
mod foreground;
mod legacy;
pub mod recovery;
mod store;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::PathBuf;
use store::Store;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Shared state of one mapper installation. Mutations use the controller's directory lock.
pub struct Runtime(Store);

impl Runtime {
    /// Host the daemon in Luma's helper. The launcher owns its startup hook.
    pub fn embedded() -> Result<Self> {
        Self::embedded_with_hook(store::LUMA_HOOK)
    }

    /// Connect a launcher with its own fixed init.d filename and executable.
    /// Both the controller and daemon entry point must select the same hook.
    pub fn embedded_with_hook(hook: &str) -> Result<Self> {
        Self::host(Store::new(None, std::env::current_exe()?)?, hook)
    }

    /// Use a trusted desktop mapperctl to exercise the embedded daemon protocol.
    pub fn embedded_preview(directory: PathBuf, controller: PathBuf) -> Result<Self> {
        Self::host(
            Store::new(Some(directory), controller.canonicalize()?)?,
            store::LUMA_HOOK,
        )
    }

    fn host(mut store: Store, hook: &str) -> Result<Self> {
        store::validate_host_hook(hook)?;
        store.host_hook = Some(hook.to_owned());
        Self::connect(store)
    }

    /// Run only in the dedicated `mapper-daemon` child of an embedded launcher.
    pub fn run_daemon(&self) -> Result<Value> {
        if self.0.host_hook.is_none() {
            return Err("Expected an embedded mapper".into());
        }
        daemon::run(&self.0, false)
    }

    /// Connect to the native mapper on a rooted TV.
    pub fn installed() -> Result<Self> {
        let path = format!(
            "/media/developer/apps/usr/palm/applications/{}/runtime/mapperctl",
            store::ID
        );
        Self::connect(Store::new(None, path.into())?)
    }

    /// Build a desktop-only runtime with an explicit, trusted mapperctl executable.
    pub fn preview(directory: PathBuf, controller: PathBuf) -> Result<Self> {
        Self::connect(Store::new(Some(directory), controller.canonicalize()?)?)
    }

    fn connect(store: Store) -> Result<Self> {
        store.check_runtime()?;
        Ok(Self(store))
    }

    /// Inspect reversible startup changes. Present the filename and operation
    /// for confirmation, keeping the digest on the trusted host.
    pub fn startup_actions(&self) -> Vec<recovery::Action> {
        recovery::actions(&self.0)
    }

    /// Check the backup and live path for `start_magic_mapper` or `inputhook`.
    /// The returned guard holds the controller lock. On any error, including
    /// contention, an unsafe backup or an unknown filename, keep the pause record.
    pub fn inspect_startup_backup(&self, filename: &str) -> Result<recovery::StartupBackup> {
        recovery::inspect_backup(&self.0, filename)
    }

    /// Apply one confirmed startup change under the controller lock. Recheck
    /// after a stale confirmation. Other applications keep running until reboot.
    pub fn change_startup(&self, digest: &str) -> Result<Value> {
        controller::handle(&self.0, "change-startup", Some(digest))
    }

    /// Check known competing mappers without stopping services or modifying hooks.
    pub fn diagnostics(&self) -> Result<Value> {
        legacy::diagnostics(&self.0)
    }

    /// Inspect startup files and session evidence separately, without taking ownership.
    pub fn mapper_diagnostics(&self) -> Result<diagnostics::Report> {
        diagnostics::inspect(&self.0)
    }

    pub fn status(&self) -> Result<Value> {
        controller::status(&self.0)
    }

    /// Installed, visible apps that a mapping can open.
    pub fn apps(&self) -> Result<Value> {
        Ok(controller::handle(&self.0, "apps", None)?["apps"].take())
    }

    /// Check app enumeration once. Returns a count instead of installed names,
    /// or redacted service diagnostics if the query fails.
    pub fn debug_apps(&self) -> Result<Value> {
        controller::handle(&self.0, "debug", Some("apps"))
    }

    /// Request detailed action failures in the local log for 60 seconds, or
    /// stop early. A restart ends the session. Existing log entries remain.
    pub fn debug_actions(&self, enable: bool) -> Result<Value> {
        controller::handle(
            &self.0,
            "debug",
            Some(if enable { "actions" } else { "off" }),
        )
    }

    pub fn capabilities(&self) -> Result<Value> {
        Ok(controller::handle(&self.0, "capabilities", None)?["capabilities"].take())
    }

    /// Return the latest 8,000 bytes of the mapper log as text.
    pub fn logs(&self) -> Result<String> {
        let response = controller::handle(&self.0, "logs", None)?;
        Ok(response["log"]
            .as_str()
            .ok_or("Missing mapper log")?
            .to_owned())
    }

    /// Replace all mappings and start the mapper. Use [Self::edit] for one key.
    pub fn configure(&self, mappings: &Value) -> Result<Value> {
        self.update("configure", mappings)
    }

    /// Merge a settings patch and start the mapper.
    pub fn configure_settings(&self, patch: &Value) -> Result<Value> {
        self.update("configure-settings", patch)
    }

    fn update(&self, cmd: &str, value: &Value) -> Result<Value> {
        controller::handle(
            &self.0,
            cmd,
            Some(&STANDARD.encode(serde_json::to_vec(value)?)),
        )
    }

    /// Validate one action, executing it immediately on TV without editing any mapping.
    pub fn test_action(&self, action: &Value) -> Result<Value> {
        controller::test_action(&self.0, action)
    }

    /// Write a private mappings.json snapshot to the runtime state directory.
    pub fn export(&self) -> Result<Value> {
        controller::handle(&self.0, "export", None)
    }

    /// Replace mappings only if the active configuration still matches the supplied digest.
    pub fn import(&self, expected_digest: &str) -> Result<Value> {
        controller::handle(&self.0, "import", Some(expected_digest))
    }

    pub fn install(&self) -> Result<Value> {
        controller::handle(&self.0, "install", None)
    }

    pub fn start(&self) -> Result<Value> {
        controller::handle(&self.0, "start", None)
    }

    pub fn stop(&self) -> Result<Value> {
        controller::handle(&self.0, "stop", None)
    }

    pub fn restart(&self) -> Result<Value> {
        controller::handle(&self.0, "restart", None)
    }

    /// Use a fresh request ID for each discovery, then poll [Self::discovery_result].
    pub fn discover(&self, id: &str) -> Result<Value> {
        controller::handle(&self.0, "discover", Some(id))
    }

    pub fn discovery_result(&self, id: &str) -> Result<Value> {
        controller::handle(&self.0, "discovery-result", Some(id))
    }

    /// Only replace a binding if it still matches the editor's last snapshot.
    /// Use JSON null for an absent binding. Check the returned `stale` flag.
    pub fn edit(&self, key: &str, previous: &Value, binding: &Value) -> Result<Value> {
        let edit = json!({"key":key,"previous":previous,"binding":binding});
        self.update("edit-button", &edit)
    }

    /// Manage only Luma's tagged shortcut, preserving existing user mappings.
    pub fn luma_shortcut(&self, button: &str) -> Result<Value> {
        controller::handle(&self.0, "luma-shortcut", Some(button))
    }
}

/// Dispatch Luma's fixed `mapper-daemon` command in a dedicated child process.
pub fn run_embedded_daemon() -> Result<Value> {
    Runtime::embedded()?.run_daemon()
}

/// Entry point for the standalone mapperctl executable, including its daemon child.
pub fn run_controller(preview: Option<PathBuf>, cmd: &str, value: Option<&str>) -> Result<Value> {
    let store = Store::new(preview, std::env::current_exe()?)?;
    if store.preview && cmd == "mapper-daemon" && value.is_none() {
        return Runtime::host(store, store::LUMA_HOOK)?.run_daemon();
    }
    if matches!(cmd, "daemon" | "boot-daemon") {
        return daemon::run(&store, cmd == "boot-daemon");
    }
    let mut reply = controller::handle(&store, cmd, value)?;
    // Only the standalone editor requests a scan. Keep ordinary status polling
    // cheap, and never turn a completed operation into a failure if a scan fails.
    if cmd == "change-startup"
        || (value == Some("diagnostics") && matches!(cmd, "status" | "install" | "start" | "stop"))
    {
        reply["startupActions"] = json!(recovery::actions(&store));
        reply["mapperDiagnostics"] = json!(diagnostics::inspect(&store).ok());
    }
    Ok(reply)
}

#[cfg(all(test, not(target_arch = "arm")))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    struct Preview(PathBuf);

    impl Drop for Preview {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_controller_cannot_take_over_or_interrupt_an_existing_mapper() -> Result<()> {
        let path = PathBuf::from(format!("/tmp/mm-preflight-{}", std::process::id()));
        fs::create_dir(&path)?;
        let dir = Preview(path);
        let controller = dir.0.join("mapperctl");
        fs::write(&controller, b"#!/bin/sh\nexit 1\n")?;
        fs::set_permissions(&controller, fs::Permissions::from_mode(0o644))?;
        assert!(Runtime::preview(dir.0.clone(), controller.clone()).is_err());
        assert!(Runtime::preview(dir.0.clone(), dir.0.clone()).is_err());
        fs::set_permissions(&controller, fs::Permissions::from_mode(0o755))?;
        let runtime = Runtime::preview(dir.0.clone(), controller.clone())?;
        let store = &runtime.0;
        // Exercise the packaged wrapper check without running TV commands.
        let mut packaged = store.clone();
        packaged.preview = false;
        let wrapper = dir.0.join("mapperctl.sh");
        assert!(packaged.check_runtime().is_err());
        fs::write(&wrapper, b"#!/bin/sh\n")?;
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o644))?;
        assert!(packaged.check_runtime().is_err());
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))?;
        packaged.check_runtime()?;
        fs::create_dir(&store.hooks)?;
        let old = store.hooks.join("start_magic_mapper");
        let script = b"/usr/bin/python3 /home/root/magic_mapper.py\n";
        fs::write(&old, script)?;
        fs::write(&store.legacy, b"{}")?;
        fs::remove_file(&controller)?;

        assert!(runtime.install().is_err());
        assert!(!store.hooks.join(store::HOOK).try_exists()?);
        assert_eq!(fs::read(&old)?, script);
        assert!(!store.path(store::CONFIG).try_exists()?);
        assert!(runtime.start().is_err());
        assert!(!store.path(store::SETTINGS).try_exists()?);

        // A running mapper owns this lock. No restart or edit may signal it.
        let lock = fs::File::create(store.path("daemon.lock"))?;
        lock.try_lock()?;
        let socket = std::os::unix::net::UnixDatagram::bind(store.path(store::SOCKET))?;
        socket.set_nonblocking(true)?;
        for result in [
            runtime.restart(),
            runtime.edit("red", &Value::Null, &json!("disabled")),
        ] {
            assert!(result.unwrap_err().to_string().contains("mapperctl"));
        }
        assert_eq!(
            socket.recv(&mut [0; 16]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        Ok(())
    }
}
