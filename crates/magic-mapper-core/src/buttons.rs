//! Linux key codes from the pinned Magic Mapper release. See native/upstream.json.
pub const BUTTONS: &[(u16, &str)] = &[
    (2, "1"),
    (3, "2"),
    (4, "3"),
    (5, "4"),
    (6, "5"),
    (7, "6"),
    (8, "7"),
    (9, "8"),
    (10, "9"),
    (11, "0"),
    (28, "ok"),
    (103, "up"),
    (105, "left"),
    (106, "right"),
    (108, "down"),
    (114, "vol_down"),
    (115, "vol_up"),
    (119, "pause"),
    (128, "stop"),
    (139, "settings"),
    (167, "record"),
    (168, "rewind"),
    (174, "exit"),
    (207, "play"),
    (208, "fastforward"),
    (217, "search_alt"),
    (358, "info"),
    (362, "guide"),
    (398, "red"),
    (399, "green"),
    (400, "yellow"),
    (401, "blue"),
    (402, "ch_up"),
    (403, "ch_down"),
    (412, "back"),
    (428, "voice"),
    (771, "channels"),
    (773, "home"),
    (787, "channels_alt"),
    (799, "...alt"),
    (829, "sap"),
    (994, "..."),
    (1037, "netflix"),
    (1038, "prime"),
    (1042, "disney"),
    (1043, "lg_channels"),
    (1044, "rakuten"),
    (1083, "search"),
    (1086, "alexa"),
    (1107, "sling"),
    (1116, "tv"),
    (1117, "google"),
    (1123, "home_hub"),
    (1124, "accessibility"),
];

// webOS extends the usual Linux key space with remote keys above 0x2ff.
// Keep power, reserved codes, BTN_* events and the LG pointer out of discovery.
pub(crate) fn mappable(key: u16) -> bool {
    matches!(key, 1..=0x4ff)
        && !matches!(key, 116 | 240 | 255 | 0x100..=0x15f | 356 | 0x220..=0x223 | 0x2c0..=0x2ff | 1198)
}

pub fn code(button: &str) -> Option<u16> {
    if let Some(raw) = button.strip_prefix("code_") {
        // Numeric spellings must never shadow another binding in the same map.
        if raw.starts_with('0') || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let key = raw.parse::<u16>().ok()?;
        return (mappable(key) && name(key).is_none()).then_some(key);
    }
    BUTTONS.iter().find(|(_, n)| *n == button).map(|p| p.0)
}

pub fn name(code: u16) -> Option<&'static str> {
    BUTTONS
        .binary_search_by_key(&code, |p| p.0)
        .ok()
        .map(|idx| BUTTONS[idx].1)
}

#[test]
fn raw_keys_are_canonical_and_distinct_from_named_buttons() {
    for &(key, button) in BUTTONS {
        assert!(mappable(key));
        assert_eq!(code(button), Some(key));
        assert_eq!(code(&format!("code_{key}")), None);
    }
    for raw in [
        "", "+1040", "-1", "01040", "1040 ", "0", "116", "240", "255", "272", "330", "356", "544",
        "704", "1198", "65535", "65536",
    ] {
        assert_eq!(code(&format!("code_{raw}")), None);
    }
    assert_eq!(code("code_1040"), Some(1040));
    assert_eq!(name(1040), None);
}

#[test]
fn unknown_keys_work_in_both_positions_without_aliasing() {
    use crate::Config;
    use serde_json::json;
    let mapping = json!({"code_1040":{"function":"press_button","inputs":{"button":"code_1041"}}});
    let config = Config::parse(&mapping).unwrap();
    let action = &config.actions(1040, None)[0];
    assert_eq!(
        code(action.inputs()["button"].as_str().unwrap()),
        Some(1041)
    );
    for raw in ["code_1037", "code_1198", "code_272", "code_0", "code_01040"] {
        assert!(Config::parse(&json!({"netflix":"disabled",raw:"disabled"})).is_err());
        assert!(
            Config::parse(&json!({"red":{"function":"press_button","inputs":{"button":raw}}}))
                .is_err()
        );
    }
}
