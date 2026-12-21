use magic_mapper_core::{
    Action, Config, Effect, Engine, Key,
    Source::{Bluetooth, Infrared},
};
use serde_json::{Value, json};

const RED: Key = Key(Bluetooth, 398);
const IR: Key = Key(Infrared, 398);
const GREEN: Key = Key(Bluetooth, 399);

fn engine(value: Value) -> Engine {
    Engine::new(Config::parse(&value).unwrap(), Default::default())
}
fn launch(function: &str) -> Effect {
    Effect::Launch(vec![Action::parse(&json!({"function":function})).unwrap()])
}
fn replay(button: &str) -> Effect {
    Effect::Launch(vec![
        Action::parse(&json!({"function":"press_button","inputs":{"button":button}})).unwrap(),
    ])
}
fn tap(e: &mut Engine, key: Key, down: u64, up: u64) -> Effect {
    assert_eq!(e.key(key, 1, down, None), Effect::Suppress);
    e.key(key, 0, up, None)
}
fn all() -> Engine {
    engine(json!({"red":{
        "short":{"function":"screen_off"},
        "long":{"function":"toggle_piccap"},
        "double":{"function":"toggle_eye_comfort"}
    }}))
}

#[test]
fn gesture_objects_require_nonempty_flat_legacy_bindings() {
    for invalid in [
        json!({}),
        json!({"long":[]}),
        json!({"short":null}),
        json!({"long":false}),
        json!({"double":{"long":"disabled"}}),
        json!({"short":[{"long":"disabled"}]}),
        json!({"short":"disabled","unrecognized":"disabled"}),
        json!({"function":"screen_off","long":"disabled"}),
        json!({"double":{"function":"press_button","inputs":{"button":"bad"}}}),
    ] {
        assert!(Config::parse(&json!({"red":invalid})).is_err(), "{invalid}");
    }
    let cfg = Config::parse(
        &json!({"red":{"short":"disabled","double":[{"function":"screen_off","appId":"a"}]}}),
    )
    .unwrap();
    assert!(cfg.conditional(398));
    assert!(cfg.needs_foreground());
    assert_eq!(cfg.actions(398, Some("a"))[0].function(), "disabled");
}

#[test]
fn long_uses_strict_legacy_threshold_and_ignores_repeats() {
    let mut e = engine(
        json!({"red":{"long":{"function":"toggle_piccap"}},"code_1040":{"long":"disabled"}}),
    );
    assert_eq!(tap(&mut e, RED, 0, 1000), replay("red"));
    assert_eq!(e.key(RED, 1, 1100, None), Effect::Suppress);
    assert_eq!(e.key(RED, 1, 1900, None), Effect::Suppress);
    assert_eq!(e.key(RED, 2, 2000, None), Effect::Suppress);
    assert_eq!(e.key(RED, 0, 2101, None), launch("toggle_piccap"));
    assert_eq!(
        tap(&mut e, Key(Bluetooth, 1040), 2200, 2220),
        replay("code_1040")
    );
    assert_eq!(
        tap(&mut e, Key(Bluetooth, 1040), 2300, 3400),
        Effect::Suppress
    );
    assert_eq!(e.take_due(4000), None);
}

#[test]
fn double_uses_gap_before_second_down_and_waits_for_release() {
    let mut e = all();
    assert_eq!(tap(&mut e, RED, 0, 20), Effect::Suppress);
    assert_eq!(e.take_due(319), None);
    assert_eq!(e.key(RED, 1, 319, None), Effect::Suppress);
    assert_eq!(e.key(RED, 2, 550, None), Effect::Suppress);
    assert_eq!(e.take_due(1000), None);
    assert_eq!(e.key(RED, 0, 1319, None), launch("toggle_eye_comfort"));
    assert_eq!(e.take_due(2000), None);
    assert_eq!(tap(&mut e, RED, 2100, 2110), Effect::Suppress);
    assert_eq!(tap(&mut e, RED, 2410, 2450), Effect::Suppress);
    assert_eq!(e.take_due(2450), Some(launch("screen_off")));
    assert_eq!(e.take_due(2749), None);
    assert_eq!(e.take_due(2750), Some(launch("screen_off")));
    assert_eq!(e.take_due(2750), None);
}

#[test]
fn second_hold_keeps_both_the_single_and_the_hold() {
    let mut e = all();
    tap(&mut e, RED, 10, 20);
    assert_eq!(tap(&mut e, RED, 30, 1031), launch("screen_off"));
    assert_eq!(e.take_due(1031), Some(launch("toggle_piccap")));
    assert_eq!(e.take_due(2000), None);
}

