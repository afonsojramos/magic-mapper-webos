//! Upgrade a running Python installation without leaving two owners of the remote.
use crate::{
    Result,
    store::{ID, Store, remove},
};
use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

fn matches(cmd: &[u8], upstream: bool) -> bool {
    let mut args = cmd.split(|&b| b == 0);
    let Some(python) = args.next().and_then(|a| std::str::from_utf8(a).ok()) else {
        return false;
    };
    if !python.rsplit('/').next().is_some_and(|p| {
        p.strip_prefix("python")
            .is_some_and(|s| s.bytes().all(|c| c.is_ascii_digit() || c == b'.'))
    }) {
        return false;
    }
    let Some(script) = args
        .find(|s| *s != b"-u")
        .and_then(|s| std::str::from_utf8(s).ok())
    else {
        return false;
    };
    if upstream {
        script == "/home/root/magic_mapper.py"
    } else {
        script.ends_with(&format!("/{ID}/runtime/managed_mapper.py"))
    }
}

pub(crate) fn supervisor(cmd: &[u8], hook: &std::path::Path) -> bool {
    let mut args = cmd.strip_suffix(&[0]).unwrap_or(cmd).split(|&b| b == 0);
    matches!(
        args.next(),
        Some(b"/bin/bash" | b"bash" | b"/bin/sh" | b"sh")
    ) && args.next() == Some(hook.as_os_str().as_encoded_bytes())
        && args.next() == Some(b"run")
        && args.next().is_none()
}

fn terminate(pid: i32, matches: impl Fn(&[u8]) -> bool) -> Result<bool> {
    let running =
        || pid > 1 && fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|cmd| matches(&cmd));
    if !running() {
        return Ok(false);
    }
    // SAFETY: the PID is positive and the interpreter and script matched above.
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ESRCH) {
            return Err(err.into());
        }
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while running() {
        if Instant::now() >= deadline {
            return Err("Previous mapper did not stop".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Ok(true)
}

pub fn stop(store: &Store, upstream: bool) -> Result<bool> {
    if store.preview {
        return Ok(false);
    }
    let mut stopped = false;
    let path = store.path("magic-mapper.pid");
    if let Ok(text) = fs::read_to_string(&path)
        && let Ok(pid) = text.trim().parse()
    {
        stopped = terminate(pid, |cmd| matches(cmd, false))?;
        remove(&path)?;
    }
    if upstream {
        let supervised = store.owns_legacy_hook()?;
        let hook = store.hooks.join("start_magic_mapper");
        // An older uninstall may already have removed the script while its
        // supervisor was still running. Require the exact command in either case.
        if supervised || (store.legacy.is_file() && !hook.try_exists()? && !hook.is_symlink()) {
            stopped |= stop_matching(|cmd| supervisor(cmd, &hook))?;
        }
        if supervised || store.legacy.is_file() {
            stopped |= stop_matching(|cmd| matches(cmd, true))?;
        }
    }
    Ok(stopped)
}

fn stop_matching(matches: impl Fn(&[u8]) -> bool) -> Result<bool> {
    let mut stopped = false;
    for entry in fs::read_dir("/proc")?.flatten() {
        if let Ok(pid) = entry.file_name().to_string_lossy().parse() {
            stopped |= terminate(pid, &matches)?;
        }
    }
    Ok(stopped)
}

#[test]
fn pid_alone_does_not_identify_a_mapper() {
    let cmd = format!("/opt/bin/python3\0-u\0/apps/{ID}/runtime/managed_mapper.py\0--config\0x");
    assert!(matches(cmd.as_bytes(), false));
    assert!(!matches(cmd.as_bytes(), true));
    assert!(matches(
        b"/usr/bin/python3.7\0/home/root/magic_mapper.py\0",
        true
    ));
    assert!(!matches(b"python3\0/other/magic_mapper.py\0", true));
    assert!(!matches(b"/bin/sh\0/home/root/magic_mapper.py\0", true));
    assert!(!matches(b"python3\0-c\0/home/root/magic_mapper.py\0", true));
}

#[test]
fn only_the_upstream_restart_loop_matches() {
    let hook = std::path::Path::new("/var/lib/webosbrew/init.d/start_magic_mapper");
    for (shell, path, arg, matched) in [
        ("/bin/bash", hook.to_str().unwrap(), "run", true),
        ("sh", hook.to_str().unwrap(), "stop", false),
        ("/bin/sh", "/tmp/start_magic_mapper", "run", false),
        ("python3", hook.to_str().unwrap(), "run", false),
        ("bash", hook.to_str().unwrap(), "run\0extra", false),
    ] {
        let cmd = format!("{shell}\0{path}\0{arg}\0");
        assert_eq!(supervisor(cmd.as_bytes(), hook), matched);
    }
}

/// Report process matches separately from startup files and session markers.
/// A leftover hook or marker alone does not establish ownership of a device.
pub fn diagnostics(store: &Store) -> Result<serde_json::Value> {
    let mut python = false;
    let mut managed = false;
    let mut supervising = false;
    let hook = store.hooks.join("start_magic_mapper");
    let marker = if store.preview {
        store.path("inputhook")
    } else {
        for entry in fs::read_dir("/proc")?.flatten() {
            if entry.file_name().to_string_lossy().parse::<u32>().is_ok()
                && let Ok(cmd) = fs::read(entry.path().join("cmdline"))
            {
                python |= matches(&cmd, true);
                managed |= matches(&cmd, false);
                supervising |= supervisor(&cmd, &hook);
            }
        }
        "/tmp/inputhook".into()
    };
    Ok(serde_json::json!({
        "pythonRunning":python,
        "managedPythonRunning":managed,
        "supervisorRunning":supervising,
        "pythonHook":store.owns_legacy_hook()?,
        "inputHookMarker":marker.try_exists()?,
        "inputHookStartup":store.hooks.join("inputhook").try_exists()?,
        "lumaShortcutHook":store.hooks.join("66-luma-shortcut").try_exists()?
    }))
}
