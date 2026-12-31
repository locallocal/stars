//! Single-line fields share the workspace IME. Keep only selection and
//! viewport state here, so changing the environment never commits a stale copy.
use super::*;
use std::{cell::RefCell, ops::Range};

pub(super) fn fields(draft: &Draft) -> &'static [Edit] {
    use Edit::*;
    match draft.kind {
        Kind::Docker | Kind::Cloud => &[Name, Target],
        Kind::Ssh => &[Name, Target, Directory],
        Kind::Starsd if reconnect(draft.kind, &draft.session) => &[Name, Target, Session],
        Kind::Starsd => &[Name, Target, Session, Directory],
    }
}

impl Edit {
    pub(super) fn text(self, draft: &Draft) -> &str {
        match self {
            Self::Name => &draft.name,
            Self::Target => &draft.target,
            Self::Session => &draft.session,
            Self::Directory => &draft.directory,
        }
    }
}

#[derive(Default)]
pub(super) struct HostInput {
    field: Option<Edit>,
    // Both offsets are UTF-8 byte boundaries in the active draft field.
    anchor: usize,
    head: usize,
    viewport: Rc<Viewport>,
}

#[derive(Default)]
struct Viewport {
    offset: Cell<Pixels>,
    caret: Cell<Bounds<Pixels>>,
    reveal: Cell<bool>,
}

impl Viewport {
    fn paint_selection(
        &self,
        line: &ShapedLine,
        height: Pixels,
        bounds: Bounds<Pixels>,
        head: usize,
        selection: Range<usize>,
        window: &mut Window,
    ) -> Pixels {
        let x = line.x_for_index(head);
        let width = (bounds.size.width - px(2.)).max(px(0.));
        // Keep the cursor in view without shifting long paths on every arrow press.
        let offset = self
            .offset
            .get()
            .clamp(x - width, x)
            .clamp(px(0.), (line.width - width).max(px(0.)));
        self.offset.set(offset);
        let left = bounds.left() - offset;
        let top = bounds.center().y - height / 2.;
        let caret = Bounds::new(point(left + x, top), size(px(1.5), height));
        self.caret.set(caret);
        if selection.is_empty() {
            window.paint_quad(fill(caret, rgb(NAV_ACCENT)));
        } else {
            let from = line.x_for_index(selection.start);
            let to = line.x_for_index(selection.end);
            window.paint_quad(fill(
                Bounds::new(
                    point(left + from.min(to), top),
                    size((to - from).abs(), height),
                ),
                gpui::rgb(themes::source().selection),
            ));
        }
        left
    }
}

impl HostInput {
    pub(super) fn focused(&self) -> Option<Edit> {
        self.field
    }

    pub(super) fn blur(&mut self) {
        *self = Self::default();
    }

    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn move_to(&mut self, byte: usize, extend: bool) {
        self.head = byte;
        if !extend {
            self.anchor = byte;
        }
    }
}

impl Workspace {
    pub(in crate::ui) fn host_editor_active(&self) -> bool {
        self.deck == Some(Deck::Hosts)
            && !self.obs.visible
            && self.dialog.active.is_none()
            && self.hosts.pending.is_none()
            && self.hosts.draft.is_some()
    }

    pub(in crate::ui) fn host_caret(&self) -> Option<Bounds<Pixels>> {
        let input = &self.hosts.input;
        input.focused().map(|_| input.viewport.caret.get())
    }

    pub(super) fn host_edit(&mut self, field: Edit) {
        let Some(draft) = &self.hosts.draft else {
            return;
        };
        if !fields(draft).contains(&field) {
            return;
        }
        self.hosts.picker = None;
        self.marked.clear();
        let input = &mut self.hosts.input;
        if input.field != Some(field) {
            input.blur();
            input.field = Some(field);
            input.move_to(field.text(draft).len(), false);
        }
        input.viewport.reveal.set(true);
    }

    pub(in crate::ui) fn host_text(&mut self, text: &str) {
        let state = &mut self.hosts;
        let (Some(draft), Some(field)) = (&mut state.draft, state.input.field) else {
            return;
        };
        if state.picker.is_some() || !fields(draft).contains(&field) {
            return;
        }
        let value = match field {
            Edit::Name => &mut draft.name,
            Edit::Target => &mut draft.target,
            Edit::Session => &mut draft.session,
            Edit::Directory => &mut draft.directory,
        };
        let range = state.input.range();
        if text.len() + value.len() - range.len() > 128 * 1024 {
            state.notice = Some(("输入内容超过 128 KiB".ui_text().to_string(), RED));
            return;
        }
        // Preserve token boundaries in a pasted multiline JSON argument list.
        let text = text.replace(char::is_control, " ");
        let end = range.start + text.len();
        value.replace_range(range, &text);
        state.input.move_to(end, false);
        state.input.viewport.reveal.set(true);
        state.invalid = None;
        state.notice = None;
    }

