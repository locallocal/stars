//! Keep each rolling window's value, selection and horizontal scroll independent.
use super::*;
use crate::ledger::MAX_TOKEN_BUDGET;

#[derive(Default)]
pub(in crate::ui) struct BudgetEditor {
    fields: [chat::Editor; 2],
    focused: usize,
    submitted: bool,
}

impl BudgetEditor {
    pub(super) fn new(profile: &Profile) -> Self {
        let fields = [profile.short, profile.long].map(|cap| {
            let mut editor = chat::Editor::default();
            editor.insert(&cap.to_string());
            editor
        });
        let mut budget = Self {
            fields,
            ..Default::default()
        };
        budget.select(0);
        budget
    }

    pub(in crate::ui) fn active(&self) -> &chat::Editor {
        &self.fields[self.focused]
    }

    fn select(&mut self, index: usize) {
        self.focused = index;
        self.fields[index].edit("a", true);
    }

    pub(in crate::ui) fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // A pasted column or two old space-separated limits must not turn
        // into a single, much larger amount by stripping separators.
        let value = text.replace(['\n', '\r', '\t'], " ");
        self.fields[self.focused].insert(&value);
    }

    pub(in crate::ui) fn edit_key(
        &mut self,
        key: &str,
        cmd: bool,
        ctrl: bool,
        cx: &mut Cx,
    ) -> bool {
        match key {
            "tab" => self.select(1 - self.focused),
            "u" if ctrl => self.fields[self.focused] = chat::Editor::default(),
            _ => return self.fields[self.focused].edit_key(key, cmd, cx),
        }
        true
    }

    fn value(&self, index: usize) -> Option<u64> {
        let text = self.fields[index].text.trim();
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok().filter(|&n| n <= MAX_TOKEN_BUDGET)
    }

    pub(super) fn validate(&mut self) -> Option<[u64; 2]> {
        self.submitted = true;
        match [self.value(0), self.value(1)] {
            [Some(short), Some(long)] => Some([short, long]),
            [short, _] => {
                self.select(if short.is_none() { 0 } else { 1 });
                None
            }
        }
    }
}

impl Workspace {
    pub(super) fn budget_fields(&self, id: i64, cx: &Cx) -> Div {
        let form = &self.dialog.budget;
        let mut fields = col().w_full().min_w_0().flex_none().gap(px(12.)).child(
            row()
                .gap(px(7.))
                .child(icon("profile", SUB, 15.))
                .child(label(self.profile_label(id), SUB, Role::Body).truncate()),
        );
        for (index, (caption, key)) in [
            ("5 小时上限", "budget-five-hours"),
            ("7 天上限", "budget-seven-days"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = form.focused == index;
            let invalid = form.submitted && form.value(index).is_none();
            let border = if invalid {
                RED
            } else if active {
                GOLD
            } else {
                LINE
            };
            let (text, hit) = form.fields[index].single_line(
                active.then_some(self.marked.as_str()),
                SharedString::default(),
                None,
            );
            let input = row()
                .debug_selector(move || key.into())
                .h(px(39.))
                .w_full()
                .flex_none()
                .gap(px(8.))
                .bg(rgb(CODE))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(border))
                .px(px(10.))
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |w, e: &MouseDownEvent, window, cx| {
                        w.focus.focus(window);
                        w.marked.clear();
                        w.caret.restart();
                        let form = &mut w.dialog.budget;
                        form.focused = index;
                        form.fields[index].click_at(hit(e.position.x), e.click_count);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(text)
                .child(label("Token", MUTED, Role::Caption));
            fields = fields.child(
                col()
                    .gap(px(5.))
                    .child(label(caption, MAIN, Role::Emphasis))
                    .child(input)
                    .when(invalid, |d| {
                        d.child(
                            label("请输入 0 到 1,000,000,000,000 之间的整数", RED, Role::Hint)
                                .debug_selector(move || format!("{key}-error"))
                                .whitespace_normal(),
                        )
                    }),
            );
        }
        fields.child(
            label(
                "每个 Agent 单独计算。填 0 可关闭对应周期的预算。",
                SUB,
                Role::Hint,
            )
            .whitespace_normal(),
        )
    }
}
