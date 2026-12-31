use super::chat::Action as Chat;
use super::*;
use ghostty_vt::mouse::{Action as Pointer, Button};
use std::ops::Range;
const CW: f32 = 8.;
const LH: f32 = 20.;
fn cell(x: usize, y: usize) -> Point<Pixels> {
    point(px(x as f32 * CW), px(y as f32 * LH))
}

impl Workspace {
    pub(super) fn input(&mut self, event: Input) {
        if let Some(id) = self.current
            && self.active().is_some_and(|s| s.pid.is_some())
        {
            self.select = None;
            self.send(Cmd::Input(id, event));
        }
    }
    fn typed(&mut self, text: &str) {
        if matches!(self.dialog, Some(Dialog::Field(..))) {
            self.form.insert(text);
            self.form_scroll.scroll_to_bottom();
        } else if matches!(self.dialog, Some(Dialog::Note)) {
            let count = 2000usize.saturating_sub(self.note_ui.draft.chars().count());
            self.note_ui.draft.extend(
                text.chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(count),
            )
        } else if matches!(
            self.dialog,
            Some(
                Dialog::Create
                    | Dialog::Jump
                    | Dialog::Address
                    | Dialog::AddProfile
                    | Dialog::Budget(_)
            )
        ) {
            let remaining = 4096usize.saturating_sub(self.query.chars().count());
            self.query
                .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
            self.index = 0;
        } else if self.obs.visible || self.deck.is_some() {
            // Dashboard shortcuts are handled in key(), never forward text to a hidden PTY.
        } else if self.composing() {
            if let Some(id) = self.current {
                let f = self.feeds.entry(id).or_default();
                if !f.editor.all && f.editor.text.len() + text.len() > 131072 || text.len() > 131072
                {
                    self.error = Some("输入内容超过 128 KiB".into());
                    return;
                }
                f.editor.insert(text);
                f.input_scroll.scroll_to_bottom();
                f.symbols.clear();
                if let Some(q) = f
                    .editor
                    .mention()
                    .filter(|v| v.starts_with('#'))
                    .map(str::to_owned)
                    && let Some(p) = self.project.clone()
                {
                    self.send(Cmd::Symbols(p, q, id));
                }
            }
        } else if self.dialog.is_none() && self.preview.is_none() && !text.is_empty() {
            self.input(Input::Text(text.into()));
        }
    }
    pub(super) fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        let k = &event.keystroke;
        let key = k.key.as_str();
        let m = k.modifiers;
        let cmd = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if !self.marked.is_empty() && !cmd {
            return;
        }
        if self.dialog.is_some() {
            if matches!(self.dialog, Some(Dialog::Field(..))) && self.form.edit(key, cmd) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            match key {
                "escape" => self.apply(Act::Dismiss, window, cx),
                "enter"
                    if m.shift && matches!(self.dialog, Some(Dialog::Note | Dialog::Field(..))) =>
                {
                    self.typed("\n")
                }
                "enter" => self.apply(Act::Submit, window, cx),
                "left" | "up" | "down" | "right" if matches!(self.dialog, Some(Dialog::Quick)) => {
                    self.index =
                        (self.index + if matches!(key, "left" | "up") { 9 } else { 1 }) % 10
                }
                digit
                    if matches!(self.dialog, Some(Dialog::Quick))
                        && digit.len() == 1
                        && digit.as_bytes()[0].is_ascii_digit() =>
                {
                    self.index = (digit.parse::<usize>().unwrap() + 9) % 10;
                    self.apply(Act::Submit, window, cx)
                }
                "c" | "x" if cmd && matches!(self.dialog, Some(Dialog::Field(..))) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.form.text.clone()));
                    if key == "x" && self.form.all {
                        self.form = Default::default();
                    }
                }
                "backspace" if matches!(self.dialog, Some(Dialog::Note)) => {
                    self.note_ui.draft.pop();
                }
                "backspace" if cmd => {
                    self.query.clear();
                    self.index = 0;
                }
                "tab" if matches!(self.dialog, Some(Dialog::Jump)) => {
                    self.apply(Act::JumpFilter, window, cx)
                }
                "down" | "up" if matches!(self.dialog, Some(Dialog::Jump)) => {
                    let n = self.results().len().max(1);
                    self.index = (self.index + if key == "up" { n - 1 } else { 1 }) % n;
                }
                "backspace" => {
                    self.query.pop();
                    self.index = 0;
                }
                "v" if cmd => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.typed(&t);
                    }
                }
                "u" if m.control => self.query.clear(),
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.panes.parent.is_some() && cmd && key == "w" {
            self.pane_action(panes::Action::Dock, window, cx);
            cx.stop_propagation();
            return;
        }
        if self.panes.parent.is_some() && cmd && !matches!(key, "v" | "c") {
            return;
        }
        if self.deck.is_some() {
            match key {
                "escape" | "m" if key == "escape" || cmd => self.apply(Act::Deck(None), window, cx),
                "k" if cmd => self.apply(Act::Modal(Dialog::Jump), window, cx),
                "." if cmd => self.apply(Act::Cycle, window, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if self.obs.visible {
            self.obs_key(key, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let action = if cmd {
            match key {
                "j" | "J" if m.shift => Some(Act::Chat(Chat::Toggle)),
                "h" | "H" if m.shift => Some(Act::Modal(Dialog::Branch("handoff"))),
                "r" | "R" if m.shift => Some(Act::Modal(Dialog::Branch("review"))),
                "o" | "O" if m.shift => Some(Act::Dashboard),
                "o" => Some(Act::Open),
                "m" => Some(Act::Deck(Some(Deck::Runs))),
                "d" | "D" if m.shift => Some(Act::Pane(panes::Action::Split(m.alt))),
                "w" | "W" if m.shift => Some(Act::Pane(panes::Action::Detach)),
                "w" if self.panes.multi() => Some(Act::Pane(panes::Action::Close)),
                "d" => Some(Act::ToggleDrawer),
                "\\" => Some(Act::ToggleSide),
                "n" => Some(Act::New),
                "t" => Some(Act::Start("shell")),
                "." => Some(Act::Cycle),
                "w" if self.preview.is_some() => Some(Act::Back),
                "w" => Some(Act::Close(self.current)),
                "k" => Some(Act::Modal(Dialog::Jump)),
                "c" if self.select.is_some() || self.preview.is_some() => Some(Act::Copy),
                "r" if m.platform => Some(Act::Refresh),
                _ => None,
            }
        } else if key == "space" && m.alt {
            Some(Act::Modal(Dialog::Quick))
        } else if key == "escape" && self.preview.is_some() {
            Some(Act::Back)
        } else if key == "escape" && self.error.is_some() {
            Some(Act::Acknowledge)
        } else if m.control && key == "c" && self.select.is_some() {
            Some(Act::Copy)
        } else {
            None
        };
        if let Some(a) = action {
            cx.stop_propagation();
            self.apply(a, window, cx);
            return;
        }
        if self.preview.is_some() {
            return;
        }
        if self.composing()
            && let Some(id) = self.current
        {
            match key {
                "enter" if m.shift => self.typed("\n"),
                "enter" => self.apply(Act::Chat(Chat::Send), window, cx),
                "v" if cmd => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.typed(&t)
                    }
                }
                "c" | "x" if cmd => {
                    let f = self.feeds.entry(id).or_default();
                    cx.write_to_clipboard(ClipboardItem::new_string(crate::telemetry::redact(
                        &f.editor.text,
                    )));
                    if key == "x" && f.editor.all {
                        f.editor = Default::default();
                    }
                }
                "tab" => {
                    if let Some(first) = self.suggestions().into_iter().next() {
                        self.apply(Act::Chat(Chat::Pick(first)), window, cx)
                    }
                }
                "escape" => self.input(Input::Key {
                    name: "escape".into(),
                    ctrl: false,
                    alt: false,
                    shift: false,
                }),
                "c" if m.control => self.apply(Act::Chat(Chat::Interrupt), window, cx),
                _ => {
                    if !self.feeds.entry(id).or_default().editor.edit(key, cmd) {
                        return;
                    }
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if cmd && key == "v" {
            if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text())
                && let Some(id) = self.current
            {
                if !ghostty_vt::paste::is_safe(&t) || t.contains('\r') {
                    self.dialog = Some(Dialog::Paste(id, t));
                } else {
                    self.input(Input::Paste(t));
                }
            }
        } else if m.platform {
            return;
        } else if self.active().is_some_and(|s| s.exit.is_some()) && key == "enter" {
            if let Some(id) = self.current {
                self.activate(id);
            }
        } else if m.shift && matches!(key, "pageup" | "pagedown") {
            let amount = self.last_size.get().1 as isize;
            self.input(Input::Scroll(if key == "pageup" {
                -amount
            } else {
                amount
            }));
        } else if m.control
            || m.alt
            || matches!(
                key,
                "escape"
                    | "enter"
                    | "backspace"
                    | "delete"
                    | "tab"
                    | "left"
                    | "right"
                    | "up"
                    | "down"
                    | "home"
                    | "end"
                    | "insert"
                    | "pageup"
                    | "pagedown"
            )
            || (key.starts_with('f') && key[1..].parse::<u8>().is_ok())
        {
            self.input(Input::Key {
                name: key.into(),
                ctrl: m.control,
                alt: m.alt,
                shift: m.shift,
            });
        } else {
            return;
        } // Printable text is delivered by the platform IME.
        cx.stop_propagation();
        cx.notify();
    }

    fn position(&self, p: Point<Pixels>) -> Position {
        let offset = p - self.terminal_bounds.get().origin;
        let (cols, rows) = self.last_size.get();
        (
            ((f32::from(offset.y) / LH) as usize).min(rows.saturating_sub(1) as usize),
            ((f32::from(offset.x) / CW) as usize).min(cols.saturating_sub(1) as usize),
        )
    }
    fn canvas_for(&self, id: i64, active: bool) -> impl IntoElement + use<> {
        let frame = if active {
            self.frame.clone()
        } else {
            self.frames.get(&id).cloned().unwrap_or_default()
        };
        let bounds = self.terminal_bounds.clone();
        let last = if active {
            self.last_size.clone()
        } else {
            self.panes.size_for(id)
        };
        let tx = self.tx.clone();
        let selection = if active {
            self.select.map(|(a, b)| (a.min(b), a.max(b)))
        } else {
            None
        };
        let marked = if active {
            self.marked.clone()
        } else {
            String::new()
        };
        let live = active && self.active().is_some_and(|s| s.pid.is_some());
        let measure = active || !self.panes.windows.contains_key(&id);
        let term_font = self.term_font.clone();
        canvas(
            |_, _, _| (),
            move |area, _, window, cx| {
                if active {
                    bounds.set(area);
                }
                let cols = (f32::from(area.size.width) / CW) as u16;
                let rows = (f32::from(area.size.height) / LH) as u16;
                if measure
                    && last.get() != (cols, rows)
                    && tx.try_send(Cmd::Size(id, cols, rows)).is_ok()
                {
                    last.set((cols, rows));
                }
                let rect = |x, y, w| {
                    Bounds::new(area.origin + cell(x, y), size(px(w as f32 * CW), px(LH)))
                };
                for (y, row) in frame.rows.iter().enumerate() {
                    for span in &row.spans {
                        if span.bg != CODE {
                            window
                                .paint_quad(fill(rect(span.x, y, span.width), gpui::rgb(span.bg)));
                        }
                    }
                    if let Some(((a, b), (c, d))) = selection
                        && y >= a
                        && y <= c
                    {
                        let x = if y == a { b } else { 0 };
                        let end = if y == c { d + 1 } else { cols as usize };
                        window
                            .paint_quad(fill(rect(x, y, end.saturating_sub(x)), rgba(0x5296eb65)));
                    }
                    for span in &row.spans {
                        let text = span.text.trim_end_matches(' ');
                        if text.is_empty() {
                            continue;
                        }
                        let mut face = font(term_font.clone());
                        if span.bold {
                            face.weight = FontWeight::BOLD;
                        }
                        if span.italic {
                            face.style = FontStyle::Italic;
                        }
                        let run = TextRun {
                            len: text.len(),
                            font: face,
                            color: gpui::rgb(crate::extensions::themes::terminal(span.fg, span.bg))
                                .into(),
                            background_color: None,
                            underline: span.underline.then(|| UnderlineStyle {
                                color: None,
                                thickness: px(1.),
                                wavy: false,
                            }),
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            text.to_owned().into(),
                            px(13.),
                            &[run],
                            Some(px(CW)),
                        );
                        let _ = line.paint(area.origin + cell(span.x, y), px(LH), window, cx);
                    }
                }
                if live && let Some((x, y)) = frame.cursor {
                    let origin = area.origin + cell(x, y);
                    window.paint_quad(fill(Bounds::new(origin, size(px(2.), px(18.))), rgb(GOLD)));
                    if !marked.is_empty() {
                        let run = TextRun {
                            len: marked.len(),
                            font: font(term_font.clone()),
                            color: rgb(GOLD).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line =
                            window
                                .text_system()
                                .shape_line(marked.into(), px(13.), &[run], None);
                        window.paint_quad(fill(
                            Bounds::new(origin, size(line.width, px(20.))),
                            rgb(RAISED),
                        ));
                        let _ = line.paint(origin, px(LH), window, cx);
                    }
                }
            },
        )
        .size_full()
    }
    pub(super) fn monitor(&self, id: i64, _cx: &Cx) -> AnyElement {
        div()
            .size_full()
            .overflow_hidden()
            .bg(rgb(CODE))
            .child(self.canvas_for(id, false))
            .into_any_element()
    }
    pub(super) fn terminal(&self, cx: &Cx) -> impl IntoElement + use<> {
        let paint = self.canvas_for(self.current.unwrap_or_default(), true);
        div()
            .id("pty")
            .size_full()
            .overflow_hidden()
            .cursor_text()
            .child(paint)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|w, e: &MouseDownEvent, _, cx| {
                    let (y, x) = w.position(e.position);
                    if w.frame.mouse && !e.modifiers.shift {
                        w.input(Input::Mouse(Pointer::Press, Button::Left, x, y));
                    } else {
                        w.selecting = true;
                        w.select = Some(((y, x), (y, x)));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    return;
                }
                let (y, x) = w.position(e.position);
                if w.selecting {
                    if let Some((_, to)) = &mut w.select {
                        *to = (y, x);
                        cx.notify();
                    }
                } else if w.frame.mouse {
                    w.input(Input::Mouse(Pointer::Motion, Button::Left, x, y));
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, e: &MouseUpEvent, _, cx| {
                    if w.selecting {
                        if w.select.is_some_and(|(a, b)| a == b) {
                            w.select = None;
                        }
                    } else if w.frame.mouse {
                        let (y, x) = w.position(e.position);
                        w.input(Input::Mouse(Pointer::Release, Button::Left, x, y));
                    }
                    w.selecting = false;
                    cx.notify();
                }),
            )
            .on_scroll_wheel(cx.listener(|w, e: &ScrollWheelEvent, _, _| {
                w.wheel -= f32::from(e.delta.pixel_delta(px(LH)).y) / LH;
                let delta = w.wheel.trunc().clamp(-50., 50.) as isize;
                w.wheel -= delta as f32;
                if delta == 0 {
                    return;
                }
                if w.frame.mouse && !e.modifiers.shift {
                    let (y, x) = w.position(e.position);
                    for _ in 0..delta.unsigned_abs() {
                        w.input(Input::Mouse(
                            Pointer::Press,
                            if delta < 0 {
                                Button::Four
                            } else {
                                Button::Five
                            },
                            x,
                            y,
                        ));
                    }
                } else if w.frame.alternate {
                    for _ in 0..delta.unsigned_abs() {
                        w.input(Input::Key {
                            name: if delta < 0 {
                                "up".into()
                            } else {
                                "down".into()
                            },
                            ctrl: false,
                            shift: false,
                            alt: false,
                        });
                    }
                } else {
                    w.input(Input::Scroll(delta));
                }
            }))
    }
}

// The IME owns composition until commit. Pre-edit text is drawn locally and
// never forwarded piecemeal to an interactive program (or copied into SQLite).
impl EntityInputHandler for Workspace {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<String> {
        let utf: Vec<_> = self.marked.encode_utf16().collect();
        let slice = utf.get(r.clone())?;
        *actual = Some(r);
        Some(String::from_utf16_lossy(slice))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<UTF16Selection> {
        let n = self.marked.encode_utf16().count();
        Some(UTF16Selection {
            range: n..n,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Cx) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Cx) {
        self.marked.clear();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Cx,
    ) {
        self.marked.clear();
        self.typed(text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        s: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Cx,
    ) {
        self.marked = s.replace(['\n', '\r'], "");
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<Bounds<Pixels>> {
        let (x, y) = self.frame.cursor.unwrap_or_default();
        let pos = if self.dialog.is_some() {
            bounds.center()
        } else if self.composing() {
            point(bounds.center().x, bounds.bottom() - px(120.))
        } else {
            self.terminal_bounds.get().origin + cell(x, y)
        };
        Some(Bounds::new(pos, size(px(CW), px(LH))))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<usize> {
        None
    }
}
