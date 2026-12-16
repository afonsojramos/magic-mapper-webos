use crate::{Error, Result, Services, process};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Tv {
    major: u32,
    stop: Arc<AtomicBool>,
    resolving: Arc<AtomicBool>,
}

const TIMEOUT: Duration = Duration::from_secs(5);

// Timing mode is required for delivery on recent firmware. It writes the
// service response to stderr after a timingServiceResponse prefix.
pub fn luna_args(major: u32, endpoint: &str, payload: &Value) -> [String; 4] {
    [
        if major >= 10 { "-t" } else { "-n" }.into(),
        "1".into(),
        format!("luna://{endpoint}"),
        payload.to_string(),
    ]
}

pub fn luna_reply(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<Value> {
    for stream in [stderr, stdout] {
        for line in stream.rsplit(|b| *b == b'\n') {
            if let Some(start) = line.iter().position(|b| *b == b'{')
                && let Ok(v) = serde_json::from_slice::<Value>(&line[start..])
            {
                if v["returnValue"] == false {
                    return Err(Error::Rejected);
                }
                return Ok(v);
            }
        }
    }
    Err(if success {
        Error::InvalidResponse
    } else {
        Error::Rejected
    })
}

impl Tv {
    pub fn new(major: u32, stop: Arc<AtomicBool>) -> Self {
        Self {
            major,
            stop,
            resolving: Default::default(),
        }
    }
    pub fn detect(stop: Arc<AtomicBool>) -> Result<Self> {
        let release = fs::read_to_string("/etc/starfish-release")?;
        let major = release
            .split_once("release")
            .and_then(|(_, v)| v.trim_start().split('.').next()?.parse().ok())
            .ok_or(Error::InvalidResponse)?;
        Ok(Self::new(major, stop))
    }
    fn query(&self, endpoint: &str, payload: &Value, budget: Duration) -> Result<Value> {
        let mut cmd = Command::new("/usr/bin/luna-send");
        cmd.args(luna_args(self.major, endpoint, payload));
        let out = process::run(&mut cmd, &[], budget, &self.stop)?;
        luna_reply(out.success, &out.stdout, &out.stderr)
    }

    pub fn foreground(&self) -> Result<String> {
        self.query(
            "com.webos.applicationManager/getForegroundAppInfo",
            &serde_json::json!({}),
            Duration::from_millis(150),
        )?["appId"]
            .as_str()
            .map(str::to_owned)
            .ok_or(Error::InvalidResponse)
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    // DNS and connect can outlive cancellation. Only the calling worker
    // receives the socket and can write the command. Limit pending work to one.
    fn connect(&self, host: &str, port: u16, deadline: Instant) -> Result<TcpStream> {
        if self.resolving.swap(true, Ordering::Relaxed) {
            return Err(Error::Deadline);
        }
        let resolving = self.resolving.clone();
        let host = host.to_owned();
        let (tx, rx) = mpsc::channel();
        let stop = self.stop.clone();
        if let Err(e) = std::thread::Builder::new().spawn(move || {
            let socket = (|| -> Result<TcpStream> {
                let mut last = Error::Missing;
                for addr in (host.as_str(), port).to_socket_addrs()? {
                    match TcpStream::connect_timeout(&addr, process::check(&stop, deadline)?) {
                        Ok(stream) => return Ok(stream),
                        Err(error) => last = error.into(),
                    }
                }
                Err(last)
            })();
            resolving.store(false, Ordering::Relaxed);
            let _ = tx.send(socket);
        }) {
            self.resolving.store(false, Ordering::Relaxed);
            return Err(e.into());
        }
        loop {
            let wait = process::check(&self.stop, deadline)?.min(Duration::from_millis(50));
            match rx.recv_timeout(wait) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Missing),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

fn curl_option(config: &mut String, key: &str, value: &str) {
    config.push_str(key);
    config.push_str(" = \"");
    for ch in value.chars() {
        match ch {
            '\n' => config.push_str("\\n"),
            '\r' => config.push_str("\\r"),
            '\t' => config.push_str("\\t"),
            '\\' | '"' => {
                config.push('\\');
                config.push(ch);
            }
            _ => config.push(ch),
        }
    }
    config.push_str("\"\n");
}

impl Services for Tv {
    fn major(&self) -> u32 {
        self.major
    }
    fn luna(&self, endpoint: &'static str, payload: Value) -> Result<Value> {
        if self.major == 10
            && endpoint == "com.webos.service.applicationmanager/launch"
            && payload["id"] == "com.ecklf.luma"
            && payload.get("params").is_none()
            && !crate::prepare_luma_launch(Path::new("/"), &self.stop, |method| {
                self.query(method, &serde_json::json!({}), Duration::from_millis(250))
                    .ok()
            })?
        {
            return Ok(serde_json::json!({"returnValue":true}));
        }
        self.query(endpoint, &payload, TIMEOUT)
    }
    fn press(&self, key: u16) -> Result<()> {
        crate::input::press(self.major, key)
    }
    fn webhook(&self, url: &str, method: &str, headers: &[&str], data: Option<&str>) -> Result<()> {
        // Keep headers and payloads out of argv. Disable curlrc, globbing,
        // protocol changes and @file expansion for user-supplied values.
        if !matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE")
            || !(url.starts_with("https://") || url.starts_with("http://"))
            || url.contains(['\n', '\r', '\0'])
        {
            return Err(Error::Rejected);
        }
        let mut config = String::new();
        curl_option(&mut config, "url", url);
        curl_option(&mut config, "request", method);
        for h in headers {
            if h.trim_start().starts_with('@') || h.contains(['\n', '\r', '\0']) {
                return Err(Error::Rejected);
            }
            curl_option(&mut config, "header", h);
        }
        if let Some(body) = data {
            curl_option(&mut config, "data-raw", body);
        }
        let mut cmd = Command::new("/usr/bin/curl");
        cmd.args([
            "-q",
            "--globoff",
            "--proto",
            "=https,http",
            "--silent",
            "--fail",
            "--output",
            "/dev/null",
            "--config",
            "-",
        ]);
        if process::run(&mut cmd, config.as_bytes(), TIMEOUT, &self.stop)?.success {
            Ok(())
        } else {
            Err(Error::Rejected)
        }
    }

    fn tcp(&self, host: &str, port: u16, command: &str, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        process::check(&self.stop, deadline)?;
        let mut socket = self.connect(host, port, deadline)?;
        let mut bytes = command.as_bytes().to_vec();
        if !bytes.ends_with(b"\r\n") {
            bytes.extend_from_slice(b"\r\n");
        }
        let mut left = &bytes[..];
        while !left.is_empty() {
            let wait = process::check(&self.stop, deadline)?.min(Duration::from_millis(50));
            socket.set_write_timeout(Some(wait))?;
            match socket.write(left) {
                Ok(0) => return Err(Error::Io(std::io::ErrorKind::WriteZero)),
                Ok(n) => left = &left[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn toggle_bluetooth(&self) -> Result<bool> {
        let systemd =
            fs::canonicalize("/sbin/init").is_ok_and(|p| p.to_string_lossy().contains("systemd"));
        if !systemd && !Path::new("/sbin/initctl").exists() {
            return Err(Error::Missing);
        }
        let service = |action: &str| {
            let mut cmd = if systemd {
                Command::new("/bin/systemctl")
            } else {
                Command::new("/sbin/initctl")
            };
            cmd.args([
                action,
                if systemd {
                    "webos-bluetooth-service.service"
                } else {
                    "webos-bluetooth-service"
                },
            ]);
            process::run(&mut cmd, &[], TIMEOUT, &self.stop)
        };
        let status = service(if systemd { "is-active" } else { "status" })?;
        let state = String::from_utf8_lossy(&status.stdout);
        let active = if systemd {
            match state.trim() {
                "active" => true,
                "inactive" | "failed" => false,
                _ => return Err(Error::InvalidResponse),
            }
        } else if state.contains("start/running") {
            true
        } else if state.contains("stop/waiting") {
            false
        } else {
            return Err(Error::InvalidResponse);
        };
        if !service(if active { "stop" } else { "start" })?.success {
            return Err(Error::Rejected);
        }
        Ok(!active)
    }
}

#[test]
fn reads_timing_replies_and_regular_luna_responses() {
    for (stdout, stderr) in [
        ("{\"appId\":\"sample\"}", ""),
        (
            "",
            "timingServiceResponse {\"appId\":\"sample\"}\nTiming: 5",
        ),
    ] {
        assert_eq!(
            luna_reply(true, stdout.as_bytes(), stderr.as_bytes()).unwrap()["appId"],
            "sample"
        );
    }
    assert_eq!(
        luna_reply(true, br#"{"returnValue":false}"#, &[]),
        Err(Error::Rejected)
    );
    assert_eq!(luna_args(10, "x", &Value::Null)[0], "-t");
    assert_eq!(luna_args(9, "x", &Value::Null)[0], "-n");
}
