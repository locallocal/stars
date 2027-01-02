//! Selected text is appended to a draft. Sending remains an explicit action.
use super::*;

const POPUP_SIZE: Pixels = px(30.);

pub(super) fn source_popup_point(
    start: Point<Pixels>,
    column: Bounds<Pixels>,
    title: Bounds<Pixels>,
) -> Point<Pixels> {
    let gap = px(4.);
    let y = start.y.max(column.top()) - POPUP_SIZE - gap;
    let mut left = column.left() + gap;
    let mut right = (column.right() - POPUP_SIZE - gap).max(left);
    // A selection on the first visible line can use the filename area
    // above the viewport without covering the toolbar's actions.
    if y < title.bottom() + gap {
        let lo = left.max(title.left());
        let hi = right.min(title.right() - POPUP_SIZE);
        if lo <= hi {
            (left, right) = (lo, hi);
        }
    }
    point(start.x.clamp(left, right), y)
}

pub(in crate::ui) fn popup_point(rect: Bounds<Pixels>, bounds: Bounds<Pixels>) -> Point<Pixels> {
    let left = bounds.left() + px(4.);
    let top = bounds.top() + px(4.);
    let x = (rect.right() + px(5.)).clamp(left, (bounds.right() - px(34.)).max(left));
    let y = if bounds.bottom() - rect.bottom() >= px(38.) {
        rect.bottom() + px(4.)
    } else {
        rect.top() - px(34.)
    };
    point(x, y.clamp(top, (bounds.bottom() - px(34.)).max(top)))
}

impl Preview {
    fn context_excerpt(&self) -> Option<(String, String)> {
        let (start, end, side) = self.selection_lines()?;
        let title = if let Some(rows) = &self.diff_rows {
            let mut refs = Vec::new();
            for (old, name) in [(true, "HEAD"), (false, "WORKTREE")] {
                if side.is_some_and(|s| s != old) {
                    continue;
                }
                let mut numbers = rows
                    .unified
                    .get(start..=end)?
                    .iter()
                    .filter_map(|r| if old { r.old } else { r.new });
                if let Some(first) = numbers.next() {
                    let last = numbers.next_back().unwrap_or(first);
                    refs.push(format!(
                        "{name} {}",
                        line_numbers(first as usize, last as usize)
                    ));
                }
            }
            format!("{} · Diff {}", self.path, refs.join(" → "))
        } else {
            format!("{}:{}", self.path, line_numbers(start + 1, end + 1))
        };
        Some((title, self.copy_text()))
    }
}

fn line_numbers(first: usize, last: usize) -> String {
    if first == last {
        format!("L{first}")
    } else {
        format!("L{first}-L{last}")
    }
}

impl Workspace {
    pub(in crate::ui) fn selection_popup(
        &self,
        at: Point<Pixels>,
        cx: &Cx,
    ) -> impl IntoElement + use<> {
        anchored()
            .position(at)
            .snap_to_window_with_margin(px(4.))
            .child(
                self.button("add-selection", Act::EditFile(FileAction::AddContext), cx)
                    .debug_selector(|| "add-selection".into())
                    .size(POPUP_SIZE)
                    .px_0()
                    .justify_center()
                    .occlude()
                    .bg(rgb(RAISED))
                    .border_1()
                    .border_color(rgb(LINE))
                    .shadow_md()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(icon("context", GOLD, 17.))
                    .tooltip(layout::hint("添加到 Agent 上下文".ui_text(), None)),
            )
    }

    pub(super) fn add_selection_to_draft(&mut self) {
        if !self.can_insert_selection() {
            self.error = Some("请先选择当前项目中运行的 Agent".ui_text().to_string());
            return;
        }
        let (title, text) = if let Some(p) = &self.inspector.preview {
            let Some(excerpt) = p.context_excerpt() else {
                return;
            };
            excerpt
        } else if let Some((a, b)) = self.terminal.selection {
            (
                "Terminal".into(),
                self.terminal
                    .selected_text
                    .clone()
                    .unwrap_or_else(|| self.terminal_frame().copy(a, b)),
            )
        } else {
            return;
        };
        if text.is_empty() {
            return;
        }
        if text.len() > 128 * 1024 {
            self.error = Some("草稿已满，请缩短内容后重试".ui_text().to_string());
            return;
        }
        let text = crate::redaction::redact(&text).replace('\t', "    ");
        // A source file can itself contain fenced Markdown.
        let longest = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(3.max(longest + 1));
        let newline = if text.ends_with('\n') { "" } else { "\n" };
        self.stage_inspector_feedback(&format!(
            "{}\n{fence}\n{text}{newline}{fence}",
            crate::redaction::redact(&title)
        ));
    }
}
