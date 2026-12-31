//! This module lives on the engine thread. No Ghostty handle crosses a thread.
use crate::{
    redaction::sensitive,
    terminal_settings::{CellSize, TerminalSettings},
};
use anyhow::Result;
use ghostty_vt::{
    Event, RenderState, Terminal, TerminalOptions, key, mouse, paste,
    render::{CellIterator, RowIterator},
    screen::{CellWide, Screen},
    style::{Palette, RgbColor, Underline},
    terminal::{Mode, ScrollViewport},
};

const BG: u32 = 0x0d1018;
const FG: u32 = 0xeef2ff;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Span {
    pub x: usize,
    pub width: usize,
    pub text: String,
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Default, Debug, Clone)]
pub struct Row {
    pub spans: Vec<Span>,
    pub wrapped: bool,
}

#[derive(Default, Debug, Clone)]
pub struct Frame {
    pub rows: Vec<Row>,
    pub cursor: Option<(usize, usize)>,
    pub mouse: bool,
    pub alternate: bool,
    pub scrolled: bool,
}

impl Frame {
    pub fn copy(&self, start: (usize, usize), end: (usize, usize)) -> String {
        let ((y1, x1), (y2, x2)) = (start.min(end), start.max(end));
        let mut out = String::new();
        for (y, row) in self.rows.iter().enumerate().take(y2 + 1).skip(y1) {
            let mut line = String::new();
            for span in &row.spans {
                if (y == y1 && span.x + span.width <= x1) || (y == y2 && span.x > x2) {
                    continue;
                }
                if span.text.is_ascii() {
                    let start = if y == y1 {
                        x1.saturating_sub(span.x)
                    } else {
                        0
                    };
                    let end = if y == y2 {
                        (x2 + 1).saturating_sub(span.x)
                    } else {
                        span.width
                    };
                    if let Some(s) = span.text.get(start..end.min(span.text.len())) {
                        line.push_str(s);
                    }
                } else {
                    line.push_str(&span.text);
                }
            }
            out.push_str(line.trim_end());
            if y < y2 && !row.wrapped {
                out.push('\n');
            }
        }
        out
    }
}