    pub(in crate::ui) fn host_input_key(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        if self.host_picker_key(k, cx) {
            return true;
        }
        let Some(draft) = &self.hosts.draft else {
            return false;
        };
        let input = &mut self.hosts.input;
        let key = k.key.as_str();
        let m = k.modifiers;
        if key == "tab" || (key == "enter" && input.field.is_some()) {
            let order = fields(draft);
            let i = order.iter().position(|field| Some(*field) == input.field);
            let next = if m.shift {
                (i.unwrap_or(0) + order.len() - 1) % order.len()
            } else {
                i.map_or(0, |i| i + 1)
            };
            if next == order.len() && key == "enter" {
                input.blur();
            } else {
                self.host_edit(order[next % order.len()]);
            }
            return true;
        }
        let Some(field) = input.field else {
            return false;
        };
        // Do not consume a printable AltGr combination as a Ctrl shortcut.
        if m.control && m.alt && k.key_char.is_some() {
            return false;
        }
        let cmd = m.secondary();
        let value = field.text(draft);
        let range = input.range();
        let prev = value.floor_char_boundary(input.head.saturating_sub(1));
        let next = value.ceil_char_boundary(input.head + 1);
        input.viewport.reveal.set(true);
        match key {
            "escape" => input.blur(),
            "home" => input.move_to(0, m.shift),
            "end" => input.move_to(value.len(), m.shift),
            "left" | "right" => {
                let to = match (key, cmd, !range.is_empty() && !m.shift) {
                    ("left", true, _) => 0,
                    ("right", true, _) => value.len(),
                    ("left", _, true) => range.start,
                    (_, _, true) => range.end,
                    ("left", ..) => prev,
                    _ => next,
                };
                input.move_to(to, m.shift);
            }
            "a" if cmd => {
                input.anchor = 0;
                input.head = value.len();
            }
            "v" if cmd => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.host_text(&text);
                }
            }
            "c" | "x" if cmd => {
                if !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(value[range].to_owned()));
                    if key == "x" {
                        self.host_text("");
                    }
                }
            }
            "backspace" | "delete" => {
                if range.is_empty() {
                    input.anchor = match (key, cmd) {
                        ("backspace", true) => 0,
                        ("backspace", false) => prev,
                        (_, true) => value.len(),
                        _ => next,
                    };
                }
                self.host_text("");
            }
            _ => return false,
        }
        true
    }

    pub(super) fn host_text_input(
        &self,
        field: Edit,
        hint: &'static str,
        cx: &Cx,
    ) -> Stateful<Div> {
        let input = &self.hosts.input;
        let focused = input.field == Some(field) && self.host_editor_active();
        let mut value = self
            .hosts
            .draft
            .as_ref()
            .map_or("", |d| field.text(d))
            .to_owned();
        let mut selection = input.range();
        let mut head = input.head;
        if focused && !self.marked.is_empty() {
            value.replace_range(selection.clone(), &self.marked);
            head = selection.start + self.marked.len();
            selection.end = head;
        }
        let role = if value.is_empty() || field == Edit::Name {
            Role::Body
        } else {
            Role::Code
        };
        let (text, color) = if value.is_empty() {
            (hint.ui_text(), MUTED)
        } else {
            (SharedString::from(value), MAIN)
        };
        let viewport = input.viewport.clone();
        let reveal = focused && viewport.reveal.replace(false);
        let scroll = self.hosts.form_scroll.clone();
        let hit = Rc::new(RefCell::new(None::<(ShapedLine, Pixels)>));
        let painted = hit.clone();
        let index = move |x: Pixels| {
            hit.borrow()
                .as_ref()
                .map_or(0, |(line, left)| line.closest_index_for_x(x - *left))
        };
        let drag_index = index.clone();

        div()
            .id(("host-text", field as usize))
            .debug_selector(move || format!("host-text-{field:?}"))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .cursor_text()
            .typography(role)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                    w.focus.focus(win);
                    w.host_edit(field);
                    if let Some(draft) = &w.hosts.draft {
                        let value = field.text(draft);
                        let input = &mut w.hosts.input;
                        if e.click_count > 1 {
                            input.anchor = 0;
                            input.head = value.len();
                        } else {
                            input.move_to(
                                value.floor_char_boundary(index(e.position.x)),
                                e.modifiers.shift,
                            );
                        }
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .when(focused, |d| {
                d.on_mouse_down_out(cx.listener(|w, _, _, cx| {
                    w.hosts.input.blur();
                    w.marked.clear();
                    cx.notify();
                }))
                .on_mouse_move(cx.listener(
                    move |w, e: &MouseMoveEvent, _, cx| {
                        if e.dragging()
                            && let Some(draft) = &w.hosts.draft
                        {
                            let at = field
                                .text(draft)
                                .floor_char_boundary(drag_index(e.position.x));
                            w.hosts.input.move_to(at, true);
                            cx.notify();
                        }
                    },
                ))
            })
            .child(
                canvas(
                    move |bounds, win, _| {
                        if reveal {
                            reveal_field(&scroll, bounds, win);
                        }
                    },
                    move |bounds, _, win, cx| {
                        let run = TextRun {
                            len: text.len(),
                            font: win.text_style().font(),
                            color: rgb(color).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = win
                            .text_system()
                            .shape_line(text, role.size(), &[run], None);
                        let height = role.line_height();
                        let left = if focused {
                            viewport.paint_selection(&line, height, bounds, head, selection, win)
                        } else {
                            bounds.left()
                        };
                        let origin = point(left, bounds.center().y - height / 2.);
                        let _ = line.paint(origin, height, win, cx);
                        painted.replace(Some((line, origin.x)));
                    },
                )
                .size_full(),
            )
    }
}

fn reveal_field(scroll: &ScrollHandle, field: Bounds<Pixels>, window: &mut Window) {
    let bounds = scroll.bounds();
    let padding = px(36.);
    let delta = (bounds.top() + padding - field.top()).max(px(0.))
        + (bounds.bottom() - padding - field.bottom()).min(px(0.));
    let offset = scroll.offset();
    let y = (offset.y + delta).clamp(-scroll.max_offset().height, px(0.));
    if y != offset.y {
        scroll.set_offset(point(offset.x, y));
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Action, Cmd, Edit};
    use crate::ui::tests::{act, fixture};
    use gpui::{ClipboardItem, EntityInputHandler, Modifiers, TestAppContext, point, px, size};

    #[gpui::test]
    fn ime_composition_replaces_the_selection_only_on_commit(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        act(&view, cx, Act::Hosts(Action::Select(None)));
        act(&view, cx, Act::Hosts(Action::New));
        act(&view, cx, Act::Hosts(Action::Edit(Edit::Name)));
        cx.simulate_input("开发站");
        cx.simulate_keystrokes("shift-left");
        cx.update(|win, app| {
            view.update(app, |w, cx| {
                w.replace_and_mark_text_in_range(None, "ji", None, win, cx);
                assert_eq!(w.hosts.draft.as_ref().unwrap().name, "开发站");
            });
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("host-text-Name").unwrap();
        let caret = view.read_with(cx, |w, _| w.host_caret().unwrap());
        assert!(bounds.contains(&caret.center()));
        cx.update(|win, app| {
            view.update(app, |w, cx| {
                w.replace_text_in_range(None, "机", win, cx);
                assert_eq!(w.hosts.draft.as_ref().unwrap().name, "开发机");
            });
        });
        assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Input(..))));
    }

    #[gpui::test]
    fn long_path_scrolls_to_caret_and_click_repositions_it(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(760.), px(560.)));
        act(&view, cx, Act::Hosts(Action::Select(None)));
        act(&view, cx, Act::Hosts(Action::New));
        act(&view, cx, Act::Hosts(Action::Edit(Edit::Directory)));
        let path = "/project".repeat(50);
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        cx.simulate_keystrokes("secondary-v");
        view.read_with(cx, |w, _| {
            let at = w.host_caret().unwrap().center();
            assert!(w.hosts.form_scroll.bounds().contains(&at));
            assert!(w.hosts.input.viewport.offset.get() > px(0.));
        });
        cx.simulate_keystrokes("home right right");
        let bounds = cx.debug_bounds("host-text-Directory").unwrap();
        cx.simulate_click(
            point(bounds.left() + px(1.), bounds.center().y),
            Modifiers::none(),
        );
        cx.simulate_input("x");
        let value = view.read_with(cx, |w, _| w.hosts.draft.as_ref().unwrap().directory.clone());
        assert_eq!(value, format!("x{path}"));
    }
}
