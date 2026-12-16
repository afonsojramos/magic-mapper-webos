use crate::code;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

// Both editors and the runtime must reject the same inputs.
pub fn catalog() -> &'static Value {
    static CATALOG: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../action_catalog.json"))
            .expect("bundled action catalog")
    });
    &CATALOG
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "BTreeMap<String, bool>")]
pub struct Settings {
    pub block_mouse: bool,
    pub ir_input_enabled: bool,
    pub ir_exclusive_mode: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            block_mouse: false,
            ir_input_enabled: false,
            ir_exclusive_mode: true,
        }
    }
}

// Serde's derived struct decoder also accepts positional arrays. Settings
// files and partial updates share the Python controller's object-only format.
impl TryFrom<BTreeMap<String, bool>> for Settings {
    type Error = String;

    fn try_from(values: BTreeMap<String, bool>) -> Result<Self, Self::Error> {
        let mut settings = Self::default();
        for (key, value) in values {
            match key.as_str() {
                "block_mouse" => settings.block_mouse = value,
                "ir_input_enabled" => settings.ir_input_enabled = value,
                "ir_exclusive_mode" => settings.ir_exclusive_mode = value,
                _ => return Err(format!("Unknown setting: {key}")),
            }
        }
        Ok(settings)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    function: &'static str,
    inputs: Value,
    app: Option<String>,
}

impl Action {
    pub fn function(&self) -> &'static str {
        self.function
    }
    pub fn inputs(&self) -> &Value {
        &self.inputs
    }
    pub fn condition(&self) -> Option<&str> {
        self.app.as_deref()
    }

    pub fn parse(value: &Value) -> Result<Self, String> {
        let obj = value.as_object().ok_or("Expected an action object")?;
        if obj
            .keys()
            .any(|k| !matches!(k.as_str(), "function" | "inputs" | "appId"))
        {
            return Err("Unknown action property".into());
        }
        let schema = catalog()["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == value["function"])
            .ok_or("Unknown function")?;
        let function = schema["id"].as_str().unwrap();
        let app = obj
            .get("appId")
            .map(|v| {
                v.as_str()
                    .map(String::from)
                    .ok_or("App condition must be text")
            })
            .transpose()?;
        let mut inputs = obj.get("inputs").cloned().unwrap_or_else(|| json!({}));
        let fields = schema["inputs"].as_array().unwrap();
        if inputs
            .as_object()
            .ok_or("Inputs must be an object")?
            .keys()
            .any(|key| !fields.iter().any(|f| f["name"] == key.as_str()))
        {
            return Err(format!("Unknown input for {function}"));
        }
        if function == "play_media" {
            if let Some(kind) = inputs["media_type"].as_str() {
                inputs["media_type"] = Value::String(kind.to_ascii_uppercase());
            }
            let url = inputs["url"].as_str().unwrap_or_default();
            if !valid_media_url(url) {
                return Err("Enter an HTTP or HTTPS media URL with a host".into());
            }
        }
        if function == "luna_call" {
            luna_endpoint(&inputs)?;
        }
        for field in fields {
            let key = field["name"].as_str().unwrap();
            let valid = match inputs.get(key) {
                None => field["required"] != true,
                Some(v) => valid_input(field, v),
            };
            if !valid {
                return Err(format!("Invalid or missing {function}.{key}"));
            }
        }
        Ok(Self {
            function,
            inputs,
            app,
        })
    }
}

fn valid_media_url(url: &str) -> bool {
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.starts_with('[') {
        return authority.parse::<std::net::SocketAddrV6>().is_ok()
            || authority
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .is_some_and(|host| host.parse::<std::net::Ipv6Addr>().is_ok());
    }
    let host = match authority.split_once(':') {
        Some((host, port))
            if !port.is_empty()
                && port.bytes().all(|c| c.is_ascii_digit())
                && port.parse::<u16>().is_ok() =>
        {
            host
        }
        Some(_) => return false,
        None => authority,
    };
    host.strip_suffix('.')
        .unwrap_or(host)
        .split('.')
        .all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        })
}

