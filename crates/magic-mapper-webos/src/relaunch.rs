//! On webOS 10.3.1, SAM can leave a launch unanswered for the first
//! three seconds of a Luma process, even after its window is visible.
//! Wait only for that process's startup window, never retry a launch.
use crate::{Error, Result};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const STARTUP: Duration = Duration::from_millis(3200);
const RUNNING: &str = "com.webos.applicationManager/running";
const FOREGROUND: &str = "com.webos.applicationManager/getForegroundAppInfo";

fn age(root: &Path, pid: u32) -> Option<Duration> {
    let stat = fs::read_to_string(root.join(format!("proc/{pid}/stat"))).ok()?;
    // Field 22 is the start time in clock ticks. The process name in
    // parentheses can itself include spaces and closing parentheses.
    let ticks: u64 = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()?;
    let uptime = fs::read_to_string(root.join("proc/uptime")).ok()?;
    let seconds: f64 = uptime.split_whitespace().next()?.parse().ok()?;
    // SAFETY: sysconf reads a process-independent system constant.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return None;
    }
    Duration::try_from_secs_f64(seconds - ticks as f64 / hz as f64).ok()
}

// Crossing the threshold during the probes still needs a final focus check.
fn remaining(age: Duration, probes: Duration) -> Option<Duration> {
    (age.saturating_sub(probes) < STARTUP).then(|| STARTUP.saturating_sub(age))
}

#[test]
fn startup_ending_during_the_probe_still_checks_focus() {
    let ms = Duration::from_millis;
    assert_eq!(remaining(ms(3250), ms(150)), Some(Duration::ZERO));
    assert_eq!(remaining(ms(3000), ms(150)), Some(ms(200)));
    assert_eq!(remaining(ms(5000), ms(150)), None);
}

/// Call from a worker before a plain Luma launch on webOS 10. The probe
/// must be bounded. False means the request is already satisfied or stale.
pub fn prepare_luma_launch(
    root: &Path,
    stop: &AtomicBool,
    mut query: impl FnMut(&'static str) -> Option<Value>,
) -> Result<bool> {
    let check = || {
        if stop.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    };
    check()?;
    // A Home press while running() is outstanding must invalidate the wait.
    let started = Instant::now();
    let initial = query(FOREGROUND);
    check()?;
    let pid = query(RUNNING).and_then(|v| {
        let p = &v["running"]
            .as_array()?
            .iter()
            .find(|app| app["id"] == "com.ecklf.luma")?["processid"];
        p.as_str()?.parse::<u32>().ok()
    });
    check()?;
    // A missing process or unavailable metadata should not block cold starts.
    let Some(pid) = pid else { return Ok(true) };
    let Some(elapsed) = age(root, pid) else {
        return Ok(true);
    };
    let Some(wait) = remaining(elapsed, started.elapsed()) else {
        return Ok(true);
    };
    let ready = Instant::now() + wait;
    let origin = initial
        .as_ref()
        .and_then(|v| v["appId"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or(Error::InvalidResponse)?;
    loop {
        check()?;
        let reply = query(FOREGROUND);
        check()?;
        let reply = reply.ok_or(Error::InvalidResponse)?;
        let app = reply["appId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidResponse)?;
        if app == "com.ecklf.luma" || origin != app {
            return Ok(false);
        }
        let Some(left) = ready.checked_duration_since(Instant::now()) else {
            return Ok(age(root, pid).is_some_and(|now| now >= elapsed));
        };
        thread::sleep(left.min(Duration::from_millis(100)));
    }
}

#[test]
fn unavailable_metadata_allows_a_cold_start_but_shutdown_cancels() {
    let stop = AtomicBool::new(false);
    let root = Path::new("/");
    assert_eq!(prepare_luma_launch(root, &stop, |_| None), Ok(true));
    assert_eq!(
        prepare_luma_launch(root, &stop, |_| {
            stop.store(true, Ordering::Relaxed);
            None
        }),
        Err(Error::Cancelled)
    );
    assert_eq!(
        prepare_luma_launch(root, &stop, |_| panic!("unexpected probe")),
        Err(Error::Cancelled)
    );
}
