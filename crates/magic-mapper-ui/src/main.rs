mod bridge;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod luna;
use magic_mapper_runtime::editor as model;
mod render;
mod sdl_events;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
#[path = "../../../native/webos-compat.rs"]
mod webos_compat;

use bridge::Bridge;
use model::Model;
use render::Display;
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    mouse::MouseButton,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};

const TV: bool = cfg!(all(target_os = "linux", target_arch = "arm"));

fn key(model: &mut Model, code: Keycode) {
    match code {
        Keycode::AcBack | Keycode::Escape => model.back(),
        Keycode::Up => model.move_focus(0, -1),
        Keycode::Down => model.move_focus(0, 1),
        Keycode::Left => model.move_focus(-1, 0),
        Keycode::Right => model.move_focus(1, 0),
        Keycode::Return | Keycode::KpEnter => model.activate(),
        Keycode::Backspace => {
            if let Some(k) = &mut model.keyboard {
                k.value.pop();
            } else {
                model.back()
            }
        }
        _ => {}
    }
}

fn handle(model: &mut Model, display: &Display, event: Event) -> bool {
    match event {
        Event::Quit { .. } | Event::AppTerminating { .. } => model.exit = true,
        Event::Window {
            win_event:
                WindowEvent::Exposed
                | WindowEvent::Restored
                | WindowEvent::Resized(..)
                | WindowEvent::Shown,
            ..
        } => {}
        Event::KeyDown {
            keycode: Some(k),
            repeat,
            ..
        } => {
            if repeat
                && !matches!(
                    k,
                    Keycode::Up
                        | Keycode::Down
                        | Keycode::Left
                        | Keycode::Right
                        | Keycode::Backspace
                )
            {
                return false;
            }
            if i32::from(k) == sdl_events::WEBOS_EXIT_KEYCODE {
                model.exit = true;
            } else {
                key(model, k)
            }
        }
        Event::TextInput { text, .. } => {
            if let Some(k) = &mut model.keyboard {
                k.value.push_str(&text)
            }
        }
        Event::MouseWheel {
            x,
            y,
            precise_x,
            precise_y,
            direction,
            ..
        } => {
            let delta = sdl_events::wheel_delta(x, y, precise_x, precise_y, direction).1;
            if delta != 0. {
                model.move_focus(0, -delta.signum() as i32);
            }
        }
        Event::MouseMotion { x, y, .. }
        | Event::MouseButtonDown {
            x,
            y,
            mouse_btn: MouseButton::Left,
            ..
        } if !model.busy => {
            let click = matches!(event, Event::MouseButtonDown { .. });
            if let Some((_, index)) = display
                .targets
                .iter()
                .find(|(r, _)| r.contains_point((x, y)))
            {
                if let Some(k) = &mut model.keyboard {
                    k.focus = *index
                } else {
                    model.select(*index)
                }
                if click {
                    model.activate()
                }
            } else if click && x < 1200 && model.keyboard.is_none() && !model.panels.is_empty() {
                model.back()
            }
        }
        _ => return false,
    }
    true
}

