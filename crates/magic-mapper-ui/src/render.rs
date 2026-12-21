use crate::model::{HOME_ROWS, Model, Op, PANEL_ROWS, Request, text};
use fontdue::{Font, Metrics};
use sdl2::{
    pixels::{Color, PixelFormatEnum},
    rect::Rect,
    render::{BlendMode, Canvas, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::{collections::HashMap, sync::LazyLock};

const ROW_TITLE_WIDTH: i32 = 522;
const ROW_TITLE_SIZE: u16 = 20;
static FONTS: LazyLock<[Font; 2]> = LazyLock::new(|| {
    [
        include_bytes!("../../../native/fonts/font-400.ttf") as &[u8],
        include_bytes!("../../../native/fonts/font-650.ttf") as &[u8],
    ]
    .map(|bytes| Font::from_bytes(bytes, Default::default()).expect("bundled UI font"))
});

// Split after reversing the entries so continuation lines stay in reading order.
// Reserve the same trailing space that line() uses for an ellipsis.
pub fn log_lines(line: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut width = 0.;
    let size = ROW_TITLE_SIZE as f32;
    for (i, ch) in line.char_indices() {
        let ch = if ch.is_control() { ' ' } else { ch };
        let advance = FONTS[1].metrics(ch, size).advance_width;
        if width + advance + size > ROW_TITLE_WIDTH as f32 {
            result.push(&line[start..i]);
            start = i;
            width = 0.;
        }
        width += advance;
    }
    result.push(&line[start..]);
    result
}

const DARK: Color = Color::RGB(11, 14, 13);
const SURFACE: Color = Color::RGB(28, 31, 30);
const PANEL: Color = Color::RGB(21, 25, 24);
const LINE: Color = Color::RGB(48, 53, 51);
const WHITE: Color = Color::RGB(246, 247, 243);
const MUTE: Color = Color::RGB(179, 186, 181);
const LIME: Color = Color::RGB(228, 255, 67);
type DrawResult = Result<(), String>;
struct Glyph<'a> {
    metrics: Metrics,
    texture: Option<Texture<'a>>,
}

pub struct Display<'a> {
    pub canvas: Canvas<Window>,
    creator: &'a TextureCreator<WindowContext>,
    glyphs: HashMap<(char, u16, bool), Glyph<'a>>,
    pub targets: Vec<(Rect, usize)>,
}

impl<'a> Display<'a> {
    pub fn new(
        mut canvas: Canvas<Window>,
        creator: &'a TextureCreator<WindowContext>,
    ) -> Result<Self, String> {
        canvas
            .set_logical_size(1920, 1080)
            .map_err(|e| e.to_string())?;
        canvas.set_blend_mode(BlendMode::Blend);
        Ok(Self {
            canvas,
            creator,
            glyphs: HashMap::new(),
            targets: vec![],
        })
    }
    fn rect(&mut self, rect: Rect, color: Color) -> DrawResult {
        self.canvas.set_draw_color(color);
        self.canvas.fill_rect(rect)
    }
    fn glyph(&mut self, ch: char, size: u16, bold: bool) -> DrawResult {
        let key = (ch, size, bold);
        if self.glyphs.contains_key(&key) {
            return Ok(());
        }
        let (metrics, alpha) = FONTS[bold as usize].rasterize(ch, size as f32);
        let texture = if alpha.is_empty() {
            None
        } else {
            let mut t = self
                .creator
                .create_texture_static(
                    PixelFormatEnum::RGBA32,
                    metrics.width as u32,
                    metrics.height as u32,
                )
                .map_err(|e| e.to_string())?;
            let mut pixels = vec![255; alpha.len() * 4];
            for (p, a) in pixels.chunks_exact_mut(4).zip(alpha) {
                p[3] = a;
            }
            t.update(None, &pixels, metrics.width * 4)
                .map_err(|e| e.to_string())?;
            t.set_blend_mode(BlendMode::Blend);
            Some(t)
        };
        self.glyphs.insert(key, Glyph { metrics, texture });
        Ok(())
    }

