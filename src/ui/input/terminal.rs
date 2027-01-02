//! Terminal painting and pointer events share the same cell geometry as the IME.
use super::*;
use crate::terminal_settings::{CellSize, CursorShape, TerminalSettings};
use ghostty_vt::mouse::{Action as Pointer, Button};

fn terminal_font(family: SharedString) -> Font {
    // GPUI positions fixed-width glyphs by glyph index. A ligature that
    // consumes multiple ASCII cells would move every following glyph left.
    static FEATURES: std::sync::LazyLock<FontFeatures> = std::sync::LazyLock::new(|| {
        FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)]))
    });
    Font {
        features: FEATURES.clone(),
        ..font(family)
    }
}

impl CellSize {
    fn measure(family: &SharedString, prefs: &TerminalSettings, cx: &Cx) -> Self {
        let size = f32::from(prefs.font_size);
        // Preserve the original 8x20 grid with the automatic 13px font.
        if prefs.font_family.is_empty() && prefs.font_size == TerminalSettings::default().font_size
        {
            return Self::default();
        }
        let system = cx.text_system();
        let id = system.resolve_font(&terminal_font(family.clone()));
        // The picker also accepts proportional fonts. Leave enough room for
        // wide ASCII letters so neighbouring cells remain legible.
        let advance = ['0', 'M', 'W']
            .into_iter()
            .filter_map(|ch| system.advance(id, px(size), ch).ok())
            .map(|width| f32::from(width.width))
            .fold(0., f32::max);
        let width = if advance.is_finite() && advance > 0. {
            advance.round().clamp(size * 0.4, size)
        } else {
            (size * 0.615).round()
        };
        Self {
            width: width as u16,
            height: (1.5 * size).round() as u16,
        }
    }

    pub(super) fn pixels(self) -> Size<Pixels> {
        size(px(f32::from(self.width)), px(f32::from(self.height)))
    }

    pub(super) fn offset(self, x: usize, y: usize) -> Point<Pixels> {
        point(
            px(x as f32 * f32::from(self.width)),
            px(y as f32 * f32::from(self.height)),
        )
    }

    fn cursor(self, origin: Point<Pixels>, shape: CursorShape) -> Bounds<Pixels> {
        let cell = self.pixels();
        match shape {
            CursorShape::Bar => Bounds::new(origin, size(px(2.), cell.height - px(2.))),
            CursorShape::Block => Bounds::new(origin, cell),
            CursorShape::Underline => Bounds::new(
                origin + point(px(0.), cell.height - px(2.)),
                size(cell.width, px(2.)),
            ),
        }
    }
}

fn resolve_family(requested: &str, fonts: &[String]) -> SharedString {
    if !requested.is_empty() && fonts.iter().any(|name| name == requested) {
        return requested.to_owned().into();
    }
    typography::mono_family(fonts).into()
}

impl Workspace {
    pub(in crate::ui) fn terminal_preview(&self, view: Div) -> Div {
        view.font(terminal_font(self.terminal.font.clone()))
            .text_size(px(f32::from(self.settings.prefs.terminal.font_size)))
            .line_height(self.terminal.cell.pixels().height)
    }

    pub(in crate::ui) fn init_terminal_settings(&mut self, cx: &mut Cx) {
        if self.settings.prefs.terminal == TerminalSettings::default() {
            self.sync_terminal_style(cx);
        } else {
            self.apply_terminal_settings(cx);
        }
    }

    pub(in crate::ui) fn apply_terminal_settings(&mut self, cx: &mut Cx) {
        // A reset to defaults must reach the engine too.
        self.sync_terminal_style(cx);
        self.send(Cmd::TerminalSettings(
            self.settings.prefs.terminal.clone(),
            self.terminal.cell,
        ));
        cx.notify();
    }