fn script_step(command: &str, model: &mut Model, display: &mut Display) -> Result<(), String> {
    match command {
        "ok" => key(model, Keycode::Return),
        "back" => key(model, Keycode::Escape),
        "up" => key(model, Keycode::Up),
        "down" => key(model, Keycode::Down),
        "left" => key(model, Keycode::Left),
        "right" => key(model, Keycode::Right),
        _ if command.starts_with("text=") => {
            handle(
                model,
                display,
                Event::TextInput {
                    timestamp: 0,
                    window_id: 0,
                    text: command[5..].to_owned(),
                },
            );
        }
        _ if command.starts_with("expect=") => {
            let title = model
                .panels
                .last()
                .map_or("Remote buttons", |p| p.title.as_str());
            if title != &command[7..] {
                return Err(format!(
                    "Expected {}, got {title} ({})",
                    &command[7..],
                    model.error
                ));
            }
        }
        _ if command.starts_with("capture=") => {
            use sdl2::{pixels::PixelFormatEnum, surface::Surface};
            display.draw(model)?;
            let (w, h) = display.canvas.output_size()?;
            let mut pixels = display.canvas.read_pixels(None, PixelFormatEnum::RGB24)?;
            Surface::from_data(&mut pixels, w, h, w * 3, PixelFormatEnum::RGB24)?
                .save_bmp(&command[8..])?;
        }
        _ if command.starts_with("click=") => {
            let (x, y) = command[6..].split_once(':').ok_or("Expected x:y")?;
            handle(
                model,
                display,
                Event::MouseButtonDown {
                    timestamp: 0,
                    window_id: 0,
                    which: 0,
                    mouse_btn: MouseButton::Left,
                    clicks: 1,
                    x: x.parse().map_err(|_| "Invalid x")?,
                    y: y.parse().map_err(|_| "Invalid y")?,
                },
            );
        }
        _ => return Err(format!("Unknown preview command {command}")),
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut dir = std::env::temp_dir().join("magic-mapper-desktop");
    let mut script: Option<VecDeque<String>> = None;
    if TV {
        // SDL-webOS reads both before the first window. No workers exist yet.
        unsafe {
            std::env::set_var("APPID", "com.github.afonsojramos.magicmapper");
            std::env::set_var(
                "SDL_VIDEO_WAYLAND_WMCLASS",
                "com.github.afonsojramos.magicmapper",
            );
        }
        sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
        sdl2::hint::set("SDL_VIDEO_ALLOW_SCREENSAVER", "1");
        sdl2::hint::set("SDL_RENDER_DRIVER", "opengles2");
    } else {
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--preview" => dir = PathBuf::from(args.next().ok_or("Missing directory")?),
                "--script" => {
                    script = Some(
                        args.next()
                            .ok_or("Missing script")?
                            .split(',')
                            .map(String::from)
                            .collect(),
                    )
                }
                _ => return Err("Use --preview DIR [--script COMMANDS]".into()),
            }
        }
    }
    let ctx = sdl2::init()?;
    let video = ctx.video()?;
    let mut window = video.window(
        if TV {
            "Magic Mapper"
        } else {
            "Magic Mapper · Desktop preview"
        },
        if TV { 1920 } else { 1280 },
        if TV { 1080 } else { 720 },
    );
    if TV {
        video
            .gl_attr()
            .set_context_profile(sdl2::video::GLProfile::GLES);
        video.gl_attr().set_context_version(2, 0);
        window.opengl().fullscreen_desktop();
    } else {
        window.position_centered().resizable();
    }
    let mut builder = window.build().map_err(|e| e.to_string())?.into_canvas();
    if TV {
        builder = builder.accelerated();
    }
    let canvas = builder.build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut display = Display::new(canvas, &creator)?;
    let mut pump = ctx.event_pump()?;
    let bridge = Bridge::new(dir.clone());
    let mut model = Model::new().with_log_wrap(render::log_lines);
    let mut dirty = true;
    let mut toast_until = Instant::now();
    let start = Instant::now();
    video.text_input().stop();
    while !model.exit {
        if let Some(job) = model.next.take()
            && !bridge.submit(job, model.startup_confirmation())
        {
            return Err("Controller worker stopped".into());
        }
        if let Ok((job, reply)) = bridge.rx.try_recv() {
            model.complete(job, reply);
            toast_until = Instant::now() + Duration::from_secs(3);
            dirty = true;
        }
        if !model.toast.is_empty() && Instant::now() >= toast_until {
            model.toast.clear();
            dirty = true;
        }
        if dirty {
            if !TV && model.keyboard.is_some() != video.text_input().is_active() {
                if model.keyboard.is_some() {
                    video.text_input().start()
                } else {
                    video.text_input().stop()
                }
            }
            display.draw(&model)?;
            display.canvas.present();
            dirty = false;
        }
        if let Some(steps) = script.as_mut() {
            if start.elapsed() > Duration::from_secs(45) {
                return Err("Preview timed out".into());
            }
            if model.discovery.is_some() && steps.front().is_some_and(|s| s.starts_with("capture="))
            {
                script_step(&steps.pop_front().unwrap(), &mut model, &mut display)?;
            }
            if model.discovery.is_some() && steps.front().is_some_and(|s| s.starts_with("key=")) {
                let code = steps.pop_front().unwrap()[4..]
                    .parse::<u16>()
                    .map_err(|_| "Expected a button code")?;
                thread_preview_key(&dir, code)?;
            }
            if !model.busy {
                if !model.error.is_empty() {
                    return Err(model.error);
                }
                let Some(step) = steps.pop_front() else { break };
                script_step(&step, &mut model, &mut display)?;
                dirty = true;
                continue;
            }
        }
        if let Some(event) = sdl_events::wait(&mut pump, if model.busy { 20 } else { 150 }, TV) {
            if script.is_none() {
                dirty |= handle(&mut model, &display, event);
            }
            while let Some(event) = sdl_events::poll(&mut pump, TV) {
                if script.is_none() {
                    dirty |= handle(&mut model, &display, event);
                }
            }
        }
    }
    Ok(())
}

fn thread_preview_key(dir: &std::path::Path, code: u16) -> Result<(), String> {
    let start = Instant::now();
    loop {
        let state = std::fs::read(dir.join("status.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if state.is_some_and(|v| v["discovery"]["phase"] == "armed") {
            break;
        }
        if start.elapsed() > Duration::from_secs(4) {
            return Err("Preview discovery never armed".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let socket = std::os::unix::net::UnixDatagram::unbound().map_err(|e| e.to_string())?;
    for value in [1, 0] {
        socket
            .send_to(
                format!("key {code} {value}").as_bytes(),
                dir.join("control.sock"),
            )
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
