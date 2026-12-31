//! Terminal painting and pointer events share the same cell geometry as the IME.
use super::*;
use ghostty_vt::mouse::{Action as Pointer, Button};

impl Workspace {
    fn position(&self, p: Point<Pixels>) -> Position {
        let offset = p - self.terminal.bounds.get().origin;
        let (cols, rows) = self.terminal.last_size.get();
        (
            ((f32::from(offset.y) / LH) as usize).min(rows.saturating_sub(1) as usize),
            ((f32::from(offset.x) / CW) as usize).min(cols.saturating_sub(1) as usize),
        )
    }
    fn canvas_for(&self, id: i64, active: bool) -> impl IntoElement + use<> {
        let frame = self.library.frames.get(&id).cloned().unwrap_or_default();
        let bounds = self.terminal.bounds.clone();
        let last = if active {
            self.terminal.last_size.clone()
        } else {
            self.panes.size_for(id)
        };
        let tx = self.tx.clone();
        let selection = if active {
            self.terminal.selection.map(|(a, b)| (a.min(b), a.max(b)))
        } else {
            None
        };
        let marked = if active {
            self.marked.clone()
        } else {
            String::new()
        };
        let live = active && self.library.active().is_some_and(|s| s.pid.is_some());
        let measure = active || !self.panes.windows.contains_key(&id);
        let term_font = self.terminal.font.clone();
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
    pub(in crate::ui) fn monitor(&self, id: i64, _cx: &Cx) -> AnyElement {
        div()
            .size_full()
            .overflow_hidden()
            .bg(rgb(CODE))
            .child(self.canvas_for(id, false))
            .into_any_element()
    }
    pub(in crate::ui) fn terminal(&self, cx: &Cx) -> impl IntoElement + use<> {
        let paint = self.canvas_for(self.library.current.unwrap_or_default(), true);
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
                    if w.library.frame().mouse && !e.modifiers.shift {
                        w.input(Input::Mouse(Pointer::Press, Button::Left, x, y));
                    } else {
                        w.terminal.selecting = true;
                        w.terminal.selection = Some(((y, x), (y, x)));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    return;
                }
                let (y, x) = w.position(e.position);
                if w.terminal.selecting {
                    if let Some((_, to)) = &mut w.terminal.selection {
                        *to = (y, x);
                        cx.notify();
                    }
                } else if w.library.frame().mouse {
                    w.input(Input::Mouse(Pointer::Motion, Button::Left, x, y));
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, e: &MouseUpEvent, _, cx| {
                    if w.terminal.selecting {
                        if w.terminal.selection.is_some_and(|(a, b)| a == b) {
                            w.terminal.selection = None;
                        }
                    } else if w.library.frame().mouse {
                        let (y, x) = w.position(e.position);
                        w.input(Input::Mouse(Pointer::Release, Button::Left, x, y));
                    }
                    w.terminal.selecting = false;
                    cx.notify();
                }),
            )
            .on_scroll_wheel(cx.listener(|w, e: &ScrollWheelEvent, _, _| {
                w.terminal.wheel -= f32::from(e.delta.pixel_delta(px(LH)).y) / LH;
                let delta = w.terminal.wheel.trunc().clamp(-50., 50.) as isize;
                w.terminal.wheel -= delta as f32;
                if delta == 0 {
                    return;
                }
                if w.library.frame().mouse && !e.modifiers.shift {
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
                } else if w.library.frame().alternate {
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
