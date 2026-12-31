//! Virtualized file previews and side-by-side patch rows.
use super::*;
use crate::ui::notes::Action as Review;

impl Workspace {
    pub(in crate::ui) fn preview_panel(&self, p: &Preview, cx: &Cx) -> Div {
        let mut header = row()
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(6.))
            .px(px(9.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(self.glyph("return", "back", Act::Back, cx))
            .child(icon(if p.diff { "diff" } else { "files" }, GOLD, 14.))
            .child(
                mono(p.path.clone(), MAIN, 12.)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        if p.diff {
            let mut modes = row().rounded(px(7.)).p(px(2.)).bg(rgb(SURFACE));
            for (split, title) in [(false, "Unified"), (true, "Split")] {
                let active = self.inspector.note_ui.split == split;
                modes = modes.child(
                    self.button(title, Act::Note(Review::Split(split)), cx)
                        .h(px(23.))
                        .px(px(7.))
                        .rounded(px(5.))
                        .when(active, |b| b.bg(rgb(LINE)))
                        .child(label(title, if active { MAIN } else { SUB }, 11.)),
                );
            }
            header = header.child(modes);
        }
        let mut panel = col().size_full().overflow_hidden().bg(rgb(CODE)).child(
            header
                .child(self.glyph("copy-preview", "copy", Act::Copy, cx))
                .child(self.glyph("close-preview", "x", Act::Back, cx)),
        );
        let split = p.diff_rows.is_some() && self.inspector.note_ui.split;
        let count = p
            .diff_rows
            .as_ref()
            .filter(|_| split)
            .map_or(p.lines.len(), |rows| rows.split.len());
        if count == 0 {
            return panel.child(label("空文件", MUTED, 12.).p(px(16.)));
        }
        if p.diff {
            let mut hints = row()
                .h(px(26.))
                .w_full()
                .flex_shrink_0()
                .bg(rgb(SIDE))
                .border_b_1()
                .border_color(rgb(BORDER));
            if split {
                for (title, c) in [("−   HEAD", RED), ("+   工作区", GREEN)] {
                    hints = hints.child(mono(title, c, 11.).flex_1().pl(px(14.)));
                }
            } else {
                hints = hints
                    .child(label("原行     新行", MUTED, 11.).pl(px(12.)))
                    .child(grow())
                    .child(label("点击变更行添加批注", SUB, 11.).pr(px(12.)));
            }
            panel = panel.child(hints);
        }
        let mut list = uniform_list(
            if split { "preview-split" } else { "preview" },
            count,
            cx.processor(move |w, range: std::ops::Range<usize>, _, cx| {
                let Some(p) = &w.inspector.preview else {
                    return vec![];
                };
                range
                    .map(|i| {
                        if let Some(rows) = &p.diff_rows {
                            if split {
                                let (left, right) = rows.split[i];
                                if let Some(j) = left
                                    && left == right
                                    && rows.unified[j].old.is_none()
                                {
                                    return w.diff_line(p, j, None, cx).w_full().overflow_hidden();
                                }
                                let mut line = row().h(px(21.)).w_full();
                                for (old, index) in [(true, left), (false, right)] {
                                    let mut half = div()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .overflow_hidden()
                                        .when(old, |d| d.border_r_1().border_color(rgb(LINE)));
                                    if let Some(j) = index {
                                        half = half.child(w.diff_line(p, j, Some(old), cx));
                                    }
                                    line = line.child(half);
                                }
                                return line;
                            }
                            return w.diff_line(p, i, None, cx).min_w_full();
                        }
                        row()
                            .bg(rgb(CODE))
                            .h(px(20.))
                            .min_w_full()
                            .child(
                                mono(format!("{:>5}", i + 1), MUTED, 11.)
                                    .px(px(12.))
                                    .flex_shrink_0(),
                            )
                            .child(
                                mono(p.lines[i].clone(), 0xc9d5e9, 12.5)
                                    .pr(px(18.))
                                    .flex_shrink_0(),
                            )
                    })
                    .collect()
            }),
        )
        .track_scroll(self.inspector.preview_scroll.clone());
        if !split {
            list = list
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(Some(p.widest));
        }
        panel.child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(list.size_full()),
        )
    }

    fn diff_line(&self, p: &Preview, i: usize, left: Option<bool>, cx: &Cx) -> Div {
        let Some(meta) = p.diff_rows.as_ref().and_then(|r| r.unified.get(i)) else {
            return div();
        };
        let text = &p.lines[i];
        let changed = meta.changed();
        let header = meta.old.is_none() && meta.new.is_none();
        let (bg, fg) = match changed {
            Some(a) if a.old => (0x2b1923, 0xff9c9c),
            Some(_) => (0x112724, 0x8bebc8),
            None if header && text.starts_with("@@") => (0x15253a, BLUE),
            None if header => (SURFACE, SUB),
            None => (CODE, 0xc9d5e9),
        };
        let mut gutter = row().flex_shrink_0().h_full();
        for (old, line) in [(true, meta.old), (false, meta.new)] {
            if left.is_none_or(|l| old == l) {
                gutter = gutter.child(
                    mono(line.map_or(String::new(), |l| l.to_string()), MUTED, 10.5)
                        .w(px(40.))
                        .text_right()
                        .pr(px(4.)),
                );
            }
        }
        let mut item = row().h(px(21.)).bg(rgb(bg));
        if let Some(anchor) = changed {
            let noted = self
                .inspector
                .notes
                .iter()
                .any(|n| n.path == p.path && n.anchor == anchor && !n.resolved);
            gutter = gutter.child(
                row()
                    .size(px(17.))
                    .rounded(px(4.))
                    .justify_center()
                    .when(noted, |d| d.bg(rgb(0x624624)))
                    .group_hover("diff-row", |s| s.bg(rgb(0x7a5023)))
                    .child(icon("plus", if noted { GOLD } else { SUB }, 12.)),
            );
            item = item
                .group("diff-row")
                .cursor_pointer()
                .hover(|d| d.bg(rgb(if anchor.old { 0x3b2029 } else { 0x17332e })))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |w, _, window, cx| {
                        cx.stop_propagation();
                        w.apply(Act::Note(Review::New(i)), window, cx);
                    }),
                );
        } else {
            gutter = gutter.child(div().w(px(17.)));
        }
        let code = mono(text.clone(), fg, 12.5).pr(px(18.)).flex_shrink_0();
        item = item.child(gutter);
        if let Some(old) = left {
            item.w_full().child(
                div()
                    .id((if old { "pan-old" } else { "pan-new" }, i))
                    .min_w_0()
                    .flex_1()
                    .overflow_x_scroll()
                    .child(code),
            )
        } else {
            item.child(code)
        }
    }
}
