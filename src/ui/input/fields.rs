//! Editable fields share the same byte offsets for shaping, mouse hits and IME placement.
use super::*;
use crate::extensions::themes;
use chat::Editor;

impl Editor {
    pub(in crate::ui) fn insert_limited(
        &mut self,
        text: &str,
        max: usize,
        multiline: bool,
    ) -> bool {
        let remaining = max.saturating_sub(if self.all {
            0
        } else {
            self.text.chars().count()
        });
        let value: String = text
            .chars()
            .filter(|c| !c.is_control() || (multiline && *c == '\n'))
            .take(remaining)
            .collect();
        if value.is_empty() {
            return false;
        }
        self.insert(&value);
        true
    }

    pub(in crate::ui) fn edit_key(&mut self, key: &str, cmd: bool, cx: &mut Cx) -> bool {
        if cmd && self.all && matches!(key, "c" | "x") {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
            if key == "x" {
                *self = Self::default();
            }
            return true;
        }
        self.edit(key, cmd)
    }

    pub(in crate::ui) fn click_at(&mut self, index: usize, count: usize) {
        self.all = count > 1 && !self.text.is_empty();
        self.at = if self.all {
            self.text.len()
        } else {
            self.text.floor_char_boundary(index)
        };
        self.viewport.reveal.set(true);
    }

    fn display(&self, marked: &str) -> (String, usize, Range<usize>) {
        let mut text = self.text.clone();
        let mut range = if self.all {
            0..text.len()
        } else {
            self.at..self.at
        };
        if !marked.is_empty() {
            text.replace_range(range.clone(), marked);
            range.end = range.start + marked.len();
        }
        (text, range.end, range)
    }

    pub(in crate::ui) fn single_line(
        &self,
        marked: Option<&str>,
        placeholder: SharedString,
        scroll: Option<ScrollHandle>,
    ) -> (Div, impl Fn(Pixels) -> usize + use<>) {
        let (text, head, range) = self.display(marked.unwrap_or_default());
        let selection = marked.map(|_| single_line::Selection {
            viewport: self.viewport.clone(),
            scroll,
            head,
            range,
        });
        let (text, color) = if text.is_empty() {
            (placeholder, MUTED)
        } else {
            (text.into(), MAIN)
        };
        let (line, index) = single_line::render(text, color, Role::Body, selection);
        (
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_hidden()
                .typography(Role::Body)
                .child(line),
            index,
        )
    }

