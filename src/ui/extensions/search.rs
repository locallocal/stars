//! Search is scoped to the current tab. The settings sidebar keeps its own query.
use super::{Action, Page, State, *};
use crate::extensions::themes::NAV_ACCENT;

impl State {
    pub(super) fn filtered_packages(&self) -> Vec<&Package> {
        let needle = self.query.text.trim().to_lowercase();
        let contains = |s: &str| s.to_lowercase().contains(&needle);
        let localized = |s: &str| translate(s).is_some_and(|text| contains(&text));
        let matches = |package: &&Package| {
            needle.is_empty()
                || contains(&package.name)
                || contains(&package.id)
                || contains(&package.author)
                || contains(&package.description)
                || contains(package.kind())
                || localized(package.kind())
                || (package.id.starts_with("stars.") && localized(&package.description))
        };
        match self.page {
            Page::Market => self.catalog.iter().filter(matches).collect(),
            Page::Installed => self
                .settings
                .installed
                .values()
                .map(|entry| &entry.package)
                .filter(matches)
                .collect(),
        }
    }

    pub(in crate::ui) fn blur_search(&mut self) {
        self.searching = false;
        self.query.all = false;
    }

    pub(in crate::ui) fn search_text(&mut self, text: &str) {
        if !self.searching || self.approval.is_some() {
            return;
        }
        let used = if self.query.all {
            0
        } else {
            self.query.text.chars().count()
        };
        let text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(100usize.saturating_sub(used))
            .collect();
        if !text.is_empty() {
            self.query.insert(&text);
            self.scroll.set_offset(Point::default());
        }
    }

    pub(in crate::ui) fn search_caret(&self) -> Option<Bounds<Pixels>> {
        self.searching.then(|| self.viewport.caret.get())
    }
}

impl Workspace {
    pub(in crate::ui) fn extension_key(&mut self, key: &str, cmd: bool, cx: &mut Cx) -> bool {
        let state = &mut self.extensions;
        if state.approval.is_some() {
            // A key typed during filtering must never authorize an operation.
            if key == "escape" {
                self.extensions_action(Action::Cancel, cx);
            }
            return true;
        }
        if cmd && key == "f" {
            state.searching = true;
            state.query.all = !state.query.text.is_empty();
            state.query.at = state.query.text.len();
            return true;
        }
        if key == "escape" && (state.searching || !state.query.text.is_empty()) {
            state.blur_search();
            state.query = Default::default();
            state.scroll.set_offset(Point::default());
            return true;
        }
        if !state.searching {
            return false;
        }
        match key {
            "enter" => state.blur_search(),
            "up" | "down" => (),
            "c" | "x" if cmd && state.query.all => {
                cx.write_to_clipboard(ClipboardItem::new_string(state.query.text.clone()));
                if key == "x" {
                    state.query = Default::default();
                    state.scroll.set_offset(Point::default());
                }
            }
            _ if state.query.edit(key, cmd) => {
                if matches!(key, "backspace" | "delete") {
                    state.scroll.set_offset(Point::default());
                }
            }
            // Settings handles paste, text input and IME composition.
            _ => return false,
        }
        true
    }

    pub(super) fn extension_search(&self, cx: &Cx) -> Stateful<Div> {
        let state = &self.extensions;
        let form = &state.query;
        let mut value = form.text.clone();
        let selection = state.searching.then(|| {
            let mut range = if form.all {
                0..value.len()
            } else {
                form.at..form.at
            };
            let mut head = form.at;
            if !self.marked.is_empty() {
                value.replace_range(range.clone(), &self.marked);
                head = range.start + self.marked.len();
                range.end = head;
            }
            single_line::Selection {
                viewport: state.viewport.clone(),
                scroll: state.scroll.clone(),
                head,
                range,
            }
        });
        let (text, ink) = if value.is_empty() {
            ("搜索扩展…".ui_text(), MUTED)
        } else {
            (value.into(), MAIN)
        };
        let (line, index) = single_line::render(text, ink, Role::Body, selection);
        row()
            .id("ext-search")
            .debug_selector(|| "ext-search".into())
            .min_w_0()
            .h(px(34.).max(Role::Body.line_height() + px(8.)))
            .pl(px(10.))
            .pr(px(5.))
            .gap(px(7.))
            .rounded(px(7.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(if state.searching { NAV_ACCENT } else { LINE }))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                    w.focus.focus(win);
                    w.marked.clear();
                    w.settings.searching = false;
                    w.extensions.searching = true;
                    let form = &mut w.extensions.query;
                    form.all = e.click_count > 1;
                    form.at = if form.all {
                        form.text.len()
                    } else {
                        form.text
                            .floor_char_boundary(index(e.position.x).min(form.text.len()))
                    };
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .when(state.searching, |d| {
                d.on_mouse_down_out(cx.listener(|w, _, _, cx| {
                    w.extensions.blur_search();
                    w.marked.clear();
                    cx.notify();
                }))
            })
            .child(icon("search", SUB, 15.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .typography(Role::Body)
                    .child(line),
            )
            .when(!form.text.is_empty(), |d| {
                d.child(
                    self.nav_glyph("ext-clear", "x", Act::Extensions(Action::ClearSearch), cx)
                        .debug_selector(|| "ext-clear".into()),
                )
            })
    }
}
