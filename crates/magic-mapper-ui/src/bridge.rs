use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use magic_mapper_runtime::editor::{Reply, Request};

#[cfg(not(all(target_os = "linux", target_arch = "arm")))]
fn send(dir: &std::path::Path, cmd: &str, arg: &str) -> Reply {
    let mut command = std::process::Command::new(
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("mapperctl"),
    );
    command.arg("--preview").arg(dir).arg(cmd);
    if !arg.is_empty() {
        command.arg(arg);
    }
    let output = command
        .output()
        .map_err(|e| format!("Build mapperctl for the desktop preview ({e})"))?;
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid preview response".into())
}

#[cfg(all(target_os = "linux", target_arch = "arm"))]
fn send(_: &std::path::Path, cmd: &str, arg: &str) -> Reply {
    // Homebrew executes this through a shell. Only internal verbs, decimal
    // request IDs and single-line base64 are permitted on this boundary.
    if !cmd.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
        || !arg
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
    {
        return Err("Invalid controller request".into());
    }
    let command = format!(
        "/media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper/runtime/mapperctl {cmd} {arg}"
    );
    let response = crate::luna::call_with_timeout(
        "luna://org.webosbrew.hbchannel.service/exec",
        &json!({"command":command}),
        Duration::from_secs(if cmd == "test-action" { 45 } else { 15 }),
    )?;
    parse_homebrew(&response)
}

#[cfg(any(test, all(target_os = "linux", target_arch = "arm")))]
fn parse_homebrew(response: &Value) -> Reply {
    for key in ["stdoutString", "stdout", "output"] {
        if let Some(text) = response[key].as_str() {
            for line in text.lines().rev() {
                if let Ok(v) = serde_json::from_str::<Value>(line)
                    && v["ok"].is_boolean()
                {
                    return Ok(v);
                }
            }
        }
    }
    for key in ["errorText", "error", "stderrString", "stderr"] {
        if let Some(message) = response[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Err(message.chars().take(240).collect());
        }
    }
    Err("Check that Homebrew Channel is installed and running as root.".into())
}

fn request(
    dir: &std::path::Path,
    r: &Request,
    startup: Option<&str>,
    done: &mpsc::Sender<Update>,
) -> Reply {
    let encoded = |v: &Value| STANDARD.encode(v.to_string());
    let call = |cmd, arg: &str| -> Reply {
        let response = send(dir, cmd, arg)?;
        if response["ok"] == true {
            Ok(response)
        } else {
            Err(response["error"]
                .as_str()
                .unwrap_or("The mapper did not answer")
                .chars()
                .take(240)
                .collect())
        }
    };
    match r {
        Request::Status => {
            if let Some(digest) = startup {
                return call("change-startup", digest);
            }
            let mut state = call("status", "diagnostics")?;
            state["piccap"] =
                json!(call("capabilities", "").is_ok_and(|v| v["capabilities"]["piccap"] == true));
            Ok(state)
        }
        Request::Install => call("install", "diagnostics"),
        Request::Start => call("start", "diagnostics"),
        Request::Stop => call("stop", "diagnostics"),
        Request::Test(v) => call("test-action", &encoded(v)),
        Request::Export => call("export", ""),
        Request::Import(digest) => call("import", digest),
        Request::Configure(v) => call("edit-button", &encoded(v)),
        Request::Settings(v) => call("configure-settings", &encoded(v)),
        Request::Apps => call("apps", ""),
        Request::Logs => call("logs", ""),
        Request::Uninstall => call("uninstall", ""),
        Request::Discover { target } => {
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros()
                .to_string();
            call("discover", &id)?;
            let mut shown = false;
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                thread::sleep(Duration::from_millis(140));
                let reply = call("discovery-result", &id)?;
                if reply["pending"] != true {
                    return Ok(reply);
                }
                if shown && reply["current"] == false {
                    return Err("cancelled".into());
                }
                if !shown && reply["armed"] == true {
                    done.send(Update::Armed(*target))
                        .map_err(|_| "Editor closed")?;
                    shown = true;
                }
            }
            Err("timeout".into())
        }
    }
}

pub enum Update {
    Armed(bool),
    Finished(Request, Reply),
}

pub struct Bridge {
    tx: mpsc::Sender<(Request, Option<String>)>,
    pub rx: mpsc::Receiver<Update>,
}
impl Bridge {
    pub fn new(dir: PathBuf) -> Self {
        let (tx, jobs) = mpsc::channel::<(Request, Option<String>)>();
        let (done, rx) = mpsc::channel();
        thread::spawn(move || {
            for (job, startup) in jobs {
                let reply = request(&dir, &job, startup.as_deref(), &done);
                if done.send(Update::Finished(job, reply)).is_err() {
                    break;
                }
            }
        });
        Self { tx, rx }
    }
    pub fn submit(&self, job: Request, startup: Option<&str>) -> bool {
        self.tx.send((job, startup.map(str::to_owned))).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homebrew_failure_preserves_service_detail() {
        let response = json!({"returnValue":false,"error":"Homebrew service denied root exec","stdoutString":"0"});
        assert_eq!(
            parse_homebrew(&response).unwrap_err(),
            "Homebrew service denied root exec"
        );
        assert_eq!(
            parse_homebrew(&json!({"errorText":"é".repeat(300)})).unwrap_err(),
            "é".repeat(240)
        );
        let reply = json!({"ok":false,"error":"bad config"});
        assert_eq!(
            parse_homebrew(&json!({"error":"Command failed","stdoutString":reply.to_string()}))
                .unwrap(),
            reply
        );
    }
}
