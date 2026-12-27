use magic_mapper_webos::{
    Error, Result, Services, Tv,
    core::{Action, catalog},
    execute,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

struct Mock {
    major: u32,
    reply: Value,
    bluetooth_active: bool,
    /// Endpoints, or setSystemSettings payloads, that the fake TV refuses. Some models refuse
    /// an energy mode, and webOS 4 has no audio/setSoundOutput.
    refused: Vec<Value>,
    /// The error a refused payload returns.
    refusal: Error,
    calls: RefCell<Vec<Value>>,
}
impl Mock {
    fn record(&self, v: Value) {
        self.calls.borrow_mut().push(v)
    }
    fn run(&self, id: &str, inputs: Value) -> Vec<Value> {
        let action = Action::parse(&json!({"function":id,"inputs":inputs})).unwrap();
        execute(self, &action).unwrap();
        self.calls.take()
    }
}
impl Services for Mock {
    fn major(&self) -> u32 {
        self.major
    }
    fn luna(&self, endpoint: &'static str, payload: Value) -> Result<Value> {
        self.record(json!([endpoint, payload.clone()]));
        if self.refused.contains(&json!(endpoint))
            || endpoint.ends_with("setSystemSettings")
                && self.refused.contains(&payload["settings"])
        {
            return Err(self.refusal);
        }
        Ok(self.reply.clone())
    }
    fn press(&self, key: u16) -> Result<()> {
        self.record(json!(key));
        Ok(())
    }
    fn tcp(&self, host: &str, port: u16, command: &str, timeout: Duration) -> Result<()> {
        self.record(json!([host, port, command, timeout.as_secs_f64()]));
        Ok(())
    }
    fn webhook(&self, url: &str, method: &str, headers: &[&str], data: Option<&str>) -> Result<()> {
        self.record(json!([url, method, headers, data]));
        Ok(())
    }
    fn toggle_bluetooth(&self) -> Result<bool> {
        self.record(json!("bluetooth"));
        Ok(!self.bluetooth_active)
    }
}

#[test]
fn service_calls_match_recorded_python_actions() {
    let catalog_ids: BTreeSet<_> = catalog()["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| action["id"].as_str().unwrap())
        .filter(|id| {
            !matches!(
                *id,
                "luna_call" | "set_sound_output" | "toggle_bluetooth_audio"
            )
        })
        .collect();
    let mut versions = Vec::new();
    for fixture in [
        include_str!("python-webos4.json"),
        include_str!("python-webos10.json"),
    ] {
        let scenario: Value = serde_json::from_str(fixture).unwrap();
        let tv = Mock {
            major: serde_json::from_value(scenario["major"].clone()).unwrap(),
            reply: scenario["reply"].clone(),
            bluetooth_active: scenario["bluetooth_active"].as_bool().unwrap(),
            refused: Vec::new(),
            refusal: Error::Rejected,
            calls: Default::default(),
        };
        versions.push(tv.major);
        let mut exercised = BTreeSet::new();
        for trace in scenario["traces"].as_array().unwrap() {
            let action = &trace["action"];
            let id = action["function"].as_str().unwrap();
            exercised.insert(id);
            assert_eq!(
                json!(tv.run(id, action["inputs"].clone())),
                trace["calls"],
                "webOS {} {action}",
                tv.major
            );
        }
        assert_eq!(exercised, catalog_ids);
    }
    assert_eq!(versions, [4, 10]);
}

#[test]
fn every_catalog_action_uses_its_tv_contract() {
    let mut tv = Mock {
        major: 10,
        reply: json!({"settings":{"eyeComfortMode":"off","backlight":"99","energySaving":"max"},"isRunning":true,"connected":false}),
        bluetooth_active: false,
        refused: Vec::new(),
        refusal: Error::Rejected,
        calls: Default::default(),
    };
    let cases = [
        ("disabled", json!({}), json!([])),
        (
            "play_media",
            json!({"url":"https://example.test/image.jpg","media_type":"image"}),
            json!([["com.webos.applicationManager/launch", {"id":"com.webos.app.mediadiscovery","params":{"payload":[{"fullPath":"https://example.test/image.jpg","mediaType":"IMAGE","deviceType":"DMR"}]}}]]),
        ),
        (
            "show_display_info",
            json!({}),
            json!([
                ["com.webos.service.applicationmanager/getForegroundAppInfo",{}],
                ["com.webos.service.applicationmanager/getAppInfo",{"id":""}],
                ["com.webos.service.videooutput/getStatus",{}],
                ["com.webos.notification/createToast",{"message":"No video info"}]
            ]),
        ),
        (
            "luna_call",
            json!({"endpoint":"luna://com.webos.notification/createToast","payload":{"message":"Hello"}}),
            json!([["com.webos.notification/createToast",{"message":"Hello"}]]),
        ),
        (
            "launch_app",
            json!({"app_id":"a","params":{"target":"abc"}}),
            json!([["com.webos.service.applicationmanager/launch",{"id":"a","params":{"target":"abc"}}]]),
        ),
        ("press_button", json!({"button":"back"}), json!([412])),
        (
            "screen_off",
            json!({}),
            json!([["com.webos.service.tvpower/power/turnOffScreen", {}]]),
        ),
        (
            "send_ir_command",
            json!({"tv_input":"OPTICAL","device_type":"audio","keycode":"IR_KEY_POWER"}),
            json!([["com.webos.service.irdbmanager/sendIrCommand",{"connectedInput":"OPTICAL","deviceType":"audio","keyCode":"IR_KEY_POWER","buttonState":"single"}]]),
        ),
        (
            "toggle_piccap",
            json!({}),
            json!([
                ["org.webosbrew.piccap.service/status", {}],
                ["org.webosbrew.piccap.service/stop", {}]
            ]),
        ),
        (
            "curl",
            json!({"url":"https://example.test","headers":"X-Test: yes"}),
            json!([["https://example.test", "GET", ["X-Test: yes"], null]]),
        ),
        (
            "send_tcp_command",
            json!({"ip":"localhost","port":2222,"command":""}),
            json!([["localhost", 2222, "", 5.0]]),
        ),
        (
            "toggle_bluetooth",
            json!({"notifications":true}),
            json!(["bluetooth",["com.webos.notification/createToast",{"message":"Bluetooth: on"}]]),
        ),
        (
            "toggle_bluetooth_audio",
            json!({"address":"AA:BB:CC:DD:EE:FF","notifications":true}),
            json!([
                ["com.webos.service.bluetooth2/a2dp/getStatus",{"address":"aa:bb:cc:dd:ee:ff"}],
                ["com.webos.service.btaudiosrc/connect",{"address":"aa:bb:cc:dd:ee:ff"}],
                ["com.webos.notification/createToast",{"message":"Bluetooth audio: connecting"}]
            ]),
        ),
        (
            "set_sound_output",
            json!({"output":"external_arc","notifications":true}),
            json!([
                ["com.webos.service.audio/setSoundOutput",{"soundOutput":"external_arc"}],
                ["com.webos.notification/createToast",{"message":"Sound output: HDMI ARC"}]
            ]),
        ),
    ];
    let picture = [
        ("increase_oled_light", json!({}), json!({"backlight":100})),
        (
            "reduce_oled_light",
            json!({"increment":100}),
            json!({"backlight":0}),
        ),
        (
            "set_oled_backlight",
            json!({"backlight":42}),
            json!({"backlight":42}),
        ),
        (
            "cycle_energy_mode",
            json!({"reverse_order":true}),
            json!({"energySaving":"off"}),
        ),
        (
            "set_energy_mode",
            json!({"mode":"min"}),
            json!({"energySaving":"min"}),
        ),
        (
            "toggle_eye_comfort",
            json!({}),
            json!({"eyeComfortMode":"on"}),
        ),
        (
            "set_dynamic_tone_mapping",
            json!({"value":"HGIG"}),
            json!({"hdrDynamicToneMapping":"HGIG"}),
        ),
    ];
    assert_eq!(
        cases.len() + picture.len() + 1,
        catalog()["actions"].as_array().unwrap().len()
    );
    for (id, args, expected) in cases {
        assert_eq!(json!(tv.run(id, args)), expected, "{id}");
    }
    for (id, args, expected) in picture {
        let calls = tv.run(id, args);
        assert_eq!(
            calls.last().unwrap(),
            &json!(["com.webos.settingsservice/setSystemSettings",{"category":"picture","settings":expected}])
        );
        if id.ends_with("_oled_light") {
            assert_eq!(calls[1][1]["settings"], json!({"energySaving":"off"}));
        }
    }
    for (major, endpoint, key) in [
        (4, "com.webos.service.tv.keymanager/createKeyEvent", "code"),
        (10, "com.webos.service.eim/cec/sendKeyEvent", "key"),
    ] {
        tv.major = major;
        let calls = tv.run("send_cec_button", json!({"code":18882561}));
        assert_eq!(calls.len(), 2);
        for (call, state) in calls.iter().zip(["keyDown", "keyUp"]) {
            assert_eq!(
                call,
                &json!([endpoint,{(key):18882561,"device":"remoteControl","id":"magic_mapper","type":state}])
            );
        }
    }
    let connected_tv = Mock {
        major: 10,
        reply: json!({"connected":true}),
        bluetooth_active: true,
        refused: Vec::new(),
        refusal: Error::Rejected,
        calls: Default::default(),
    };
    assert_eq!(
        json!(connected_tv.run(
            "toggle_bluetooth_audio",
            json!({"address":"F8:4E:17:E6:22:D2","disconnect_output":"tv_speaker","notifications":true})
        )),
        json!([
            ["com.webos.service.bluetooth2/a2dp/getStatus",{"address":"f8:4e:17:e6:22:d2"}],
            119,
            ["com.webos.service.bluetooth2/a2dp/disconnect",{"address":"f8:4e:17:e6:22:d2"}],
            ["com.webos.service.audio/setSoundOutput",{"soundOutput":"tv_speaker"}],
            ["com.webos.notification/createToast",{"message":"Bluetooth audio: disconnected"}]
        ]),
    );
    for endpoint in [
        "com.webos.notification/disable",
        "com.webos.notification/enable",
    ] {
        assert_eq!(
            json!(tv.run(
                "luna_call",
                json!({"endpoint": format!("luna://{endpoint}"), "payload": {}})
            )),
            json!([[endpoint, {}]]),
            "{endpoint}"
        );
    }
}

fn energy_tv(current: &str, refused: &[&str], refusal: Error) -> Mock {
    Mock {
        major: 4,
        reply: json!({"settings":{"energySaving":current}}),
        bluetooth_active: false,
        refused: refused.iter().map(|m| json!({"energySaving":m})).collect(),
        refusal,
        calls: Default::default(),
    }
}

fn energy_attempts(tv: &Mock, inputs: Value) -> (Result<()>, Vec<Value>) {
    let action = Action::parse(&json!({"function":"cycle_energy_mode","inputs":inputs})).unwrap();
    let result = execute(tv, &action);
    let attempts = tv
        .calls
        .take()
        .into_iter()
        .filter(|call| call[0] == "com.webos.settingsservice/setSystemSettings")
        .map(|call| call[1]["settings"]["energySaving"].clone())
        .collect();
    (result, attempts)
}

#[test]
fn energy_cycle_skips_modes_the_tv_refuses() {
    // The LG HU70 projector (webOS 4) refuses "off", which used to pin the cycle at "min".
    let tv = energy_tv("min", &["off"], Error::Rejected);
    let (result, attempts) = energy_attempts(&tv, json!({"notifications":true}));
    assert_eq!(result, Ok(()));
    assert_eq!(attempts, [json!("off"), json!("max")]);

    let tv = energy_tv("med", &["min", "off"], Error::Rejected);
    let (result, attempts) = energy_attempts(&tv, json!({"reverse_order":true}));
    assert_eq!(result, Ok(()));
    assert_eq!(attempts, [json!("max")]);
}

#[test]
fn energy_cycle_reports_refusal_when_every_other_mode_is_refused() {
    let tv = energy_tv("max", &["med", "min", "off"], Error::Rejected);
    let (result, attempts) = energy_attempts(&tv, json!({}));
    assert_eq!(result, Err(Error::Rejected));
    // The current mode is never re-sent, so a refusal of every other mode stays visible.
    assert_eq!(attempts, [json!("med"), json!("min"), json!("off")]);
}

#[test]
fn energy_cycle_stops_on_failures_other_than_refusal() {
    for error in [Error::Deadline, Error::Missing, Error::InvalidResponse] {
        let tv = energy_tv("min", &["off"], error);
        let (result, attempts) = energy_attempts(&tv, json!({}));
        assert_eq!(result, Err(error));
        assert_eq!(attempts, [json!("off")], "{error:?}");
    }
}

#[test]
fn bluetooth_audio_only_retries_a_missing_sound_out_method() {
    let address = "aa:bb:cc:dd:ee:ff";
    let action = Action::parse(&json!({
        "function":"toggle_bluetooth_audio",
        "inputs":{"address":address,"notifications":true}
    }))
    .unwrap();
    for error in [
        Error::Missing,
        Error::Rejected,
        Error::Deadline,
        Error::InvalidResponse,
        Error::Cancelled,
    ] {
        let tv = Mock {
            major: 4,
            reply: json!({"connected":false,"returnValue":true}),
            bluetooth_active: false,
            refused: vec![json!("com.webos.service.btaudiosrc/connect")],
            refusal: error,
            calls: Default::default(),
        };
        let result = execute(&tv, &action);
        let mut expected = vec![
            json!(["com.webos.service.bluetooth2/a2dp/getStatus",{"address":address}]),
            json!(["com.webos.service.btaudiosrc/connect",{"address":address}]),
        ];
        if error == Error::Missing {
            assert_eq!(result, Ok(()));
            expected.push(json!(["com.webos.service.bluetooth2/a2dp/connect",{"address":address}]));
            expected.push(json!(["com.webos.notification/createToast",{"message":"Bluetooth audio: connecting"}]));
        } else {
            assert_eq!(result, Err(error));
        }
        assert_eq!(tv.calls.take(), expected, "{error:?}");
    }
}

#[test]
fn set_sound_output_falls_back_to_webos4_api_only_on_refusal() {
    let action = Action::parse(&json!({
        "function":"set_sound_output",
        "inputs":{"output":"external_optical","notifications":true}
    }))
    .unwrap();
    for error in [
        Error::Rejected,
        Error::Deadline,
        Error::Missing,
        Error::InvalidResponse,
        Error::Cancelled,
    ] {
        let tv = Mock {
            major: 4,
            reply: json!({"returnValue":true}),
            bluetooth_active: false,
            refused: vec![json!("com.webos.service.audio/setSoundOutput")],
            refusal: error,
            calls: Default::default(),
        };
        let result = execute(&tv, &action);
        let mut expected = vec![json!([
            "com.webos.service.audio/setSoundOutput",
            {"soundOutput":"external_optical"}
        ])];
        if error == Error::Rejected {
            assert_eq!(result, Ok(()));
            expected.push(json!([
                "com.webos.service.apiadapter/audio/changeSoundOutput",
                {"output":"external_optical"}
            ]));
            expected.push(json!([
                "com.webos.notification/createToast",
                {"message":"Sound output: Optical"}
            ]));
        } else {
            assert_eq!(result, Err(error));
        }
        assert_eq!(tv.calls.take(), expected, "{error:?}");
    }
}

#[test]
fn bluetooth_audio_disconnect_falls_back_to_the_webos4_sound_output_api() {
    let tv = Mock {
        major: 4,
        reply: json!({"connected":true}),
        bluetooth_active: true,
        refused: vec![json!("com.webos.service.audio/setSoundOutput")],
        refusal: Error::Rejected,
        calls: Default::default(),
    };
    assert_eq!(
        json!(tv.run(
            "toggle_bluetooth_audio",
            json!({"address":"08:EF:3B:0D:AD:11","disconnect_output":"external_optical"})
        )),
        json!([
            ["com.webos.service.bluetooth2/a2dp/getStatus",{"address":"08:ef:3b:0d:ad:11"}],
            119,
            ["com.webos.service.bluetooth2/a2dp/disconnect",{"address":"08:ef:3b:0d:ad:11"}],
            ["com.webos.service.audio/setSoundOutput",{"soundOutput":"external_optical"}],
            ["com.webos.service.apiadapter/audio/changeSoundOutput",{"output":"external_optical"}]
        ]),
    );
}

#[test]
fn tcp_sends_one_crlf_and_honors_cancel_and_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let tv = Tv::new(10, Default::default());
    let send = |data: &str, budget: Duration| tv.tcp("127.0.0.1", port, data, budget);
    for cmd in ["", "on", "on\r\n"] {
        send(cmd, Duration::from_secs(2)).unwrap();
        let mut text = String::new();
        listener
            .accept()
            .unwrap()
            .0
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, format!("{}\r\n", cmd.trim_end()));
    }
    // Keep a client socket bound throughout the refusal check. A dropped
    // listener's port can be immediately allocated by another parallel test.
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let _peer = listener.accept().unwrap();
    let result = tv.tcp(
        "127.0.0.1",
        client.local_addr().unwrap().port(),
        "",
        Duration::from_secs(1),
    );
    assert!(
        matches!(
            result,
            Err(Error::Io(std::io::ErrorKind::ConnectionRefused))
        ),
        "{result:?}"
    );
    assert_eq!(send("", Duration::ZERO), Err(Error::Deadline));
    tv.stop();
    assert_eq!(send("", Duration::from_secs(1)), Err(Error::Cancelled));
}

#[test]
fn webhook_delivers_literal_payload_and_headers_to_loopback() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/test", listener.local_addr().unwrap());
    let tv = Tv::new(10, Default::default());
    assert_eq!(
        tv.webhook(&url, "GET", &["@file"], None),
        Err(Error::Rejected)
    );
    assert_eq!(
        tv.webhook(&url, "POST", &["test\nother"], None),
        Err(Error::Rejected)
    );
    let payload = "@literal\nquote\" and \\";
    let handle = std::thread::spawn(move || {
        let mut socket = listener.accept().unwrap().0;
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut buf = vec![];
        while !buf.ends_with(payload.as_bytes()) {
            let mut chunk = [0; 512];
            let n = socket.read(&mut chunk).unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&chunk[..n]);
        }
        let request = String::from_utf8(buf).unwrap();
        assert!(request.starts_with("POST /test "));
        assert!(request.contains("X-Test: yes\r\n"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    tv.webhook(&url, "POST", &["X-Test: yes"], Some(payload))
        .unwrap();
    handle.join().unwrap();
}
