use magic_mapper_webos::{Error, Result, Services, core::Action, execute, luna_reply};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, time::Duration};

const FOREGROUND: &str = "com.webos.service.applicationmanager/getForegroundAppInfo";
const INFO: &str = "com.webos.service.applicationmanager/getAppInfo";
const DISPLAY: &str = "com.webos.service.tv.display/getDisplayInfo";
const VIDEO: &str = "com.webos.service.videooutput/getStatus";
const PICTURE: &str = "com.webos.settingsservice/getSystemSettings";
const TOAST: &str = "com.webos.notification/createToast";

struct Tv {
    major: u32,
    replies: RefCell<VecDeque<Result<Value>>>,
    calls: RefCell<Vec<(&'static str, Value)>>,
}

impl Tv {
    fn new(major: u32, replies: impl IntoIterator<Item = Result<Value>>) -> Self {
        Self {
            major,
            replies: RefCell::new(replies.into_iter().collect()),
            calls: Default::default(),
        }
    }
    fn run(&self, id: &str, inputs: Value) -> Result<()> {
        let action = Action::parse(&json!({"function":id,"inputs":inputs})).unwrap();
        let result = execute(self, &action);
        assert!(self.replies.borrow().is_empty(), "missing calls for {id}");
        result
    }
    fn display(&self) -> String {
        self.run("show_display_info", json!({})).unwrap();
        let calls = self.calls.borrow();
        let (endpoint, payload) = calls.last().unwrap();
        assert_eq!(*endpoint, TOAST);
        payload["message"].as_str().unwrap().into()
    }
}

impl Services for Tv {
    fn major(&self) -> u32 {
        self.major
    }
    fn luna(&self, endpoint: &'static str, payload: Value) -> Result<Value> {
        self.calls.borrow_mut().push((endpoint, payload));
        self.replies
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| panic!("unexpected call to {endpoint}"))
    }
    fn press(&self, _: u16) -> Result<()> {
        unreachable!()
    }
    fn webhook(&self, _: &str, _: &str, _: &[&str], _: Option<&str>) -> Result<()> {
        unreachable!()
    }
    fn tcp(&self, _: &str, _: u16, _: &str, _: Duration) -> Result<()> {
        unreachable!()
    }
    fn toggle_bluetooth(&self) -> Result<bool> {
        unreachable!()
    }
}

#[test]
fn media_launches_one_dmr_item_and_propagates_refusal() {
    let url = "https://example.test/stream?index=2&cue=4";
    for (major, player, kind) in [
        (5, "com.webos.app.photovideo", None),
        (6, "com.webos.app.mediadiscovery", Some("IMAGE")),
        (10, "com.webos.app.mediadiscovery", Some("AUDIO")),
    ] {
        let mut inputs = json!({"url":url});
        if let Some(kind) = kind {
            inputs["media_type"] = json!(kind.to_ascii_lowercase());
        }
        let tv = Tv::new(major, [Ok(json!({}))]);
        tv.run("play_media", inputs).unwrap();
        assert_eq!(
            *tv.calls.borrow(),
            [(
                "com.webos.applicationManager/launch",
                json!({"id":player,"params":{"payload":[{"deviceType":"DMR","mediaType":kind.unwrap_or("VIDEO"),"fullPath":url}]}})
            )]
        );
    }
    for error in [Error::Cancelled, Error::Rejected, Error::Deadline] {
        let tv = Tv::new(6, [Err(error)]);
        assert_eq!(tv.run("play_media", json!({"url":url})), Err(error));
    }
}

#[test]
fn older_display_is_preferred_and_uses_tenths() {
    let tv = Tv::new(
        6,
        [
            Ok(json!({"appId":"hdmi.1"})),
            Ok(json!({"appInfo":{"title":"Console"}})),
            Ok(json!({"width":3840,"height":"2160","frameRate":"239"})),
            Ok(json!({"dimension":{"dynamicRange":"dolbyHdr"}})),
            Ok(json!({})),
        ],
    );
    let message = tv.display();
    assert_eq!(message, "Console: 3840x2160 @ 23.9 Hz, HDR (Dolby Vision)");
    assert_eq!(
        *tv.calls.borrow(),
        [
            (FOREGROUND, json!({})),
            (INFO, json!({"id":"hdmi.1"})),
            (DISPLAY, json!({"sinkType":"MAIN"})),
            (PICTURE, json!({"category":"picture"})),
            (TOAST, json!({"message":message}))
        ]
    );
}

