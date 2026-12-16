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

pub fn code(name: &str) -> Option<u16> {
    BUTTONS.iter().find(|(_, n)| *n == name).map(|p| p.0)
}

pub fn name(code: u16) -> Option<&'static str> {
    BUTTONS
        .binary_search_by_key(&code, |p| p.0)
        .ok()
        .map(|idx| BUTTONS[idx].1)
}
