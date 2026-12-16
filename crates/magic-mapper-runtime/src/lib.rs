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
        Ok(Self(Store::new(None, path.into())?))
    }

    /// Build a desktop-only runtime with an explicit, trusted mapperctl executable.
    pub fn preview(directory: PathBuf, controller: PathBuf) -> Result<Self> {
        Ok(Self(Store::new(
            Some(directory),
            controller.canonicalize()?,
        )?))
    }

    pub fn status(&self) -> Result<Value> {
        controller::status(&self.0)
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
