//! Built-in media playback and the current video mode on different webOS releases.
use crate::{Error, Result, Services, toast};
use serde_json::{Value, json};

pub(crate) fn play_media(tv: &impl Services, inputs: &Value) -> Result<()> {
    // Match upstream's tentative firmware cutoff between the C9 and C2.
    let player = if tv.major() < 6 {
        "com.webos.app.photovideo"
    } else {
        "com.webos.app.mediadiscovery"
    };
    let kind = inputs["media_type"].as_str().unwrap_or("VIDEO");
    // Both players require a DLNA renderer item even for ordinary HTTP URLs.
    let item = json!({"fullPath":inputs["url"], "deviceType":"DMR", "mediaType":kind});
    tv.luna(
        "com.webos.applicationManager/launch",
        json!({"id":player,"params":{"payload":[item]}}),
    )?;
    Ok(())
}

// Missing services and partial replies are routine across firmware generations.
// A cancelled request must stop the sequence before further queries or a toast.
fn query(tv: &impl Services, endpoint: &'static str, payload: Value) -> Result<Value> {
    match tv.luna(endpoint, payload) {
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Ok(reply) if reply.is_object() && reply["returnValue"] != false => Ok(reply),
        _ => Ok(Value::Null),
    }
}

fn label(value: &Value, limit: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(limit)
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

fn dimension(value: &Value) -> Option<u32> {
    let n = match value.as_str() {
        Some(s) => s.trim().parse().ok()?,
        None => u32::try_from(value.as_u64()?).ok()?,
    };
    (n > 0).then_some(n)
}

// Match the six significant digits of Python's %g, including the switch to
// scientific notation for extreme values. Avoid unbounded decimal expansion.
fn refresh(value: &Value) -> Option<String> {
    let mut hz = value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    if !hz.is_finite() || hz <= 0.0 {
        return None;
    }
    // Older panels report tenths of a Hz, newer ones report Hz.
    if hz >= 200.0 {
        hz /= 10.0;
    }
    let scientific = format!("{hz:.5e}");
    let (mantissa, exponent) = scientific.split_once('e')?;
    let exp = exponent.parse::<i32>().ok()?;
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    Some(if !(-4..6).contains(&exp) {
        format!("{}e{exp:+03}", trim(mantissa))
    } else if exp == 5 {
        format!("{hz:.0}")
    } else {
        let precision = (5 - exp) as usize;
        trim(&format!("{hz:.precision$}"))
    })
}

fn mode(video: &Value) -> Option<String> {
    let width = dimension(&video["width"])?;
    let height = dimension(&video["height"])?;
    let mut text = format!("{width}x{height}");
    if let Some(rate) = refresh(&video["frameRate"]) {
        text.push_str(&format!(" @ {rate} Hz"));
    }
    Some(text)
}

fn video_mode(tv: &impl Services) -> Result<Option<String>> {
    if tv.major() < 7 {
        let info = query(
            tv,
            "com.webos.service.tv.display/getDisplayInfo",
            json!({"sinkType":"MAIN"}),
        )?;
        if let Some(value) = mode(&info) {
            return Ok(Some(value));
        }
    }
    let status = query(tv, "com.webos.service.videooutput/getStatus", json!({}))?;
    Ok(status["video"]
        .as_array()
        .and_then(|videos| videos.iter().filter(|v| v["sink"] == "MAIN").find_map(mode)))
}

fn dynamic_range(value: &Value) -> String {
    let name = label(value, 40);
    let key = name.to_ascii_lowercase();
    if key.contains("dolby") {
        "HDR (Dolby Vision)".into()
    } else if key.contains("hdr") {
        "HDR".into()
    } else if key.contains("sdr") {
        "SDR".into()
    } else {
        name
    }
}

pub(crate) fn show_display_info(tv: &impl Services) -> Result<()> {
    let foreground = query(
        tv,
        "com.webos.service.applicationmanager/getForegroundAppInfo",
        json!({}),
    )?;
    let id = foreground["appId"]
        .as_str()
        .filter(|s| s.len() <= 256 && !s.chars().any(char::is_control))
        .unwrap_or_default();
    let info = query(
        tv,
        "com.webos.service.applicationmanager/getAppInfo",
        json!({"id":id}),
    )?;
    let mut title = label(&info["appInfo"]["title"], 100);
    if title.is_empty() {
        title = id.chars().take(100).collect();
    }
    let mut message = if title.is_empty() {
        String::new()
    } else {
        format!("{title}: ")
    };
    if let Some(mode) = video_mode(tv)? {
        message.push_str(&mode);
        let settings = query(
            tv,
            "com.webos.settingsservice/getSystemSettings",
            json!({"category":"picture"}),
        )?;
        let range = dynamic_range(&settings["dimension"]["dynamicRange"]);
        if !range.is_empty() {
            message.push_str(", ");
            message.push_str(&range);
        }
    } else {
        message.push_str("No video info");
    }
    toast(tv, &message)
}