    pub(in crate::ui) fn sync_terminal_style(&mut self, cx: &mut Cx) {
        let prefs = &self.settings.prefs.terminal;
        let font = resolve_family(&prefs.font_family, &self.settings.fonts);
        let cell = CellSize::measure(&font, prefs, cx);
        if self.terminal.cell != cell {
            self.terminal.cell = cell;
            self.terminal.last_size.set((0, 0));
            self.terminal.selection = None;
            self.terminal.selected_text = None;
            self.terminal.selecting = false;
            self.terminal.wheel = 0.;
        }
        self.terminal.font = font;
    }

    fn finish_selection(&mut self, cx: &mut Cx) {
        if let Some((a, b)) = self.terminal.selection {
            if a == b {
                self.terminal.selection = None;
            } else {
                let selected = self.terminal_frame().copy(a, b);
                if selected.is_empty() {
                    self.terminal.selection = None;
                    return;
                }
                if self.settings.prefs.terminal.copy_on_select {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected.clone()));
                }
                self.terminal.selected_text = Some(selected);
            }
        }
    }

    fn position(&self, p: Point<Pixels>) -> Position {
        let offset = p - self.terminal.bounds.get().origin;
        let (cols, rows) = self.terminal.last_size.get();
        let cell = self.terminal.cell;
        (
            ((f32::from(offset.y) / f32::from(cell.height)) as usize)
                .min(rows.saturating_sub(1) as usize),
            ((f32::from(offset.x) / f32::from(cell.width)) as usize)
                .min(cols.saturating_sub(1) as usize),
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
        let focused = active && self.dialog.active.is_none() && !self.composing();
        let marked = if focused {
            self.marked.clone()
        } else {
            String::new()
        };
        let live = focused
            && self
                .terminal_session()
                .is_some_and(|s| s.id == id && s.pid.is_some());
        // Resizing the PTY on every animation frame would reflow scrollback
        // and deliver a stream of SIGWINCH events to the running program.
        let measure = !self.layout.sliding() && (active || !self.panes.windows.contains_key(&id));
        let term_font = terminal_font(self.terminal.font.clone());
        let cell = self.terminal.cell;
        let width = f32::from(cell.width);
        let height = f32::from(cell.height);
        let font_size = px(f32::from(self.settings.prefs.terminal.font_size));
        let cursor = self.settings.prefs.terminal.cursor;
        canvas(
            |_, _, _| (),
            move |area, _, window, cx| {
                if active {
                    bounds.set(area);
                }
                let cols = (f32::from(area.size.width) / width) as u16;
                let rows = (f32::from(area.size.height) / height) as u16;
                if measure
                    && last.get() != (cols, rows)
                    && tx.try_send(Cmd::Size(id, cols, rows)).is_ok()
                {
                    last.set((cols, rows));
                }
                let rect = |x, y, w| {
                    Bounds::new(
                        area.origin + cell.offset(x, y),
                        size(px(w as f32 * width), px(height)),
                    )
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
                        let mut face = term_font.clone();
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
                            font_size,
                            &[run],
                            Some(px(width)),
                        );
                        let _ = line.paint(
                            area.origin + cell.offset(span.x, y),
                            px(height),
                            window,
                            cx,
                        );
                    }
                }
                if live && let Some((x, y)) = frame.cursor {
                    let origin = area.origin + cell.offset(x, y);
                    let mut color = caret::color();
                    if marked.is_empty() {
                        if cursor == CursorShape::Block {
                            color.a = 0.48;
                        }
                        caret::place_colored(cell.cursor(origin, cursor), color, window, cx);
                    } else {
                        let run = TextRun {
                            len: marked.len(),
                            font: term_font,
                            color: color.into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line =
                            window
                                .text_system()
                                .shape_line(marked.into(), font_size, &[run], None);
                        window.paint_quad(fill(
                            Bounds::new(origin, size(line.width, px(height))),
                            rgb(RAISED),
                        ));
                        let _ = line.paint(origin, px(height), window, cx);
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
        let paint = self.terminal_session().map(|s| self.canvas_for(s.id, true));
        div()
            .id("pty")
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor_text()
            .children(paint)
            .when(
                !self.terminal.selecting
                    && self.dialog.active.is_none()
                    && self.panes.parent.is_none(),
                |d| {
                    let Some((from, to)) = self.terminal.selection.filter(|(a, b)| a != b) else {
                        return d;
                    };
                    let (y, x) = from.max(to);
                    let bounds = self.terminal.bounds.get();
                    let cell = self.terminal.cell;
                    let rect = Bounds::new(bounds.origin + cell.offset(x, y), cell.pixels());
                    d.child(self.selection_popup(inspector::popup_point(rect, bounds), cx))
                },
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|w, e: &MouseDownEvent, _, cx| {
                    let (y, x) = w.position(e.position);
                    if w.terminal_frame().mouse && !e.modifiers.shift {
                        w.input(Input::Mouse(Pointer::Press, Button::Left, x, y));
                    } else {
                        w.terminal.selecting = true;
                        w.terminal.selected_text = None;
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
                } else if w.terminal_frame().mouse {
                    w.input(Input::Mouse(Pointer::Motion, Button::Left, x, y));
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, e: &MouseUpEvent, _, cx| {
                    if w.terminal.selecting {
                        w.finish_selection(cx);
                    } else if w.terminal_frame().mouse {
                        let (y, x) = w.position(e.position);
                        w.input(Input::Mouse(Pointer::Release, Button::Left, x, y));
                    }
                    w.terminal.selecting = false;
                    cx.notify();
                }),
            )
            .on_scroll_wheel(cx.listener(|w, e: &ScrollWheelEvent, _, _| {
                let height = f32::from(w.terminal.cell.height);
                w.terminal.wheel -= f32::from(e.delta.pixel_delta(px(height)).y) / height;
                let delta = w.terminal.wheel.trunc().clamp(-50., 50.) as isize;
                w.terminal.wheel -= delta as f32;
                if delta == 0 {
                    return;
                }
                let frame = w.terminal_frame();
                if frame.mouse && !e.modifiers.shift {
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
                } else if frame.alternate {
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

#[cfg(test)]
mod tests {
    use super::{Act, Cmd, Frame, panes, resolve_family};
    use crate::terminal_settings::{CellSize, CursorShape, TerminalSettings};
    use crate::ui::tests::{act, fixture};
    use crate::ui::typography::{MONO, Role};
    use crate::vt::{Row, Span};
    use gpui::{Bounds, ClipboardItem, EntityInputHandler, TestAppContext, point, px, size};
    use std::{collections::HashSet, sync::Arc};

    #[test]
    fn resolves_fallbacks_and_keeps_cursors_in_the_same_cell() {
        let fonts = vec!["Custom Mono".to_owned(), "JetBrains Mono".to_owned()];
        assert_eq!(resolve_family("", &fonts).as_ref(), "JetBrains Mono");
        assert_eq!(
            resolve_family("Custom Mono", &fonts).as_ref(),
            "Custom Mono"
        );
        assert_eq!(resolve_family("Unknown", &[]).as_ref(), MONO);
        let cell = CellSize {
            width: 13,
            height: 32,
        };
        let origin = cell.offset(4, 2);
        assert_eq!(origin, point(px(52.), px(64.)));
        assert_eq!(cell.cursor(origin, CursorShape::Bar).size.width, px(2.));
        assert_eq!(cell.cursor(origin, CursorShape::Block).size, cell.pixels());
        let underline = cell.cursor(origin, CursorShape::Underline);
        assert_eq!(underline.bottom(), px(96.));
        assert_eq!(underline.size, size(px(13.), px(2.)));
    }

    #[gpui::test]
    fn detached_terminal_inherits_live_preferences_without_reconfiguring_ptys(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, rx) = fixture(cx);
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                w.change_prefs(cx, |p| {
                    p.terminal.font_size = 18;
                    p.terminal.cursor = CursorShape::Block;
                    p.ui_size = 16;
                });
                w.extensions.settings.follow_system = true;
                w.extensions.settings.day_theme = Some(8);
                w.extensions.settings.night_theme = Some(0);
            })
        });
        assert_eq!(
            rx.try_iter()
                .filter(|c| matches!(c, Cmd::TerminalSettings(..)))
                .count(),
            1
        );
        act(&view, cx, Act::Pane(panes::Action::Detach));
        let child = view.read_with(cx, |w, _| w.panes.windows[&7]);
        cx.update(|_, app| {
            child
                .update(app, |w, _, _| {
                    assert_eq!(w.settings.prefs.terminal.cursor, CursorShape::Block);
                    assert_eq!(w.terminal.cell.height, 27);
                    assert!(w.extensions.settings.follow_system);
                    assert_eq!(w.extensions.settings.day_theme, Some(8));
                    assert_eq!(Role::Body.size(), px(16.));
                })
                .unwrap();
        });
        assert!(
            !rx.try_iter()
                .any(|c| matches!(c, Cmd::TerminalSettings(..)))
        );
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                w.change_prefs(cx, |p| p.terminal.font_size = 20)
            });
            child
                .update(app, |w, _, _| assert_eq!(w.terminal.cell.height, 30))
                .unwrap();
        });
        assert_eq!(
            rx.try_iter()
                .filter(|c| matches!(c, Cmd::TerminalSettings(..)))
                .count(),
            1
        );
    }

    #[gpui::test]
    fn font_resize_updates_both_panes_selection_pointer_and_ime(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                let mut other = w.library.items[0].clone();
                other.id = 8;
                other.pid = Some(557);
                w.library.items.push(other);
                cx.notify();
            });
        });
        act(&view, cx, Act::Pane(panes::Action::Split(true)));
        assert!(view.read_with(cx, |w, _| w.panes.multi() && w.library.current == Some(8)));
        assert!(
            !rx.try_iter()
                .any(|c| matches!(c, Cmd::TerminalSettings(..)))
        );
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                w.library.frames.insert(
                    8,
                    Arc::new(Frame {
                        cursor: Some((4, 1)),
                        rows: vec![Row {
                            spans: vec![Span {
                                text: "abcdef".into(),
                                width: 6,
                                ..Default::default()
                            }],
                            ..Default::default()
                        }],
                        ..Default::default()
                    }),
                );
                w.terminal.selection = Some(((0, 1), (0, 3)));
                w.settings.prefs.terminal.font_size = 24;
                w.settings.prefs.terminal.cursor = CursorShape::Underline;
                w.apply_terminal_settings(cx);
                assert!(w.terminal.selection.is_none());
            })
        });
        cx.run_until_parked();
        let cell = view.read_with(cx, |w, _| w.terminal.cell);
        assert_eq!(cell.height, 36);
        let mut resized = HashSet::new();
        let mut sent = 0;
        for cmd in rx.try_iter() {
            match cmd {
                Cmd::TerminalSettings(prefs, size) => {
                    assert_eq!(prefs.font_size, 24);
                    assert_eq!(size, cell);
                    sent += 1;
                }
                Cmd::Size(id, _, _) => {
                    resized.insert(id);
                }
                Cmd::Input(..) | Cmd::Start(..) | Cmd::Close(..) => {
                    panic!("font change affected PTY input or lifecycle")
                }
                _ => {}
            }
        }
        assert_eq!(sent, 1);
        assert_eq!(resized, HashSet::from([7, 8]));
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                let area = w.terminal.bounds.get();
                let origin = area.origin + cell.offset(4, 1);
                assert_eq!(w.position(origin + point(px(1.), px(1.))), (1, 4));
                let ime = w.bounds_for_range(0..0, area, window, cx).unwrap();
                assert_eq!(ime, Bounds::new(origin, cell.pixels()));
                cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
                w.terminal.selection = Some(((0, 3), (0, 1)));
                w.finish_selection(cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("untouched")
                );
                w.settings.prefs.terminal.copy_on_select = true;
                w.finish_selection(cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("bcd")
                );
                w.settings.prefs.terminal = TerminalSettings::default();
                w.apply_terminal_settings(cx);
                assert_eq!(w.terminal.cell, CellSize::default());
            })
        });
        assert!(rx.try_iter().any(
            |c| matches!(c, Cmd::TerminalSettings(prefs, _) if prefs == TerminalSettings::default())
        ));
    }
}