#[derive(Debug)]
pub enum Input {
    Text(String),
    Key {
        name: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    Paste(String),
    Mouse(mouse::Action, mouse::Button, usize, usize),
    Scroll(isize),
}

pub struct Vt {
    terminal: Terminal,
    state: RenderState,
    rows: RowIterator,
    cells: CellIterator,
    keyboard: key::Encoder,
    pointer: mouse::Encoder,
    cell: CellSize,
    scroll_on_input: bool,
}

fn color(c: RgbColor) -> u32 {
    u32::from_be_bytes([0, c.r, c.g, c.b])
}
fn rgb(c: u32) -> RgbColor {
    let [_, r, g, b] = c.to_be_bytes();
    RgbColor { r, g, b }
}

impl Vt {
    pub fn new(cols: u16, rows: u16, settings: &TerminalSettings, cell: CellSize) -> Result<Self> {
        let mut terminal = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: usize::from(settings.scrollback_mb) * 1_000_000,
        })?;
        let mut palette = Palette::default();
        for (slot, c) in palette.0.iter_mut().zip([
            0x161c2c, 0xf87171, 0x34d399, 0xf5a623, 0x80aeff, 0xbb9af7, 0x38bdf8, 0xc7d1e2,
            0x737f96, 0xff9292, 0x6ee7b7, 0xfbbf24, 0x9fc7ff, 0xd8b4fe, 0x67e8f9, 0xeef2ff,
        ]) {
            *slot = rgb(c);
        }
        terminal.set_default_color_palette(Some(palette))?;
        terminal.set_default_fg_color(Some(rgb(FG)))?;
        terminal.set_default_bg_color(Some(rgb(BG)))?;
        terminal.set_size_reports(true);
        terminal.set_xtversion(Some("Stars 0.3 Beta".into()));
        terminal.resize(cols, rows, cell.width.into(), cell.height.into())?;
        Ok(Self {
            terminal,
            state: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            keyboard: key::Encoder::new()?,
            pointer: mouse::Encoder::new()?,
            cell,
            scroll_on_input: settings.scroll_on_input,
        })
    }
    pub fn set_scroll_on_input(&mut self, enabled: bool) {
        self.scroll_on_input = enabled;
    }

    pub fn resize(&mut self, cols: u16, rows: u16, cell: CellSize) -> Result<Vec<u8>> {
        self.terminal
            .resize(cols, rows, cell.width.into(), cell.height.into())?;
        self.cell = cell;
        Ok(self.replies())
    }
    fn replies(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for ev in self.terminal.events() {
            if let Event::PtyWrite(b) = ev {
                bytes.extend(b);
            }
        }
        bytes
    }
    pub fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        self.terminal.vt_write(data);
        self.replies()
    }
    pub fn prompt(&mut self, text: &str) -> Result<Vec<u8>> {
        let content = if self.terminal.mode(Mode::BRACKETED_PASTE)? {
            text.to_owned()
        } else {
            text.replace('\n', " ")
        };
        let mut bytes = self.input(Input::Paste(content))?;
        bytes.extend(self.input(Input::Key {
            name: "enter".into(),
            ctrl: false,
            shift: false,
            alt: false,
        })?);
        Ok(bytes)
    }
    pub fn input(&mut self, input: Input) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        match input {
            Input::Scroll(lines) => self.terminal.scroll_viewport(ScrollViewport::Delta(lines)),
            Input::Mouse(action, button, x, y) => {
                let (width, height) = (u32::from(self.cell.width), u32::from(self.cell.height));
                let mut event = mouse::Event::new()?;
                event
                    .set_action(action)
                    .set_button(Some(button))
                    .set_position(mouse::Position {
                        x: (x as f32 + 0.5) * width as f32,
                        y: (y as f32 + 0.5) * height as f32,
                    });
                self.pointer
                    .set_options_from_terminal(&self.terminal)
                    .set_size(mouse::EncoderSize {
                        screen_width: self.terminal.cols()? as u32 * width,
                        screen_height: self.terminal.rows()? as u32 * height,
                        cell_width: width,
                        cell_height: height,
                        padding_left: 0,
                        padding_right: 0,
                        padding_top: 0,
                        padding_bottom: 0,
                    })
                    .set_any_button_pressed(matches!(action, mouse::Action::Motion))
                    .encode_to_vec(&event, &mut out)?;
                return Ok(out);
            }
            Input::Paste(text) => {
                let mut bytes = text.into_bytes();
                out.resize(bytes.len() * 2 + 32, 0);
                let n = paste::encode(
                    &mut bytes,
                    self.terminal.mode(Mode::BRACKETED_PASTE)?,
                    &mut out,
                )?;
                out.truncate(n);
            }
            Input::Text(text) => out.extend(text.as_bytes()),
            Input::Key {
                name,
                ctrl,
                shift,
                alt,
            } => {
                use key::{Key::*, Mods};
                let mut event = key::Event::new()?;
                let code = match name.as_str() {
                    "enter" | "return" => Enter,
                    "escape" => Escape,
                    "space" => Space,
                    "tab" => Tab,
                    "backspace" => Backspace,
                    "delete" => Delete,
                    "insert" => Insert,
                    "up" => ArrowUp,
                    "down" => ArrowDown,
                    "left" => ArrowLeft,
                    "right" => ArrowRight,
                    "pageup" => PageUp,
                    "pagedown" => PageDown,
                    "home" => Home,
                    "end" => End,
                    "f1" => F1,
                    "f2" => F2,
                    "f3" => F3,
                    "f4" => F4,
                    "f5" => F5,
                    "f6" => F6,
                    "f7" => F7,
                    "f8" => F8,
                    "f9" => F9,
                    "f10" => F10,
                    "f11" => F11,
                    "f12" => F12,
                    "[" => BracketLeft,
                    "]" => BracketRight,
                    "\\" => Backslash,
                    "-" => Minus,
                    "/" => Slash,
                    _ if name.len() == 1 && name.as_bytes()[0].is_ascii_lowercase() => [
                        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y,
                        Z,
                    ][(name.as_bytes()[0] - b'a') as usize],
                    _ => Unidentified,
                };
                let mut mods = Mods::empty();
                mods.set(Mods::CTRL, ctrl);
                mods.set(Mods::ALT, alt);
                mods.set(Mods::SHIFT, shift);
                event
                    .set_action(key::Action::Press)
                    .set_key(code)
                    .set_mods(mods);
                if name.chars().count() == 1 || code == Space {
                    let ch = if code == Space {
                        ' '
                    } else {
                        name.chars().next().unwrap()
                    };
                    event
                        .set_unshifted_codepoint(ch)
                        .set_utf8(Some(ch.to_string()));
                }
                self.keyboard
                    .set_options_from_terminal(&self.terminal)
                    .set_alt_esc_prefix(true)
                    .encode_to_vec(&event, &mut out)?;
            }
        }
        if self.scroll_on_input && !out.is_empty() {
            self.terminal.scroll_viewport(ScrollViewport::Bottom);
        }
        Ok(out)
    }

    pub fn frame(&mut self) -> Result<Frame> {
        let view = self.state.update(&self.terminal)?;
        let mut frame = Frame {
            mouse: self.terminal.is_mouse_tracking()?,
            alternate: self.terminal.active_screen()? == Screen::Alternate,
            scrolled: !self.terminal.is_viewport_active()?,
            ..Default::default()
        };
        if view.cursor_visible()? {
            frame.cursor = view
                .cursor_viewport()?
                .map(|p| (p.x as usize, p.y as usize));
        }
        let mut rows = self.rows.update(&view)?;
        let mut text = String::new();
        let mut grapheme = String::new();
        while let Some(row) = rows.next() {
            let mut line = Row {
                wrapped: row.raw_row()?.is_wrapped()?,
                ..Default::default()
            };
            let mut cells = self.cells.update(row)?;
            text.clear();
            let mut x = 0;
            while let Some(cell) = cells.next() {
                let wide = cell.raw_cell()?.wide()?;
                if wide == CellWide::SpacerTail {
                    continue;
                }
                let width = if wide == CellWide::Wide { 2 } else { 1 };
                let style = cell.style()?;
                grapheme.clear();
                if !style.invisible {
                    cell.graphemes_utf8(&mut grapheme)?;
                }
                if grapheme.is_empty() {
                    grapheme.push(' ');
                }
                let mut fg = cell.fg_color()?.map_or(FG, color);
                let mut bg = cell.bg_color()?.map_or(BG, color);
                if style.inverse {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if style.faint {
                    fg = ((fg & 0xfefefe) >> 1) + ((bg & 0xfefefe) >> 1);
                }
                let underline = style.underline != Underline::None;
                text.push_str(&grapheme);
                // Anchor CJK and combined glyphs to Ghostty cell positions, not font fallback widths.
                if let Some(s) = line.spans.last_mut().filter(|s| {
                    s.text.is_ascii()
                        && grapheme.is_ascii()
                        && s.fg == fg
                        && s.bg == bg
                        && s.bold == style.bold
                        && s.italic == style.italic
                        && s.underline == underline
                }) {
                    s.text.push_str(&grapheme);
                    s.width += width;
                } else {
                    line.spans.push(Span {
                        x,
                        width,
                        text: grapheme.clone(),
                        fg,
                        bg,
                        bold: style.bold,
                        italic: style.italic,
                        underline,
                    });
                }
                x += width;
            }
            if sensitive(&text) {
                mask(&mut line);
            }
            frame.rows.push(line);
        }
        // A token can span visual lines. Never expose the continuation in copy or paint.
        let mut begin = 0;
        while begin < frame.rows.len() {
            let mut end = begin;
            while frame.rows[end].wrapped && end + 1 < frame.rows.len() {
                end += 1;
            }
            if end > begin {
                let joined: String = frame.rows[begin..=end]
                    .iter()
                    .flat_map(|row| row.spans.iter().map(|s| s.text.as_str()))
                    .collect();
                if sensitive(&joined) || joined.contains("[REDACTED]") {
                    for row in &mut frame.rows[begin..=end] {
                        mask(row);
                    }
                }
            }
            begin = end + 1;
        }
        view.clean()?;
        Ok(frame)
    }
}

