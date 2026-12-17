use crate::{Error, Result, Services, process};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Tv {
    major: u32,
    trace: Option<Arc<Mutex<Trace>>>,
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

// A formatted reply can contain standalone JSON objects on inner lines.
// Parse from the outer brace so a nested success cannot mask a rejection.
fn response(mut stream: &[u8]) -> Option<Value> {
    let mut last = None;
    while let Some(start) = stream.iter().position(|b| *b == b'{') {
        stream = &stream[start..];
        let mut replies = serde_json::Deserializer::from_slice(stream).into_iter::<Value>();
        let value = match replies.next()? {
            Ok(value) => {
                stream = &stream[replies.byte_offset()..];
                Some(value)
            }
            Err(error) if error.is_eof() => return last,
            Err(_) => None,
        };
        let end = stream
            .iter()
            .position(|b| *b == b'\n')
            .unwrap_or(stream.len());
        if stream[..end].iter().all(u8::is_ascii_whitespace) && value.is_some() {
            last = value;
        }
        stream = &stream[end..];
    }
    last
}

fn parse_reply(success: bool, stdout: &[u8], stderr: &[u8]) -> (Result<Value>, Option<i64>) {
    if let Some(v) = response(stderr).or_else(|| response(stdout)) {
        if v["returnValue"] == false {
            return (
                Err(Error::Rejected),
                v["errorCode"]
                    .as_i64()
                    .or_else(|| v["errorCode"].as_str()?.parse().ok()),
            );
        }
        return (Ok(v), None);
    }
    (
        Err(if success {
            Error::InvalidResponse
        } else {
            Error::Rejected
        }),
        None,
    )
}

pub fn luna_reply(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<Value> {
    parse_reply(success, stdout, stderr).0
}

#[derive(Default)]
struct Trace {
    call: Option<LunaCall>,
    bluetooth_failed: bool,
}

struct LunaCall {
    failure: Option<Error>,
    endpoint: &'static str,
    sizes: Option<(bool, usize, usize)>,
    code: Option<i64>,
}

impl LunaCall {
    fn describe(&self, major: u32, error: Error) -> String {
        use std::fmt::Write;
        let mode = if major >= 10 { "-t" } else { "-n" };
        let method = self.endpoint;
        let method = if method.len() <= 80
            && method
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"./_-".contains(&b))
        {
            method
        } else {
            "unknown method"
        };
        let mut text = format!("{error} (webOS {major}, {mode} 1, {method}");
        if let Some(code) = self.code {
            let _ = write!(text, ", errorCode={code}");
        }
        if let Some((ok, out, err)) = self.sizes {
            let _ = write!(text, ", exit_ok={ok}, stdout={out}B, stderr={err}B");
        }
        text.push(')');
        text
    }
}

impl Tv {
    pub fn new(major: u32, stop: Arc<AtomicBool>) -> Self {
        Self {
            major,
            trace: None,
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
    /// Run one operation with isolated diagnostics. Use fixed service methods.
    /// On failure, include the relevant Luna call without payloads or service text.
    pub fn diagnose<T>(
        &self,
        operation: impl FnOnce(&Self) -> Result<T>,
    ) -> std::result::Result<T, String> {
        let trace = Arc::new(Mutex::new(Trace::default()));
        let tv = Self {
            trace: Some(trace.clone()),
            ..self.clone()
        };
        operation(&tv).map_err(|error| {
            let trace = trace.lock().unwrap();
            if !trace.bluetooth_failed
                && error != Error::Cancelled
                && let Some(call) = &trace.call
                && call.failure.unwrap_or(Error::InvalidResponse) == error
            {
                return call.describe(self.major, error);
            }
            error.to_string()
        })
    }

    fn query(&self, endpoint: &'static str, payload: &Value, budget: Duration) -> Result<Value> {
        let mut cmd = Command::new("/usr/bin/luna-send");
        cmd.args(luna_args(self.major, endpoint, payload));
        self.finish_query(endpoint, process::run(&mut cmd, &[], budget, &self.stop))
    }

    fn finish_query(
        &self,
        endpoint: &'static str,
        output: Result<process::Output>,
    ) -> Result<Value> {
        let sizes = output
            .as_ref()
            .ok()
            .map(|o| (o.success, o.stdout.len(), o.stderr.len()));
        let (result, code) = match output {
            Ok(out) => parse_reply(out.success, &out.stdout, &out.stderr),
            Err(error) => (Err(error), None),
        };
        if let Some(trace) = &self.trace {
            let mut trace = trace.lock().unwrap();
            // The CEC action always releases the key, even after a failed press.
            // Its first error takes precedence over the release result.
            if !trace
                .call
                .as_ref()
                .is_some_and(|call| call.endpoint == endpoint && call.failure.is_some())
            {
                trace.call = Some(LunaCall {
                    failure: result.as_ref().err().copied(),
                    endpoint,
                    sizes,
                    code,
                });
            }
        }
        result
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
        self.switch_bluetooth().inspect_err(|_| {
            // The optional error toast cannot explain a local service failure.
            if let Some(trace) = &self.trace {
                trace.lock().unwrap().bluetooth_failed = true;
            }
        })
    }
}

impl Tv {
    fn switch_bluetooth(&self) -> Result<bool> {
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

#[test]
fn multiline_reply_uses_the_outer_result() {
    assert_eq!(
        luna_reply(
            true,
            b"",
            b"log {}\ntimingServiceResponse {\"returnValue\":false}\nTiming: 5"
        ),
        Err(Error::Rejected)
    );
    let reply = br#"{
        "returnValue": false,
        "details": {"returnValue":true}
    }"#;
    assert_eq!(luna_reply(true, reply, b""), Err(Error::Rejected));
    let apps = b"{\n  \"apps\": [\n    {\"title\":\"sample\"}\n  ]\n}\n";
    assert_eq!(
        luna_reply(true, apps, b"").unwrap()["apps"][0]["title"],
        "sample"
    );
}

#[test]
fn diagnostics_are_scoped_and_exclude_service_text() {
    let tv = Tv::new(4, Default::default());
    let run = |stdout: &[u8]| {
        tv.diagnose(|t| {
            t.finish_query(
                "service/method",
                Ok(process::Output {
                    stdout: stdout.to_vec(),
                    stderr: b"private stderr".to_vec(),
                    success: true,
                }),
            )
        })
    };
    let reason = run(br#"{"returnValue":false,"errorText":"private payload","errorCode":"-3"}"#)
        .unwrap_err();
    assert!(reason.contains("webOS 4, -n 1, service/method, errorCode=-3"));
    assert!(!reason.contains("private"));
    assert!(run(br#"{"returnValue":true}"#).is_ok());
    let malformed = run(b"private").unwrap_err();
    assert!(malformed.contains("stdout=7B, stderr=14B"));
    assert!(!malformed.contains("errorCode"));
    for error in [
        Error::Cancelled,
        Error::Deadline,
        Error::Io(std::io::ErrorKind::ConnectionRefused),
    ] {
        let reason = tv
            .diagnose(|t| t.finish_query("service/method", Err(error)))
            .unwrap_err();
        assert_eq!(reason.contains("service/method"), error != Error::Cancelled);
        assert!(reason.starts_with(&error.to_string()));
    }
    assert_eq!(
        tv.diagnose::<()>(|_| Err(Error::Missing)),
        Err(Error::Missing.to_string())
    );
}

#[test]
fn keep_the_original_failure_across_cleanup() {
    let tv = Tv::new(4, Default::default());
    let reply = |body: &[u8]| {
        Ok(process::Output {
            success: true,
            stdout: body.to_vec(),
            stderr: vec![],
        })
    };
    let reason = tv
        .diagnose(|t| {
            let down = t.finish_query(
                "sendKeyEvent",
                reply(br#"{"returnValue":false,"errorCode":-42}"#),
            );
            let up = t.finish_query("sendKeyEvent", reply(br#"{"returnValue":true}"#));
            down.and(up)
        })
        .unwrap_err();
    assert!(reason.contains("errorCode=-42"));
    let reason = tv
        .diagnose::<()>(|t| {
            t.trace.as_ref().unwrap().lock().unwrap().bluetooth_failed = true;
            let _ = t.finish_query("createToast", Err(Error::Rejected));
            Err(Error::Rejected)
        })
        .unwrap_err();
    assert_eq!(reason, Error::Rejected.to_string());
    assert_eq!(
        luna_reply(true, b"{\"returnValue\":false}\nlog {", b""),
        Err(Error::Rejected)
    );
}