#[test]
fn conditional_double_snapshots_first_app_and_no_match_never_delays() {
    let mut e = engine(json!({"red":{
        "short":[{"function":"screen_off","appId":"a"},{"function":"toggle_piccap","appId":"!"}],
        "double":[{"function":"toggle_eye_comfort","appId":"a"},{"function":"screen_off","appId":"a"}]
    }}));
    assert!(e.requires_app_at(RED, 1, 0));
    assert_eq!(e.key(RED, 1, 0, Some("b")), Effect::Suppress);
    assert_eq!(
        e.key(RED, 0, 10, Some("a")),
        Effect::Launch(vec![
            Action::parse(&json!({"function":"toggle_piccap","appId":"!"})).unwrap()
        ])
    );
    assert_eq!(e.key(RED, 1, 12, None), Effect::Pass);
    assert_eq!(e.key(RED, 0, 14, None), Effect::Pass);
    e.key(RED, 1, 20, Some("a"));
    e.key(RED, 0, 30, None);
    assert!(!e.requires_app_at(RED, 1, 329));
    assert!(e.requires_app_at(RED, 1, 330));
    assert!(e.requires_app_at(IR, 1, 329));
    e.tick(400);
    // App filtering can deliver an earlier physical key after the current tick.
    e.key(RED, 1, 320, Some("b"));
    let Effect::Launch(actions) = e.key(RED, 0, 340, None) else {
        panic!("missing double")
    };
    assert_eq!(
        actions.iter().map(Action::function).collect::<Vec<_>>(),
        ["toggle_eye_comfort", "screen_off"]
    );
    assert_eq!(e.take_due(500), None);
}

#[test]
fn disabled_gestures_are_independent_and_silent() {
    let mut e = engine(
        json!({"red":{"short":"disabled","long":{"function":"screen_off"},"double":"disabled"},"green":{"double":"disabled"}}),
    );
    assert_eq!(tap(&mut e, RED, 0, 20), Effect::Suppress);
    assert_eq!(e.take_due(320), None);
    assert_eq!(tap(&mut e, RED, 400, 1500), launch("screen_off"));
    tap(&mut e, GREEN, 1510, 1520);
    assert_eq!(tap(&mut e, GREEN, 1530, 1540), Effect::Suppress);
    assert_eq!(e.take_due(2000), None);
}

#[test]
fn independent_timers_expire_during_input_and_cancel_on_detach_or_discovery() {
    let mut e = engine(json!({"red":{"double":"disabled"},"green":{"double":"disabled"}}));
    tap(&mut e, RED, 0, 10);
    tap(&mut e, IR, 20, 30);
    tap(&mut e, GREEN, 40, 50);
    e.key(Key(Bluetooth, 115), 1, 320, None);
    assert_eq!(e.take_due(320), Some(replay("red")));
    e.detach(Infrared, 325);
    assert_eq!(e.take_due(350), Some(replay("green")));
    assert_eq!(e.take_due(351), None);
    tap(&mut e, RED, 360, 370);
    e.discover(400, 3000);
    assert_eq!(e.take_due(700), None);
}

#[test]
fn discovery_and_device_loss_clear_even_a_held_second_press() {
    for discovery in [true, false] {
        let mut e = all();
        tap(&mut e, RED, 0, 20);
        e.key(RED, 1, 25, None);
        if discovery {
            e.discover(30, 3000);
            assert_eq!(e.key(RED, 0, 40, None), Effect::Suppress);
        } else {
            e.detach(Bluetooth, 30);
            assert_eq!(e.key(RED, 0, 40, None), Effect::Pass);
        }
        assert_eq!(e.take_due(2000), None);
    }
}

#[test]
fn conditional_hold_only_intercepts_matching_apps() {
    let mut e = engine(json!({"red":{"long":[
        {"function":"toggle_piccap","appId":"a"},
        {"function":"toggle_eye_comfort","appId":"!"}
    ]}}));
    assert_eq!(e.key(RED, 1, 0, None), Effect::Pass);
    assert_eq!(e.key(RED, 0, 2000, Some("a")), Effect::Pass);
    assert!(e.requires_app(RED, 1));
    e.key(RED, 1, 3000, Some("a"));
    let Effect::Launch(actions) = e.key(RED, 0, 4010, Some("other")) else {
        panic!("missing hold")
    };
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].function(), "toggle_piccap");
    e.key(RED, 1, 4020, Some("a"));
    assert_eq!(e.key(RED, 0, 4030, Some("other")), replay("red"));
}