fn mask(line: &mut Row) {
    line.spans = vec![Span {
        text: "[REDACTED]".to_string(),
        width: 10,
        fg: 0xfbbf24,
        bg: BG,
        ..Default::default()
    }];
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_vt_handles_color_cjk_queries_and_selection() -> Result<()> {
        let mut vt = Vt::new(40, 8, &TerminalSettings::default(), CellSize::default())?;
        let reply = vt.feed("\x1b[31m中文abc\x1b[0m\x1b[6n".as_bytes());
        assert_eq!(reply, b"\x1b[1;8R");
        let f = vt.frame()?;
        assert_eq!(f.copy((0, 0), (0, 6)), "中文abc");
        assert_eq!(f.cursor, Some((7, 0)));
        assert_eq!(f.rows[0].spans[0].fg, 0xf87171);
        vt.feed(b"\x1b[?1049h\x1b[?25l");
        let f = vt.frame()?;
        assert!(f.alternate && f.cursor.is_none());
        vt.feed(b"\x1b[?1049l");
        assert_eq!(vt.frame()?.copy((0, 4), (0, 6)), "abc");
        Ok(())
    }
    #[test]
    fn pixel_queries_mouse_tracking_and_resize_share_the_grid() -> Result<()> {
        let mut vt = Vt::new(40, 8, &TerminalSettings::default(), CellSize::default())?;
        assert_eq!(vt.feed(b"\x1b[16t"), b"\x1b[6;20;8t");
        let cell = CellSize {
            width: 12,
            height: 30,
        };
        vt.resize(40, 8, cell)?;
        assert_eq!(
            vt.feed(b"\x1b[16t\x1b[14t"),
            b"\x1b[6;30;12t\x1b[4;240;480t"
        );
        vt.feed(b"\x1b[?1000h\x1b[?1006h");
        let event = || Input::Mouse(mouse::Action::Press, mouse::Button::Left, 3, 2);
        assert_eq!(vt.input(event())?, b"\x1b[<0;4;3M");
        vt.feed(b"\x1b[?1016h");
        assert_eq!(vt.input(event())?, b"\x1b[<0;42;75M");
        Ok(())
    }

    #[test]
    fn scrollback_and_scroll_on_input_are_independent() -> Result<()> {
        let mut prefs = TerminalSettings {
            scrollback_mb: 2,
            scroll_on_input: false,
            ..Default::default()
        };
        let mut vt = Vt::new(20, 3, &prefs, CellSize::default())?;
        assert_eq!(vt.terminal.scrollback_max_bytes()?, Some(2_000_000));
        let content = b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n";
        vt.feed(content);
        vt.input(Input::Scroll(-2))?;
        assert!(vt.frame()?.scrolled);
        assert_eq!(vt.input(Input::Text("x".into()))?, b"x");
        assert!(vt.frame()?.scrolled);
        vt.set_scroll_on_input(true);
        vt.input(Input::Paste("x".into()))?;
        assert!(!vt.frame()?.scrolled);

        prefs.scrollback_mb = 0;
        let mut fresh = Vt::new(20, 3, &prefs, CellSize::default())?;
        fresh.feed(content);
        fresh.input(Input::Scroll(-2))?;
        assert!(!fresh.frame()?.scrolled);
        assert_eq!(vt.terminal.scrollback_max_bytes()?, Some(2_000_000));
        Ok(())
    }

    #[test]
    fn respects_application_modes_and_ctrl_c() -> Result<()> {
        let mut vt = Vt::new(60, 12, &TerminalSettings::default(), CellSize::default())?;
        let key = |name: &str, ctrl| Input::Key {
            name: name.into(),
            ctrl,
            shift: false,
            alt: false,
        };
        assert_eq!(vt.input(key("c", true))?, b"\x03");
        assert_eq!(vt.input(key("enter", false))?, b"\r");
        vt.feed(b"\x1b[?1h\x1b[?2004h");
        assert_eq!(vt.input(key("up", false))?, b"\x1bOA");
        assert_eq!(
            vt.input(Input::Paste("line".into()))?,
            b"\x1b[200~line\x1b[201~"
        );
        Ok(())
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    #[test]
    fn scrollback_survives_switch_and_resize() -> Result<()> {
        let mut vt = Vt::new(25, 4, &TerminalSettings::default(), CellSize::default())?;
        for i in 1..=9 {
            vt.feed(format!("line {i}\r\n").as_bytes());
        }
        assert!(!vt.frame()?.scrolled);
        vt.input(Input::Scroll(-4))?;
        let before = vt.frame()?;
        assert!(before.scrolled);
        assert!(before.copy((0, 0), (3, 23)).contains("line 4"));
        vt.input(Input::Scroll(1_000_000))?;
        vt.resize(52, 10, CellSize::default())?;
        let after = vt.frame()?;
        assert!(!after.scrolled);
        assert!(after.copy((0, 0), (9, 51)).contains("line 9"));
        Ok(())
    }
    #[test]
    fn wrapped_credentials_do_not_reach_copy_buffer() -> Result<()> {
        let mut vt = Vt::new(18, 6, &TerminalSettings::default(), CellSize::default())?;
        vt.feed(b"API_KEY=sk-live-fictive01234567890\r\npublic");
        let text = vt.frame()?.copy((0, 0), (5, 17));
        assert!(!text.contains("fictive") && !text.contains("456789"));
        assert!(text.contains("[REDACTED]") && text.contains("public"));
        Ok(())
    }
}
