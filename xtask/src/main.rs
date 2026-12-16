mod ipk;
mod package;
mod preview;
mod sdk;

use std::{
    env,
    io::{Read, Seek},
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// A preview starts its own controller. Files avoid waiting on a pipe held by
// that process and avoid deadlocking on a full pipe before the deadline.
fn command(cmd: &mut Command, seconds: u64) -> Result<Output> {
    let mut out = tempfile::tempfile()?;
    let mut err = tempfile::tempfile()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()
        .map_err(|e| format!("Cannot run {:?}: {e}", cmd.get_program()))?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait()?;
            return Err(format!("{:?} timed out after {seconds}s", cmd.get_program()).into());
        }
        thread::sleep(Duration::from_millis(10));
    };
    let mut result = Output {
        status,
        stdout: vec![],
        stderr: vec![],
    };
    out.rewind()?;
    err.rewind()?;
    out.read_to_end(&mut result.stdout)?;
    err.read_to_end(&mut result.stderr)?;
    if !status.success() {
        return Err(format!(
            "{:?} failed ({status})\n{}{}",
            cmd.get_program(),
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(result)
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .map_err(|e| format!("Cannot run {:?}: {e}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!("{:?} failed ({status})", cmd.get_program()).into());
    }
    Ok(())
}

fn mbx(args: &[&str]) -> Result<()> {
    run(Command::new("mbx").args(args))
}

fn main() -> Result<()> {
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())?;
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [task] if task == "sdk" => sdk::setup(),
        [task] if task == "build-tv" => sdk::build(),
        [task] if task == "check" => {
            mbx(&["fmt", "--all", "--", "--check"])?;
            mbx(&[
                "clippy",
                "--locked",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])?;
            mbx(&["test", "--locked", "--workspace"])
        }
        [task] if task == "test-native" => {
            mbx(&[
                "build",
                "--locked",
                "--target-dir",
                "target",
                "-p",
                "magic-mapper-ui",
                "-p",
                "magic-mapper-cli",
            ])?;
            preview::run()
        }
        [task] if task == "package" => {
            sdk::build()?;
            package::package().map(|_| ())
        }
        [task, device] if task == "deploy" && !device.is_empty() && !device.starts_with('-') => {
            sdk::build()?;
            let path = package::package()?;
            run(Command::new("ares-install")
                .arg("--device")
                .arg(device)
                .arg(path))
        }
        _ => Err(
            "Usage: mbx xtask check | test-native | sdk | build-tv | package | deploy DEVICE"
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_status_output_and_timeout() {
        assert_eq!(
            command(Command::new("printf").arg("ok"), 2).unwrap().stdout,
            b"ok"
        );
        assert!(
            command(&mut Command::new("false"), 2)
                .unwrap_err()
                .to_string()
                .contains("failed")
        );
        assert!(
            command(Command::new("sleep").arg("10"), 0)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
    }
}
