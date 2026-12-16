use crate::{Error, Result};
use std::{
    io::{self, Read, Write},
    os::fd::AsRawFd,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn nonblocking(pipe: &impl AsRawFd) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    // SAFETY: fd is borrowed from a live pipe; only its status flags change.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub fn check(stop: &AtomicBool, deadline: Instant) -> Result<Duration> {
    if stop.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or(Error::Deadline)
}

// Read one chunk per pipe per iteration. A busy stderr must never starve
// stdout, stdin, cancellation or the deadline.
fn drain(pipe: &mut impl Read, buf: &mut Vec<u8>) -> Result<bool> {
    let mut bytes = [0; 8192];
    match pipe.read(&mut bytes) {
        Ok(0) => Ok(false),
        Ok(n) => {
            if buf.len() + n > 2 * 1024 * 1024 {
                return Err(Error::TooLarge);
            }
            buf.extend_from_slice(&bytes[..n]);
            Ok(true)
        }
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

pub fn run(
    command: &mut Command,
    mut data: &[u8],
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<Output> {
    let deadline = Instant::now() + timeout;
    check(stop, deadline)?;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let result = (|| {
        let mut input = child.stdin.take();
        let mut out = child.stdout.take().unwrap();
        let mut err = child.stderr.take().unwrap();
        nonblocking(input.as_ref().unwrap())?;
        nonblocking(&out)?;
        nonblocking(&err)?;
        let mut stdout = vec![];
        let mut stderr = vec![];
        loop {
            let remaining = check(stop, deadline)?;
            if data.is_empty() {
                input.take();
            }
            if let Some(pipe) = input.as_mut() {
                match pipe.write(data) {
                    Ok(n) => data = &data[n..],
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(e) => return Err(e.into()),
                }
            }
            let status = child.try_wait()?;
            if drain(&mut out, &mut stdout)? | drain(&mut err, &mut stderr)? {
                continue;
            }
            if let Some(status) = status {
                return Ok(Output {
                    success: status.success() && data.is_empty(),
                    stdout,
                    stderr,
                });
            }
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[test]
fn drains_both_pipes_and_bounds_hung_or_cancelled_children() {
    let stop = AtomicBool::new(false);
    let result = run(
        Command::new("/bin/sh").args(["-c", "printf ok; printf test >&2; exit 1"]),
        &[],
        Duration::from_secs(3),
        &stop,
    )
    .unwrap();
    assert!(!result.success);
    assert_eq!(result.stdout, b"ok");
    assert_eq!(result.stderr, b"test");
    let sleep = |timeout| run(Command::new("/bin/sleep").arg("3"), &[], timeout, &stop).err();
    assert_eq!(sleep(Duration::from_millis(50)), Some(Error::Deadline));
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(sleep(Duration::from_secs(2)), Some(Error::Cancelled));
    });
}
