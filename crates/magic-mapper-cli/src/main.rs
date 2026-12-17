use magic_mapper_runtime::{Result, run_controller};
use serde_json::{Value, json};
use std::{env, path::PathBuf, process::ExitCode};
fn run() -> Result<Value> {
    let mut args = env::args().skip(1).peekable();
    let preview = if args.peek().is_some_and(|s| s == "--preview") {
        args.next();
        Some(PathBuf::from(
            args.next().ok_or("Missing preview directory")?,
        ))
    } else {
        None
    };
    let cmd = args.next().ok_or("Missing command")?;
    if cmd == "--help" {
        return Ok(
            json!({"commands":"[--preview DIR] install | luma-shortcut BUTTON|status|off | status | start | stop | restart | edit-button BASE64 | test-action BASE64 | export | import [DIGEST] | configure BASE64 | configure-settings BASE64 | discover ID | discovery-result ID | apps | capabilities | diagnose | debug apps|actions|off | logs | remove | uninstall"}),
        );
    }
    let value = args.next();
    if args.next().is_some() {
        return Err("Unexpected command argument".into());
    }
    run_controller(preview, &cmd, value.as_deref())
}
fn main() -> ExitCode {
    match run() {
        Ok(mut reply) => {
            if reply.get("ok").is_none() {
                reply["ok"] = json!(true);
            }
            println!("{reply}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!(
                "{}",
                json!({"ok":false,"error":error.to_string().chars().take(240).collect::<String>()})
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(any(test, all(target_arch = "arm", target_os = "linux")))]
#[path = "../../../native/webos-compat.rs"]
mod webos_compat;