fn valid_input(field: &Value, v: &Value) -> bool {
    let text = |v: &Value| {
        v.as_str()
            .is_some_and(|s| !s.contains('\0') && (!s.is_empty() || field["allowEmpty"] == true))
    };
    match field["type"].as_str().unwrap() {
        "string" => text(v),
        "stringList" => v
            .as_array()
            .map_or_else(|| text(v), |list| list.iter().all(text)),
        "url" => {
            text(v)
                && v.as_str()
                    .is_some_and(|s| s.starts_with("http://") || s.starts_with("https://"))
        }
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "button" => v.as_str().and_then(code).is_some(),
        "choice" => field["options"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["value"] == *v),
        "integer" if !v.is_i64() && !v.is_u64() => false,
        "integer" | "number" => v.as_f64().is_some_and(|n| {
            field["min"].as_f64().is_none_or(|min| n >= min)
                && field["max"].as_f64().is_none_or(|max| n <= max)
        }),
        _ => false,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Config(BTreeMap<u16, Vec<Action>>);
impl Config {
    pub fn parse(value: &Value) -> Result<Self, String> {
        let mut map = BTreeMap::new();
        for (button, binding) in value.as_object().ok_or("Configuration must be an object")? {
            let key = code(button).ok_or("Unknown remote button")?;
            let actions = if binding == "disabled" {
                vec![Action::parse(&json!({"function":"disabled"}))?]
            } else {
                let list = binding
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_else(|| std::slice::from_ref(binding));
                if list.is_empty() {
                    return Err(format!("No actions for {button}"));
                }
                list.iter()
                    .map(Action::parse)
                    .collect::<Result<Vec<_>, _>>()?
            };
            map.insert(key, actions);
        }
        Ok(Self(map))
    }
    pub fn needs_foreground(&self) -> bool {
        self.0.values().flatten().any(|a| a.app.is_some())
    }
    pub fn conditional(&self, key: u16) -> bool {
        self.0
            .get(&key)
            .is_some_and(|actions| actions.iter().any(|a| a.app.is_some()))
    }
    pub fn actions(&self, key: u16, foreground: Option<&str>) -> Vec<Action> {
        let mut matched = false;
        self.0
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|a| match a.condition() {
                None => true,
                Some("!") => foreground.is_some() && !matched,
                Some(name) if Some(name) == foreground => {
                    matched = true;
                    true
                }
                _ => false,
            })
            .cloned()
            .collect()
    }
}

// The mapper runs as root. Only dispatch exact service methods with their own
// payload schema, even if a future catalog entry exposes another method.
pub fn luna_endpoint(inputs: &Value) -> Result<&'static str, String> {
    let payload = inputs["payload"]
        .as_object()
        .ok_or("Expected a JSON object")?;
    match inputs["endpoint"].as_str() {
        Some("luna://com.webos.service.tvpower/power/turnOnScreen") if payload.is_empty() => {
            Ok("com.webos.service.tvpower/power/turnOnScreen")
        }
        Some("luna://com.webos.service.tvpower/power/turnOffScreen") if payload.is_empty() => {
            Ok("com.webos.service.tvpower/power/turnOffScreen")
        }
        Some("luna://com.webos.notification/createToast") => {
            if payload.len() == 1
                && inputs["payload"]["message"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 512 && !s.contains('\0'))
            {
                Ok("com.webos.notification/createToast")
            } else {
                Err("Use a message of 1 to 512 bytes".into())
            }
        }
        Some("luna://com.webos.audio/setVolume") => {
            if payload.len() == 1
                && inputs["payload"]["volume"]
                    .as_u64()
                    .is_some_and(|n| n <= 100)
            {
                Ok("com.webos.audio/setVolume")
            } else {
                Err("Use a whole number from 0 to 100 for volume".into())
            }
        }
        Some("luna://com.webos.audio/setMute") => {
            if payload.len() == 1 && inputs["payload"]["mute"].is_boolean() {
                Ok("com.webos.audio/setMute")
            } else {
                Err("Use true or false for mute".into())
            }
        }
        _ => Err("Choose a supported method and use {} for screen controls".into()),
    }
}
