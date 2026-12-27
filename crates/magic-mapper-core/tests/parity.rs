use magic_mapper_core::{
    Action, BUTTONS, Config, Discovery, Effect, Engine, Key, Phase, Settings, Source::*, catalog,
    code, name,
};
use serde_json::json;

#[test]
fn every_button_can_be_a_source_and_target() {
    assert_eq!(BUTTONS.len(), 54);
    for &(key, label) in BUTTONS {
        assert_eq!(name(key), Some(label));
        assert_eq!(code(label), Some(key));
        let config =
            Config::parse(&json!({label:{"function":"press_button","inputs":{"button":label}}}))
                .unwrap();
        assert_eq!(config.actions(key, None)[0].inputs()["button"], label);
    }
}

#[test]
fn schemas_cover_catalog_and_reject_invalid_values() {
    let actions = catalog()["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 22);
    for action in actions {
        let mut inputs = json!({});
        for field in action["inputs"].as_array().unwrap() {
            let key = field["name"].as_str().unwrap();
            inputs[key] = match (field.get("default"), key) {
                (_, "address") => json!("F8:4E:17:E6:22:D2"),
                (Some(v), _) => v.clone(),
                (_, "url") => json!("https://example.test"),
                (_, "ip") => json!("127.0.0.1"),
                (_, "port") => json!(1),
                (_, "params") => json!({}),
                (_, "button") => json!("ok"),
                (_, "headers") => json!(["X-Test: true"]),
                _ => json!("text"),
            };
        }
        let mut binding = json!({"function":action["id"],"inputs":inputs});
        Action::parse(&binding).unwrap();
        for field in action["inputs"].as_array().unwrap() {
            let key = field["name"].as_str().unwrap();
            let mut bad = binding.clone();
            bad["inputs"][key] = json!(null);
            assert!(Action::parse(&bad).is_err());
            if field["required"] == true {
                bad["inputs"].as_object_mut().unwrap().remove(key);
                assert!(Action::parse(&bad).is_err());
            }
        }
        binding["inputs"]["extra"] = json!(true);
        assert!(Action::parse(&binding).is_err());
    }
    for bad in [
        json!({"red":[]}),
        json!({"red":null}),
        json!({"red":{"function":"unknown"}}),
        json!({"unknown":"disabled"}),
        json!({"ok":{"function":"set_oled_backlight","inputs":{"backlight":101}}}),
        json!({"red":{"function":"launch_app","appId":null,"inputs":{"app_id":"a"}}}),
        json!({"red":{"function":"toggle_bluetooth_audio","inputs":{"address":"not-a-mac"}}}),
        json!({"red":{"function":"toggle_bluetooth_audio","inputs":{"address":"f8:4e:17:e6:22"}}}),
        json!({"red":{"function":"set_sound_output","inputs":{"output":"unknown"}}}),
    ] {
        assert!(Config::parse(&bad).is_err());
    }
    assert!(serde_json::from_value::<Settings>(json!({"ir_input_enabled":1})).is_err());
    assert!(serde_json::from_value::<Settings>(json!({"unknown":true})).is_err());
    assert_eq!(
        serde_json::from_value::<Settings>(json!({})).unwrap(),
        Settings::default()
    );
}

#[test]
fn routes_are_per_source_and_fixed_until_release() {
    let config=Config::parse(&json!({"red":[{"function":"screen_off"},{"function":"toggle_piccap","appId":"app"},{"function":"toggle_eye_comfort","appId":"!"}],"green":"disabled"})).unwrap();
    let app = config.actions(398, Some("app"));
    assert_eq!(app.len(), 2);
    assert_eq!(app[1].function(), "toggle_piccap");
    assert_eq!(
        config.actions(398, Some("other"))[1].function(),
        "toggle_eye_comfort"
    );
    assert_eq!(config.actions(398, None).len(), 1);
    let mut e = Engine::new(
        config,
        Settings {
            block_mouse: true,
            ..Settings::default()
        },
    );
    let bt = Key(Bluetooth, 398);
    let ir = Key(Infrared, 398);
    assert_eq!(e.key(bt, 1, 1, Some("app")), Effect::Suppress);
    assert_eq!(e.key(ir, 1, 2, None), Effect::Suppress);
    assert_eq!(e.key(bt, 2, 900, None), Effect::Suppress);
    assert_eq!(e.key(bt, 0, 1001, None), Effect::Launch(app));
    assert_eq!(e.key(ir, 0, 1003, None), Effect::LongPress(398));
    for v in [1, 2, 0] {
        assert_eq!(e.key(Key(Bluetooth, 399), v, 1100, None), Effect::Suppress);
        assert_eq!(e.key(Key(Bluetooth, 1198), v, 1100, None), Effect::Suppress);
        assert_eq!(e.key(Key(Bluetooth, 412), v, 1100, None), Effect::Pass);
    }
}

#[test]
fn discovery_settles_and_consumes_only_its_source() {
    let mut e = Engine::new(Config::default(), Settings::default());
    let ok = Key(Bluetooth, 28);
    let key = Key(Infrared, 1037);
    e.key(ok, 1, 0, None);
    e.discover(1, 12000);
    assert_eq!(e.phase(), Phase::WaitingForRelease);
    assert_eq!(e.key(ok, 0, 10, None), Effect::Pass);
    e.tick(259);
    assert_eq!(e.phase(), Phase::Settling);
    assert_eq!(e.key(key, 1, 260, None), Effect::Suppress);
    assert_eq!(e.key(Key(Bluetooth, 1037), 1, 261, None), Effect::Pass);
    assert_eq!(e.key(Key(Bluetooth, 1037), 0, 262, None), Effect::Pass);
    assert!(e.take_result().is_none());
    assert_eq!(e.key(key, 0, 263, None), Effect::Suppress);
    assert_eq!(e.take_result(), Some(Discovery::Found(key)));
    e.discover(300, 3000);
    assert_eq!(e.key(Key(Bluetooth, 412), 1, 550, None), Effect::Suppress);
    assert_eq!(e.take_result(), Some(Discovery::Cancelled));
    assert_eq!(e.key(Key(Bluetooth, 412), 0, 600, None), Effect::Suppress);
    e.discover(700, 3000);
    e.key(key, 1, 1000, None);
    e.tick(3700);
    assert_eq!(e.take_result(), Some(Discovery::Timeout));
    assert_eq!(e.key(key, 0, 3800, None), Effect::Suppress);
}

#[test]
fn matches_recorded_python_rules() {
    let reference: serde_json::Value =
        serde_json::from_str(include_str!("python-rules.json")).unwrap();
    assert_eq!(json!(BUTTONS), reference["buttons"]);
    for row in reference["config"].as_array().unwrap() {
        assert_eq!(Config::parse(&row[0]).is_ok(), row[1], "{row}");
    }
    for row in reference["routes"].as_array().unwrap() {
        let config = Config::parse(&json!({"red":row[0]})).unwrap();
        let actions = config.actions(398, row[1].as_str());
        assert_eq!(
            json!(actions.iter().map(Action::function).collect::<Vec<_>>()),
            row[2],
            "{row}"
        );
    }
    for row in reference["discovery"].as_array().unwrap() {
        let key = Key(Bluetooth, row[0].as_u64().unwrap() as u16);
        let mut engine = Engine::new(Config::default(), Settings::default());
        engine.discover(0, 12000);
        let mut phases = vec![];
        for ms in [0, 249, 250] {
            engine.tick(ms);
            phases.push(engine.phase());
        }
        for value in [1, 2, 0] {
            assert_eq!(engine.key(key, value, 300, None), Effect::Suppress);
            phases.push(engine.phase());
        }
        assert_eq!(json!(phases), row[1], "{row}");
        let expected = if row[2] == true {
            Discovery::Found(key)
        } else {
            Discovery::Cancelled
        };
        assert_eq!(engine.take_result(), Some(expected));
    }
    for row in reference["settings"].as_array().unwrap() {
        let parsed = serde_json::from_value::<Settings>(row[0].clone()).ok();
        assert_eq!(json!(parsed), row[1], "{row}");
    }
}

#[test]
fn media_urls_and_types_are_validated() {
    let parse = |url: &str, kind: &str| {
        Action::parse(&json!({"function":"play_media","inputs":{"url":url,"media_type":kind}}))
    };
    for url in [
        "file:///tmp/test",
        "https://",
        "http:///path",
        "https://?q",
        "https://bad host",
        "https://example.org../video.mp4",
        "http://:9000",
        "http://host:65536",
        "http://[::1",
        "http://host/\n",
    ] {
        assert!(parse(url, "VIDEO").is_err(), "{url}");
    }
    assert!(parse("https://example.test", "text").is_err());
    assert!(parse("http://[::1]:8090/a.mp4", "VIDEO").is_ok());
    assert!(parse("https://example.org./video.mp4", "VIDEO").is_ok());
    assert_eq!(
        parse("http://localhost:9000/test", "Audio")
            .unwrap()
            .inputs()["media_type"],
        "AUDIO"
    );
}

#[test]
fn luna_requires_exact_methods_and_payload_shapes() {
    let parse = |endpoint: &str, payload| {
        Action::parse(
            &json!({"function":"luna_call","inputs":{"endpoint":endpoint,"payload":payload}}),
        )
    };
    let entry = catalog()["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "luna_call")
        .unwrap();
    for option in entry["inputs"][0]["options"].as_array().unwrap() {
        let endpoint = option["value"].as_str().unwrap();
        let mut payload = option["example"].clone();
        let action = parse(endpoint, payload.clone()).unwrap();
        assert_eq!(
            magic_mapper_core::luna_endpoint(action.inputs()).unwrap(),
            endpoint.strip_prefix("luna://").unwrap()
        );
        assert!(parse(&format!("{endpoint}/"), payload.clone()).is_err());
        payload["extra"] = json!(true);
        assert!(parse(endpoint, payload).is_err());
    }
    let picture = "luna://com.webos.settingsservice/setSystemSettings";
    for settings in [
        json!({"backlight":0,"other":true}),
        json!({"backlight":101}),
        json!({"backlight":-1}),
        json!({"backlight":"1"}),
        json!({"other":1}),
    ] {
        assert!(parse(picture, json!({"category":"picture","settings":settings})).is_err());
    }
    assert!(
        parse(
            picture,
            json!({"category":"other","settings":{"backlight":20}})
        )
        .is_err()
    );
    for volume in [json!(-1), json!(101), json!(1.5), json!("5")] {
        assert!(parse("luna://com.webos.audio/setVolume", json!({"volume":volume})).is_err());
    }
    assert!(parse("luna://com.webos.audio/setMute", json!({"mute":1})).is_err());
    for message in [" ", "bad\0message", &"a".repeat(513)] {
        assert!(
            parse(
                "luna://com.webos.notification/createToast",
                json!({"message":message})
            )
            .is_err()
        );
    }
    assert!(parse("luna://unknown/method", json!({})).is_err());
}
