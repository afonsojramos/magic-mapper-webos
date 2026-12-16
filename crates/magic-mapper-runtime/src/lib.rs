#![doc = include_str!("../README.md")]

mod controller;
mod daemon;
mod foreground;
mod legacy;
mod store;

use serde_json::{Value, json};
use std::path::PathBuf;
use store::Store;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Shared state of one mapper installation. Mutations use the controller's directory lock.
pub struct Runtime(Store);

impl Runtime {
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

    /// Check known competing mappers without stopping services or modifying hooks.
    pub fn diagnostics(&self) -> Result<Value> {
        legacy::diagnostics(&self.0)
    }

    pub fn status(&self) -> Result<Value> {
        controller::status(&self.0)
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
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let edit = json!({"key":key,"previous":previous,"binding":binding});
        controller::handle(
            &self.0,
            "edit-button",
            Some(&STANDARD.encode(serde_json::to_vec(&edit)?)),
        )
    }

    /// Manage only Luma's tagged shortcut, preserving existing user mappings.
    pub fn luma_shortcut(&self, button: &str) -> Result<Value> {
        controller::handle(&self.0, "luma-shortcut", Some(button))
    }
}

/// Entry point for the standalone mapperctl executable, including its daemon child.
pub fn run_controller(preview: Option<PathBuf>, cmd: &str, value: Option<&str>) -> Result<Value> {
    let store = Store::new(preview, std::env::current_exe()?)?;
    if cmd == "daemon" {
        return daemon::run(&store);
    }
    controller::handle(&store, cmd, value)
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