#[test]
fn missing_legacy_display_falls_back_to_first_usable_main_sink() {
    for (major, range, label) in [
        (4, "hdr10", "HDR"),
        (6, "sdrALLM", "SDR"),
        (7, "custom", "custom"),
        (10, "Dolby", "HDR (Dolby Vision)"),
    ] {
        let mut replies = vec![Ok(json!({"appId":"player"})), Err(Error::Missing)];
        if major < 7 {
            replies.push(if major == 4 {
                Err(Error::Rejected)
            } else {
                Ok(json!({"width":0,"height":10}))
            })
        }
        let reply = json!({"video":[
            {"sink":"PIP","width":1,"height":2},
            null,
            {"sink":"MAIN","width":"bad","height":3},
            {"sink":"MAIN","width":1920,"height":1080,"frameRate":59.94005994}
        ]});
        let timing = format!("timingServiceResponse {reply}\nTiming: 3");
        replies.push(luna_reply(true, b"", timing.as_bytes()));
        replies.push(Ok(json!({"dimension":{"dynamicRange":range}})));
        replies.push(Ok(json!({})));
        let tv = Tv::new(major, replies);
        assert_eq!(
            tv.display(),
            format!("player: 1920x1080 @ 59.9401 Hz, {label}")
        );
        let calls = tv.calls.borrow();
        assert_eq!(calls[2].0, if major < 7 { DISPLAY } else { VIDEO });
        assert_eq!(calls[calls.len() - 3], (VIDEO, json!({})));
    }
}

#[test]
fn partial_or_malformed_replies_still_show_available_info() {
    let tv = Tv::new(
        7,
        [
            Err(Error::Deadline),
            Err(Error::InvalidResponse),
            Ok(json!({"video":false})),
            Ok(json!({})),
        ],
    );
    assert_eq!(tv.display(), "No video info");
    assert_eq!(tv.calls.borrow()[1], (INFO, json!({"id":""})));
    for rate in [json!("NaN"), json!("-4"), json!(0), json!({}), Value::Null] {
        let tv = Tv::new(
            5,
            [
                Ok(json!({})),
                Ok(json!({"appInfo":{"title":"🎬".repeat(300)}})),
                Ok(json!({"width":1280,"height":720,"frameRate":rate})),
                Err(Error::Missing),
                Ok(json!({})),
            ],
        );
        assert_eq!(tv.display(), format!("{}: 1280x720", "🎬".repeat(100)));
    }
}

#[test]
fn cancellation_stops_even_optional_calls_and_toast_failures_propagate() {
    let replies = [
        Ok(json!({})),
        Ok(json!({})),
        Err(Error::Missing),
        Ok(json!({"video":[{"sink":"MAIN","width":720,"height":576}]})),
        Ok(json!({})),
    ];
    for index in 0..=replies.len() {
        let tv = Tv::new(
            6,
            replies[..index]
                .iter()
                .cloned()
                .chain([Err(Error::Cancelled)]),
        );
        assert_eq!(
            tv.run("show_display_info", json!({})),
            Err(Error::Cancelled)
        );
    }
    let tv = Tv::new(6, replies.into_iter().chain([Err(Error::Rejected)]));
    assert_eq!(tv.run("show_display_info", json!({})), Err(Error::Rejected));
}

#[test]
fn refresh_rate_cutoff_and_ranges_have_bounded_output() {
    for (rate, expected) in [
        (199.0, "199"),
        (200.0, "20"),
        (600.0, "60"),
        (1e-5, "1e-05"),
        (1e20, "1e+19"),
    ] {
        let tv = Tv::new(
            4,
            [
                Ok(json!({"appId":"x".repeat(300)})),
                Ok(json!({"appInfo":{"title":"\r\n"}})),
                Ok(json!({"width":1080,"height":720,"frameRate":rate})),
                Ok(json!({"dimension":{"dynamicRange":"x".repeat(300)}})),
                Ok(json!({})),
            ],
        );
        assert_eq!(
            tv.display(),
            format!("1080x720 @ {expected} Hz, {}", "x".repeat(40))
        );
        assert_eq!(tv.calls.borrow()[1], (INFO, json!({"id":""})));
    }
}
