use crate::{
    Error, Result,
    core::{Action, code},
};
use serde_json::{Value, json};
use std::time::Duration;

pub(crate) const BT_AUDIO_CONNECT: &str = "com.webos.service.btaudiosrc/connect";

pub trait Services {
    fn major(&self) -> u32;
    fn luna(&self, endpoint: &'static str, payload: Value) -> Result<Value>;
    fn press(&self, key: u16) -> Result<()>;
    fn webhook(&self, url: &str, method: &str, headers: &[&str], data: Option<&str>) -> Result<()>;
    fn tcp(&self, host: &str, port: u16, command: &str, timeout: Duration) -> Result<()>;
    fn toggle_bluetooth(&self) -> Result<bool>;
}

pub fn toast(tv: &impl Services, message: &str) -> Result<()> {
    tv.luna(
        "com.webos.notification/createToast",
        json!({"message":message}),
    )
    .map(|_| ())
}

fn picture(tv: &impl Services) -> Result<Value> {
    let reply = tv.luna(
        "com.webos.settingsservice/getSystemSettings",
        json!({"category":"picture"}),
    )?;
    if !reply["settings"].is_object() {
        return Err(Error::InvalidResponse);
    }
    Ok(reply["settings"].clone())
}

fn set(tv: &impl Services, settings: Value) -> Result<()> {
    tv.luna(
        "com.webos.settingsservice/setSystemSettings",
        json!({"category":"picture","settings":settings}),
    )
    .map(|_| ())
}

fn set_sound_output(tv: &impl Services, output: &str) -> Result<()> {
    // webOS 4 has no audio/setSoundOutput ("Unknown method", a refusal). Its
    // apiadapter changeSoundOutput takes the same output values.
    match tv.luna(
        "com.webos.service.audio/setSoundOutput",
        json!({"soundOutput":output}),
    ) {
        Err(Error::Rejected) => tv.luna(
            "com.webos.service.apiadapter/audio/changeSoundOutput",
            json!({"output":output}),
        ),
        other => other,
    }
    .map(|_| ())
}

fn sound_output_label(output: &str) -> &str {
    match output {
        "tv_speaker" => "TV speakers",
        "external_optical" => "Optical",
        "external_arc" => "HDMI ARC",
        "external_speaker" => "External speaker",
        "headphone" => "Wired headphones",
        _ => output,
    }
}

/// Only validated catalog actions reach this dispatcher. Optional fields use
/// legacy runtime defaults when absent, not the editor defaults for new actions.
pub fn execute(tv: &impl Services, action: &Action) -> Result<()> {
    let v = action.inputs();
    let text = |key: &str| {
        v[key]
            .as_str()
            .expect("required text field validated by core")
    };
    let notify = |message: String| {
        if v["notifications"] == true {
            toast(tv, &message)
        } else {
            Ok(())
        }
    };
    match action.function() {
        "disabled"=>Ok(()),
        "play_media"=>crate::display::play_media(tv,v),
        "show_display_info"=>crate::display::show_display_info(tv),
        "luna_call"=>crate::call_luna(tv,v),
        "launch_app"=>{
            let mut payload=json!({"id":v["app_id"]});
            if v["params"].as_object().is_some_and(|p|!p.is_empty()){payload["params"]=v["params"].clone();}
            tv.luna("com.webos.service.applicationmanager/launch",payload).map(|_|())
        }
        "press_button"=>tv.press(code(text("button")).unwrap()),
        "screen_off"=>tv.luna("com.webos.service.tvpower/power/turnOffScreen",json!({})).map(|_|()),
        "increase_oled_light"|"reduce_oled_light"|"set_oled_backlight"=>{
            let value=if let Some(value)=v["backlight"].as_i64(){value}else{
                let current=picture(tv)?;
                let level=current["backlight"].as_i64().or_else(||current["backlight"].as_str()?.parse().ok()).filter(|n|(0..=100).contains(n)).ok_or(Error::InvalidResponse)?;
                if v["disable_energy_savings"]!=false && current["energySaving"]!="off" {
                    set(tv,json!({"energySaving":"off"}))?;
                }
                let step=v["increment"].as_i64().unwrap_or(10);
                (if action.function()=="increase_oled_light"{level+step}else{level-step}).clamp(0,100)
            };
            set(tv,json!({"backlight":value}))?;
            notify(format!("OLED Backlight: {value}"))
        }
        "set_energy_mode"=>{
            let mode=text("mode");
            set(tv,json!({"energySaving":mode}))?;
            notify(format!("Energy mode: {mode}"))
        }
        "cycle_energy_mode"=>{
            let current=picture(tv)?;
            let mut modes=["max","med","min","off"];
            if v["reverse_order"]==true {modes.reverse();}
            let start=modes.iter().position(|&m|current["energySaving"]==m).map_or(0,|i|i+1);
            // Some models refuse a mode (the LG HU70 projector refuses "off"). Skip refused
            // modes so the cycle keeps moving, but stop on timeouts and other failures.
            let mut mode=Err(Error::Rejected);
            for candidate in (0..modes.len()).map(|i|modes[(start+i)%modes.len()]) {
                if current["energySaving"]==candidate {continue;}
                match set(tv,json!({"energySaving":candidate})) {
                    Ok(())=>{mode=Ok(candidate);break;}
                    Err(Error::Rejected)=>continue,
                    Err(e)=>return Err(e),
                }
            }
            let mode=mode?;
            notify(format!("Energy mode: {mode}"))
        }
        "toggle_eye_comfort"=>{
            let mode=match picture(tv)?["eyeComfortMode"].as_str(){Some("off")=>"on",Some(_)=>"off",None=>return Err(Error::InvalidResponse)};
            set(tv,json!({"eyeComfortMode":mode}))?;
            notify(format!("Reduce blue light mode: {mode}"))
        }
        "set_dynamic_tone_mapping"=>set(tv,json!({"hdrDynamicToneMapping":v["value"]})),
        "send_ir_command"=>tv.luna("com.webos.service.irdbmanager/sendIrCommand",json!({
            "keyCode":v["keycode"],"buttonState":"single","connectedInput":v["tv_input"],"deviceType":v["device_type"]
        })).map(|_|()),
        "send_cec_button"=>{
            let (endpoint,key)=if tv.major()<5 {("com.webos.service.tv.keymanager/createKeyEvent","code")}else{("com.webos.service.eim/cec/sendKeyEvent","key")};
            let send=|state|tv.luna(endpoint,json!({(key):v["code"],"device":"remoteControl","id":"magic_mapper","type":state}));
            // A missing down acknowledgement need not mean the TV missed the press.
            let down=send("keyDown");
            let up=send("keyUp");
            down.and(up).map(|_|())
        }
        "curl"=>{
            let headers=match &v["headers"] {
                Value::String(s)=>vec![s.as_str()],
                Value::Array(a)=>a.iter().filter_map(Value::as_str).collect(),
                _=>vec![],
            };
            tv.webhook(text("url"),v["method"].as_str().unwrap_or("GET"),&headers,v["data"].as_str())
        }
        "send_tcp_command"=>tv.tcp(text("ip"),v["port"].as_u64().unwrap() as u16,text("command"),Duration::from_secs_f64(v["timeout"].as_f64().unwrap_or(5.0))),
        "toggle_piccap"=>{
            let status=tv.luna("org.webosbrew.piccap.service/status",json!({}))?;
            let endpoint=match status["isRunning"].as_bool().ok_or(Error::InvalidResponse)? {
                true=>"org.webosbrew.piccap.service/stop",false=>"org.webosbrew.piccap.service/start",
            };
            tv.luna(endpoint,json!({})).map(|_|())
        }
        "toggle_bluetooth"=>match tv.toggle_bluetooth(){
            Ok(on)=>notify(format!("Bluetooth: {}",if on{"on"}else{"off"})),
            Err(e)=>{let _=notify("Bluetooth toggle failed".into());Err(e)}
        },
        "set_sound_output"=>{
            let output=text("output");
            set_sound_output(tv,output)?;
            notify(format!("Sound output: {}",sound_output_label(output)))
        }
        "toggle_bluetooth_audio"=>{
            let address=text("address").to_ascii_lowercase();
            let output=v["disconnect_output"].as_str().unwrap_or("tv_speaker");
            let status=tv.luna("com.webos.service.bluetooth2/a2dp/getStatus",json!({"address":&address}))?;
            let connected=status["connected"].as_bool().ok_or(Error::InvalidResponse)?;
            if connected {
                tv.press(code("pause").unwrap())?;
                tv.luna("com.webos.service.bluetooth2/a2dp/disconnect",json!({"address":&address}))?;
                set_sound_output(tv,output)?;
                notify("Bluetooth audio: disconnected".into())
            } else {
                // LG Sound Out also routes audio. A raw A2DP link can leave the TV
                // on its speakers waiting for confirmation. Both calls can be async.
                let payload=json!({"address":address});
                match tv.luna(BT_AUDIO_CONNECT,payload.clone()) {
                    Err(Error::Missing)=>tv.luna("com.webos.service.bluetooth2/a2dp/connect",payload),
                    other=>other,
                }?;
                notify("Bluetooth audio: connecting".into())
            }
        }
        _=>Err(Error::Missing)
    }
}