    pub(in crate::ui) fn multiline(
        &self,
        marked: Option<&str>,
        placeholder: SharedString,
        scroll: &ScrollHandle,
    ) -> (Div, impl Fn(Point<Pixels>) -> usize + use<>) {
        let (text, head, range) = self.display(marked.unwrap_or_default());
        let empty = text.is_empty();
        let value: SharedString = if empty { placeholder } else { text.into() };
        let value = if value.is_empty() {
            SharedString::from(" ")
        } else {
            value
        };
        let mut text = StyledText::new(value);
        if !range.is_empty() && marked.is_some() {
            text = text.with_highlights([(
                range,
                HighlightStyle {
                    background_color: Some(gpui::rgb(themes::source().selection).into()),
                    ..Default::default()
                },
            )]);
        }
        let layout = text.layout().clone();
        let hit = layout.clone();
        let index = move |at| hit.index_for_position(at).unwrap_or_else(|i| i);
        let mut body = div()
            .relative()
            .w_full()
            .min_w_0()
            .typography(Role::Body)
            .text_color(rgb(if empty { MUTED } else { MAIN }))
            .child(text);
        if let Some(marked) = marked {
            let viewport = self.viewport.clone();
            let reveal = viewport.reveal.replace(false) || !marked.is_empty();
            let scroll = scroll.clone();
            body = body.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, win, cx| {
                        if let Some(position) = layout.position_for_index(head) {
                            let caret = Bounds::new(position, size(px(1.5), layout.line_height()));
                            viewport.caret.set(caret);
                            caret::place(caret, win, cx);
                            if reveal {
                                single_line::reveal(&scroll, caret, px(3.), win, cx);
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        (body, index)
    }
}

impl Dialog {
    pub(in crate::ui) fn single_field(&self) -> bool {
        matches!(
            self,
            Self::Jump | Self::Address | Self::AddProfile | Self::TaskSearch
        ) || matches!(self,Self::Space(f) if f.editable())
    }
}

impl Workspace {
    pub(super) fn field_caret(&self) -> Option<Bounds<Pixels>> {
        let editor = match &self.dialog.active {
            Some(Dialog::Quick) if self.dialog.quick_search => {
                return Some(self.dialog.quick_caret.get());
            }
            Some(Dialog::Field(..)) => &self.dialog.form,
            Some(Dialog::Budget(_)) => self.dialog.budget.active(),
            Some(Dialog::Note) => &self.inspector.note_ui.draft,
            Some(d) if d.single_field() => &self.dialog.form,
            None if self.composing() => &self.feed()?.editor,
            None if self.deck == Some(Deck::Settings) => self.settings.search_editor()?,
            _ => return None,
        };
        let bounds = editor.viewport.caret.get();
        (bounds.size.height > px(0.)).then_some(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Chat, Cmd, Deck, Dialog, Workspace, bots, settings};
    use crate::ui::tests::{act, fixture};
    use gpui::{
        Bounds, ClipboardItem, Entity, EntityInputHandler, Modifiers, Pixels, TestAppContext,
        VisualTestContext, point, px, size,
    };

    fn caret(
        view: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        field: &'static str,
    ) -> Bounds<Pixels> {
        let bounds = cx.debug_bounds(field).unwrap();
        let caret = view.read_with(cx, |w, _| w.field_caret()).unwrap();
        assert!(
            bounds.contains(&caret.center()),
            "{field} {bounds:?} caret {caret:?}"
        );
        caret
    }

    #[gpui::test]
    fn empty_and_long_dialogs_use_the_same_caret_for_clicks_and_ime(cx: &mut TestAppContext) {
        let (view, cx, commands) = fixture(cx);
        act(&view, cx, Act::Modal(Dialog::Address));
        let first = caret(&view, cx, "dialog-input");
        let path = "开发站/".repeat(60);
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        cx.simulate_keystrokes("secondary-v");
        let end = caret(&view, cx, "dialog-input");
        assert!(end.left() > first.left());
        assert!(view.read_with(cx, |w, _| w.dialog.form.viewport.offset.get() > px(0.)));
        cx.simulate_keystrokes("home right right");
        cx.simulate_click(first.origin + point(px(0.), px(3.)), Modifiers::none());
        cx.update(|win, app| {
            view.update(app, |w, cx| {
                w.replace_and_mark_text_in_range(None, "zh", None, win, cx);
                assert_eq!(w.dialog.form.text, path);
            })
        });
        cx.run_until_parked();
        let marked = caret(&view, cx, "dialog-input");
        assert!(marked.left() > first.left());
        cx.update(|win, app| {
            view.update(app, |w, cx| {
                assert_eq!(
                    w.bounds_for_range(0..0, Bounds::default(), win, cx),
                    Some(marked)
                );
                w.replace_text_in_range(None, "站", win, cx);
                assert_eq!(w.dialog.form.text, format!("站{path}"));
            })
        });
        assert!(!commands.try_iter().any(|cmd| matches!(cmd, Cmd::Input(..))));
    }

    #[gpui::test]
    fn composer_reveals_the_caret_after_newlines_and_navigation(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        act(&view, cx, Act::Chat(Chat::Chat));
        let first = caret(&view, cx, "compose-lines");
        cx.simulate_input("你好");
        cx.simulate_keystrokes("shift-enter");
        let next = caret(&view, cx, "compose-lines");
        assert!(next.top() > first.top());
        cx.write_to_clipboard(ClipboardItem::new_string("一二\n".repeat(50)));
        cx.simulate_keystrokes("secondary-v");
        caret(&view, cx, "compose-lines");
        assert!(
            view.read_with(cx, |w, _| w.feed().unwrap().input_scroll.offset().y
                < px(0.))
        );
        cx.simulate_keystrokes("home");
        let head = caret(&view, cx, "compose-lines");
        cx.simulate_click(head.center(), Modifiers::none());
        cx.simulate_input("新");
        assert!(view.read_with(cx, |w, _| {
            w.feed().unwrap().editor.text.starts_with("新你好")
        }));
    }

    #[gpui::test]
    fn settings_search_and_picker_each_paint_a_caret_before_typing(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        cx.simulate_resize(size(px(1360.), px(860.)));
        act(&view, cx, settings::open());
        let target = cx.debug_bounds("sidebar-search").unwrap();
        cx.simulate_click(target.center(), Modifiers::none());
        caret(&view, cx, "sidebar-search");
        cx.simulate_input("搜索");
        cx.simulate_keystrokes("home");
        cx.simulate_input("新");
        assert_eq!(
            view.read_with(cx, |w, _| w.settings.search_editor().unwrap().text.clone()),
            "新搜索"
        );
        cx.simulate_keystrokes("escape");
        let target = cx.debug_bounds("select-language").unwrap();
        cx.simulate_click(target.center(), Modifiers::none());
        caret(&view, cx, "preference-search");
        cx.simulate_input("de");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("fr");
        assert_eq!(
            view.read_with(cx, |w, _| w.settings.search_editor().unwrap().text.clone()),
            "fr"
        );
        caret(&view, cx, "preference-search");
    }

    #[gpui::test]
    fn wrapped_form_clicks_move_the_caret_and_keep_input_visible(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
        act(&view, cx, Act::Bots(bots::Action::NewTask(String::new())));
        caret(&view, cx, "form-text");
        cx.write_to_clipboard(ClipboardItem::new_string("screen ".repeat(250)));
        cx.simulate_keystrokes("secondary-a secondary-v");
        caret(&view, cx, "form-text");
        cx.simulate_keystrokes("home");
        let head = caret(&view, cx, "form-text");
        cx.simulate_click(head.center(), Modifiers::none());
        cx.simulate_input("a");
        assert!(view.read_with(cx, |w, _| w.dialog.form.text.starts_with("ascreen")));
    }
}