    fn width(&self, s: &str, size: u16, bold: bool) -> i32 {
        let font = &FONTS[bold as usize];
        s.chars()
            .map(|ch| font.metrics(ch, size as f32).advance_width)
            .sum::<f32>()
            .ceil() as i32
    }
    fn line(
        &mut self,
        s: &str,
        pos: (i32, i32),
        max: i32,
        size: u16,
        bold: bool,
        color: Color,
    ) -> DrawResult {
        let (x, baseline) = pos;
        let mut pen = x as f32;
        let mut chars = s.chars().peekable();
        while let Some(mut ch) = chars.next() {
            if ch.is_control() {
                ch = ' ';
            }
            self.glyph(ch, size, bold)?;
            let w = self.glyphs[&(ch, size, bold)].metrics.advance_width;
            let clipped = pen
                + w
                + (if chars.peek().is_some() {
                    size as f32
                } else {
                    0.
                })
                > (x + max) as f32;
            if clipped {
                ch = '…';
                self.glyph(ch, size, bold)?;
            }
            let g = self.glyphs.get_mut(&(ch, size, bold)).unwrap();
            let m = g.metrics;
            if let Some(texture) = &mut g.texture {
                texture.set_color_mod(color.r, color.g, color.b);
                self.canvas.copy(
                    texture,
                    None,
                    Rect::new(
                        pen.round() as i32 + m.xmin,
                        baseline - m.ymin - m.height as i32,
                        m.width as u32,
                        m.height as u32,
                    ),
                )?;
            }
            if clipped {
                break;
            }
            pen += w;
        }
        Ok(())
    }
    fn wrapped(
        &mut self,
        s: &str,
        at: (i32, i32),
        width: i32,
        size: u16,
        lines: usize,
        color: Color,
    ) -> DrawResult {
        let mut line = String::new();
        let mut index = 1;
        let mut y = at.1;
        for word in s.split_whitespace() {
            if index < lines
                && !line.is_empty()
                && self.width(&line, size, false)
                    + self.width(word, size, false)
                    + i32::from(size)
                    + 8
                    > width
            {
                self.line(&line, (at.0, y), width, size, false, color)?;
                y += size as i32 + 8;
                line.clear();
                index += 1;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        self.line(&line, (at.0, y), width, size, false, color)
    }
    fn center(&mut self, s: &str, r: Rect, size: u16, bold: bool, color: Color) -> DrawResult {
        let width = (r.width() as i32 - 12).max(0);
        self.line(
            s,
            (
                r.center().x - self.width(s, size, bold).min(width) / 2,
                r.center().y + size as i32 / 3,
            ),
            width,
            size,
            bold,
            color,
        )
    }
    fn button(&mut self, index: usize, r: Rect, focus: bool, normal: Color) -> DrawResult {
        self.targets.push((r, index));
        if focus {
            self.rect(
                Rect::new(r.x() - 5, r.y() - 5, r.width() + 10, r.height() + 10),
                LIME,
            )?;
            self.rect(
                Rect::new(r.x() - 3, r.y() - 3, r.width() + 6, r.height() + 6),
                DARK,
            )?;
        }
        self.rect(r, if focus { WHITE } else { normal })
    }
    fn sliders(&mut self, x: i32, y: i32, ink: Color) -> DrawResult {
        self.canvas.set_draw_color(ink);
        for (dy, offset) in [(-8, -5), (0, 5), (8, -2)] {
            self.canvas.draw_line((x, y + dy), (x + 24, y + dy))?;
            self.canvas
                .fill_rect(Rect::new(x + 9 + offset, y + dy - 3, 6, 6))?;
        }
        Ok(())
    }

    // Headings are painted outside the row hit boxes and never receive focus.
    fn settings_heading(&mut self, op: &Op, y: i32) -> DrawResult {
        let title = match op {
            Op::Request(Request::Status) => {
                self.center("!", Rect::new(1264, y - 15, 26, 28), 21, true, LIME)?;
                "STARTUP"
            }
            Op::Request(Request::Settings(_)) => {
                self.rect(Rect::new(1269, y - 12, 14, 24), LIME)?;
                self.rect(Rect::new(1271, y - 10, 10, 20), PANEL)?;
                self.rect(Rect::new(1273, y - 8, 6, 5), LIME)?;
                for x in [1273, 1277] {
                    for dy in [1, 5] {
                        self.rect(Rect::new(x, y + dy, 2, 2), LIME)?;
                    }
                }
                "REMOTE"
            }
            Op::Request(Request::Install | Request::Start | Request::Stop) => {
                self.sliders(1264, y, LIME)?;
                "MAPPER"
            }
            Op::Uninstall => {
                self.rect(Rect::new(1268, y - 5, 16, 16), LIME)?;
                self.rect(Rect::new(1270, y - 5, 12, 14), PANEL)?;
                for x in [1273, 1277] {
                    self.rect(Rect::new(x, y - 2, 2, 9), LIME)?;
                }
                self.rect(Rect::new(1266, y - 8, 20, 2), LIME)?;
                self.rect(Rect::new(1273, y - 11, 6, 2), LIME)?;
                "MAINTENANCE"
            }
            _ => return Ok(()),
        };
        self.line(title, (1302, y + 6), 500, 17, true, LIME)
    }

    fn home(&mut self, model: &Model) -> DrawResult {
        self.rect(Rect::new(96, 62, 44, 44), LIME)?;
        self.center("M", Rect::new(96, 62, 44, 44), 24, true, DARK)?;
        self.line("Magic Mapper", (157, 92), 600, 22, true, WHITE)?;
        let state = if model.status.is_null() {
            if model.busy {
                "Checking"
            } else {
                "Unavailable"
            }
        } else if model.running() {
            "Running"
        } else if model.waiting_for_remote() {
            "Waiting for remote"
        } else if model.installed() {
            "Stopped"
        } else {
            "Not set up"
        };
        let x = 1736 - self.width(state, 18, false);
        self.rect(
            Rect::new(x - 22, 80, 10, 10),
            if model.running() { LIME } else { MUTE },
        )?;
        self.line(state, (x, 91), 200, 18, false, MUTE)?;
        let hot = model.focus == 0;
        self.button(0, Rect::new(1768, 56, 56, 56), hot, SURFACE)?;
        self.sliders(1784, 84, if hot { DARK } else { WHITE })?;
        self.line("Remote buttons", (96, 209), 1300, 52, true, WHITE)?;
        let count = model.main.len() - 2;
        let setup = "Setup runs the mapper as root and listens for your first button. The mapper and a cleanup check run at startup.";
        if let Some(warning) = model.mapper_warning() {
            self.line(warning, (96, 246), 1400, 19, true, LIME)?;
        } else {
            self.line(
                &format!(
                    "{count} button{} changed",
                    if count == 1 { "" } else { "s" }
                ),
                (96, 246),
                920,
                19,
                false,
                MUTE,
            )?;
        }
        let primary = Rect::new(1560, 174, 264, 68);
        self.button(1, primary, model.focus == 1, WHITE)?;
        let title = if model.status.is_null() && model.busy {
            "Checking…".into()
        } else if model.running() && model.installed() {
            "Map Button".into()
        } else {
            model.main[1].title.clone()
        };
        self.center(&title, primary, 20, true, DARK)?;
        self.rect(Rect::new(96, 290, 1728, 1), LINE)?;
        if count == 0 {
            let (heading, copy) = if model.status.is_null() {
                (
                    "Connect to the mapper",
                    "Homebrew Channel must be running as root.",
                )
            } else if !model.installed() {
                ("Set up your remote", setup)
            } else if model.waiting_for_remote() {
                (
                    "Waiting for the remote",
                    "The mapper will start when the TV detects your remote.",
                )
            } else if !model.running() {
                ("Mapper stopped", "Start the mapper to change a button.")
            } else {
                (
                    "Choose your first button",
                    "Select Map Button, then press the button you want to change.",
                )
            };
            self.line(heading, (96, 413), 1500, 32, true, WHITE)?;
            self.line(copy, (96, 465), 1500, 24, false, MUTE)?;
        }
        let start = model.start;
        let mut y = 312;
        for (index, row) in model
            .main
            .iter()
            .enumerate()
            .skip(2 + start)
            .take(HOME_ROWS)
        {
            let focused = model.focus == index;
            let r = Rect::new(96, y, 1728, 96);
            self.button(index, r, focused, SURFACE)?;
            let fg = if focused { DARK } else { WHITE };
            self.line(&row.title, (126, y + 57), 340, 22, true, fg)?;
            self.line(
                &row.detail,
                (480, y + 56),
                1240,
                19,
                false,
                if focused { PANEL } else { MUTE },
            )?;
            self.line("›", (1780, y + 56), 36, 27, false, fg)?;
            y += 108;
        }
        let footer = if count == 0 { 960 } else { y + 22 };
        self.line(
            if count > 0 && !model.installed() {
                setup
            } else {
                "OK   Select          Back   Close          ↑ ↓   Navigate"
            },
            (96, footer),
            1250,
            17,
            false,
            MUTE,
        )?;
        if count > HOME_ROWS {
            self.line(
                &format!("{}–{}  /  {count}", start + 1, start + HOME_ROWS),
                (1630, footer),
                194,
                18,
                false,
                MUTE,
            )?;
        }
        Ok(())
    }
    fn overlay(&mut self, model: &Model) -> DrawResult {
        self.targets.clear();
        self.rect(Rect::new(0, 0, 1920, 1080), Color::RGBA(0, 0, 0, 182))?;
        if let Some(prompt) = &model.discovery {
            let (title, hint) = match prompt {
                crate::model::DiscoveryPrompt::Source => (
                    "Press a remote button",
                    "Press and release the button you want to change.",
                ),
                crate::model::DiscoveryPrompt::Target => (
                    "Press the target button",
                    "The first button will act like this one.",
                ),
            };
            self.rect(Rect::new(544, 342, 832, 396), PANEL)?;
            // Remote silhouette and highlighted OK pad, aligned to the dialog center.
            self.rect(Rect::new(938, 387, 44, 84), LIME)?;
            self.rect(Rect::new(942, 391, 36, 76), PANEL)?;
            self.rect(Rect::new(949, 402, 8, 4), LIME)?;
            self.rect(Rect::new(963, 402, 8, 4), LIME)?;
            self.rect(Rect::new(949, 416, 22, 22), LIME)?;
            self.rect(Rect::new(949, 448, 22, 5), LIME)?;
            self.center(title, Rect::new(570, 497, 780, 62), 38, true, WHITE)?;
            self.center(hint, Rect::new(570, 565, 780, 44), 23, false, MUTE)?;
            self.center(
                "Back   Cancel",
                Rect::new(570, 653, 780, 42),
                19,
                true,
                LIME,
            )?;
            return Ok(());
        }
        self.rect(Rect::new(1200, 0, 720, 1080), PANEL)?;
        let Some(p) = model.panels.last() else {
            return Ok(());
        };
        self.line(&p.eyebrow, (1264, 85), 592, 17, true, LIME)?;
        self.line(&p.title, (1264, 148), 592, 38, false, WHITE)?;
        self.wrapped(&p.hint, (1264, 196), 592, 19, 3, MUTE)?;
        let start = p.start;
        let overview = matches!(
            p.rows.first().map(|r| &r.op),
            Some(Op::Categories | Op::ConfirmReplacement)
        ) && matches!(p.rows.get(1).map(|r| &r.op), Some(Op::Gesture(1)));
        let settings = p.is_settings();
        let compact = p.visible_rows() > PANEL_ROWS;
        let warning_first = settings && matches!(p.rows[0].op, Op::Request(Request::Status));
        let mut y = if settings {
            166
        } else if p.hint.is_empty() {
            202
        } else {
            286
        };
        for (i, row) in p.rows.iter().enumerate().skip(start).take(p.visible_rows()) {
            if settings
                && (i == 0
                    || (warning_first && i == 1)
                    || matches!(
                        row.op,
                        Op::Request(Request::Start | Request::Stop) | Op::Uninstall
                    ))
            {
                self.settings_heading(&row.op, y + if warning_first { 19 } else { 24 })?;
                y += if warning_first { 38 } else { 50 };
            } else if i > start
                && (matches!(row.op, Op::Rules | Op::Save)
                    || matches!(row.op, Op::Gesture(1))
                        && matches!(p.rows[i - 1].op, Op::Category(_)))
            {
                y += 16;
            }
            let inline = overview && i < 3;
            let focus = i == p.focus;
            let fg = if focus { DARK } else { WHITE };
            let sub = if focus { LINE } else { MUTE };
            let rect = Rect::new(1264, y, 592, if compact { 74 } else { 88 });
            self.button(i, rect, focus, PANEL)?;
            self.line(
                &row.title,
                (
                    1282,
                    y + if inline || row.detail.is_empty() {
                        52
                    } else {
                        32
                    } - if compact { 5 } else { 0 },
                ),
                ROW_TITLE_WIDTH,
                ROW_TITLE_SIZE,
                true,
                fg,
            )?;
            if inline {
                let width = self.width(&row.detail, 18, false).min(348);
                self.line(
                    &row.detail,
                    (1794 - width, y + 52),
                    width + 18,
                    18,
                    false,
                    sub,
                )?;
            } else {
                self.wrapped(
                    &row.detail,
                    (1282, y + if compact { 54 } else { 57 }),
                    516,
                    16,
                    if compact { 1 } else { 2 },
                    sub,
                )?;
            }
            if row.opens_menu() || p.opens_startup(i) {
                self.line("›", (1812, y + 52), 32, 26, false, sub)?;
            }
            if !focus {
                self.rect(Rect::new(1264, rect.bottom() - 1, 592, 1), LINE)?;
            }
            y = rect.bottom() + 6;
        }
        self.line(
            "Back   Return      OK   Select",
            (1264, 997),
            450,
            18,
            false,
            MUTE,
        )?;
        if p.rows.len() > p.visible_rows() {
            self.line(
                &format!("{} / {}", p.focus + 1, p.rows.len()),
                (1732, 997),
                130,
                18,
                false,
                MUTE,
            )?;
        }
        Ok(())
    }
    fn keyboard(&mut self, model: &Model) -> DrawResult {
        let Some(k) = &model.keyboard else {
            return Ok(());
        };
        self.targets.clear();
        self.rect(Rect::new(0, 0, 1920, 1080), Color::RGBA(0, 0, 0, 182))?;
        self.rect(Rect::new(274, 136, 1372, 788), PANEL)?;
        self.line(text(&k.field["label"]), (336, 221), 1200, 34, true, WHITE)?;
        let raw = k.value.replace('\n', " ↵ ");
        let mut offset = raw.len().saturating_sub(360);
        while !raw.is_char_boundary(offset) {
            offset += 1
        }
        let mut tail = &raw[offset..];
        while self.width(tail, 25, false) > 1140 {
            tail = &tail[tail.chars().next().unwrap().len_utf8()..];
        }
        self.rect(Rect::new(336, 258, 1248, 82), SURFACE)?;
        self.line(&format!("{tail}|"), (360, 308), 1198, 25, false, LIME)?;
        for (i, key) in k.keys().iter().enumerate() {
            let (x, y, w) = if i < 40 {
                (336 + (i % 10) as i32 * 125, 382 + (i / 10) as i32 * 82, 114)
            } else {
                (336 + (i - 40) as i32 * 209, 724, 198)
            };
            let rect = Rect::new(x, y, w, 70);
            self.button(i, rect, i == k.focus, SURFACE)?;
            self.center(key, rect, 23, true, if i == k.focus { DARK } else { WHITE })?;
        }
        self.line("Back   Discard edits", (336, 855), 900, 19, false, MUTE)?;
        Ok(())
    }
    pub fn draw(&mut self, model: &Model) -> DrawResult {
        self.targets.clear();
        if self.glyphs.len() > 1400 {
            self.glyphs.clear();
        }
        self.canvas.set_draw_color(DARK);
        self.canvas.clear();
        self.home(model)?;
        if !model.panels.is_empty() || model.discovery.is_some() {
            self.overlay(model)?;
        }
        self.keyboard(model)?;
        let message = if !model.error.is_empty() {
            model.error.as_str()
        } else if model.busy && !model.status.is_null() && model.discovery.is_none() {
            "Working…"
        } else {
            model.toast.as_str()
        };
        if !message.is_empty() {
            let r = Rect::new(96, 990, 1060, 62);
            self.rect(
                r,
                if model.error.is_empty() {
                    LIME
                } else {
                    Color::RGB(255, 182, 154)
                },
            )?;
            self.line(message, (118, 1029), 1016, 20, true, DARK)?;
        }
        Ok(())
    }
}