#[test]
fn observed_ir_does_not_duplicate_a_missing_single() {
    let config =
        Config::parse(&json!({"red":{"double":"disabled"},"green":{"long":"disabled"}})).unwrap();
    let mut e = Engine::new(
        config,
        magic_mapper_core::Settings {
            ir_input_enabled: true,
            ir_exclusive_mode: false,
            ..Default::default()
        },
    );
    tap(&mut e, IR, 1, 20);
    assert_eq!(e.take_due(320), None);
    assert_eq!(tap(&mut e, Key(Infrared, 399), 330, 340), Effect::Suppress);
    assert_eq!(tap(&mut e, GREEN, 350, 360), replay("green"));
}

#[test]
fn discovery_ignores_a_double_tap_queued_for_foreground_lookup() {
    let mut e = all();
    e.discover(100, 3000);
    // A buffered down/up can arrive after discovery starts with its original timestamps.
    tap(&mut e, RED, 0, 10);
    assert_eq!(e.take_due(500), None);
}

#[test]
fn discovery_does_not_capture_a_conditional_press_buffered_before_arming() {
    let mut e = engine(json!({"red":{"double":{"function":"screen_off","appId":"a"}}}));
    e.discover(0, 3000);
    assert!(e.requires_app_at(RED, 1, 200));
    e.tick(300);
    for (value, time) in [(1, 200), (0, 220)] {
        assert_eq!(e.key(RED, value, time, Some("a")), Effect::Suppress);
    }
    assert_eq!(e.take_result(), None);
    assert_eq!(e.take_due(600), None);
    assert_eq!(tap(&mut e, GREEN, 610, 630), Effect::Suppress);
    assert_eq!(
        e.take_result(),
        Some(magic_mapper_core::Discovery::Found(GREEN))
    );
}

#[test]
fn buffered_release_cannot_complete_a_new_capture_of_the_same_button() {
    let mut e = engine(json!({"red":{"function":"screen_off","appId":"a"}}));
    e.discover(0, 3000);
    assert!(e.requires_app_at(RED, 1, 200));
    assert_eq!(e.key(RED, 1, 270, None), Effect::Suppress);
    for (value, time) in [(1, 200), (0, 220)] {
        assert_eq!(e.key(RED, value, time, Some("a")), Effect::Suppress);
    }
    assert_eq!(e.take_result(), None);
    assert_eq!(e.key(RED, 0, 310, None), Effect::Suppress);
    assert_eq!(
        e.take_result(),
        Some(magic_mapper_core::Discovery::Found(RED))
    );
}

#[test]
fn losing_the_receiver_ends_discovery_without_eating_the_next_press() {
    let mut e = engine(json!({}));
    e.discover(0, 3000);
    e.tick(250);
    e.expire_discovery();
    assert_eq!(e.take_result(), Some(magic_mapper_core::Discovery::Timeout));
    e.expire_discovery();
    assert_eq!(e.take_result(), None);
    assert_eq!(e.key(RED, 1, 500, None), Effect::Pass);
    assert_eq!(e.key(RED, 0, 510, None), Effect::Pass);
    e.discover(600, 3000);
    e.key(IR, 1, 850, None);
    e.detach(Bluetooth, 860);
    assert_eq!(e.take_result(), None);
    e.detach(Infrared, 870);
    assert_eq!(e.take_result(), Some(magic_mapper_core::Discovery::Timeout));
    e.discover(900, 3000);
    tap(&mut e, GREEN, 1200, 1220);
    e.expire_discovery();
    assert_eq!(
        e.take_result(),
        Some(magic_mapper_core::Discovery::Found(GREEN))
    );
}

#[test]
fn shared_receivers_can_trade_places_during_a_double_press() {
    for (first, second) in [(IR, RED), (RED, IR)] {
        let config =
            Config::parse(&json!({"red":{"double":{"function":"screen_off","appId":"a"}}}))
                .unwrap();
        let mut e = Engine::new(
            config,
            magic_mapper_core::Settings {
                ir_input_enabled: true,
                ..Default::default()
            },
        );
        assert!(e.requires_app_at(first, 1, 0));
        assert_eq!(e.key(first, 1, 0, Some("a")), Effect::Suppress);
        assert_eq!(e.key(first, 0, 50, None), Effect::Suppress);
        assert!(!e.requires_app_at(second, 1, 170));
        assert_eq!(
            tap(&mut e, second, 170, 215),
            Effect::Launch(vec![
                Action::parse(&json!({"function":"screen_off","appId":"a"})).unwrap()
            ])
        );
        assert_eq!(e.take_due(600), None);
    }
}
