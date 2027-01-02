//! Virtualized file previews and side-by-side patch rows.
use super::*;
use crate::ui::notes::Action as Review;

const NOTE_SLOT: Pixels = px(17.);
const END_PADDING: Pixels = px(18.);

// All members of a virtualized list must agree about row height. The
// split container and both halves share the same hit target as unified mode.
pub(super) fn source_row_height() -> Pixels {
    (Role::Code.line_height() + px(3.)).max(px(21.))
}

fn gutter_width() -> Pixels {
    Role::Key.width_for(5) + px(8.)
}

pub(super) use scrollbars::display_width;

impl Preview {
    // Split rows are clipped to half the viewport and cannot tell UniformList
    // their intrinsic width. Measure before its prepaint, using the code font
    // and the same tab expansion as source_line.
    fn measure_split(&self, width: Rc<Cell<Pixels>>) -> Div {
        let lines = self.lines.clone();
        let widest = self.widest;
        let seen = self.pointer.measured_width.get();
        let measured = self.pointer.split_width.clone();
        div().typography(Role::Code).w_full().h_0().child(
            canvas(
                move |bounds, window, _| {
                    let widest = measured.get().unwrap_or_else(|| {
                        let display = lines[widest].replace('\t', "    ");
                        let run = window.text_style().to_run(display.len());
                        let line = window.text_system().shape_line(
                            display.into(),
                            Role::Code.size(),
                            &[run],
                            None,
                        );
                        let advance = line.width.ceil();
                        measured.set(Some(advance));
                        advance
                    });
                    let column =
                        widest.max(seen) + gutter_width() + NOTE_SLOT + END_PADDING + px(1.);
                    width.set(column + (bounds.size.width - scrollbars::TRACK) / 2.);
                },
                |_, _, _, _| (),
            )
            .size_full(),
        )
    }

    // Inactive panes show a clipped excerpt. Only the active pane registers
    // hit targets and paints its selection.
    pub(in crate::ui) fn source_line(
        &self,
        index: usize,
        old: Option<bool>,
        fg: u32,
        active: bool,
    ) -> Div {
        let raw = &self.lines[index];
        let raw = if active {
            raw.as_str()
        } else {
            &raw[..raw.floor_char_boundary(960)]
        };
        let tabs = raw.match_indices('\t').map(|(i, _)| i).collect::<Vec<_>>();
        let offset = |byte: usize| byte + 3 * tabs.partition_point(|i| *i < byte);
        let mut display = raw.replace('\t', "    ");
        let palette = crate::extensions::themes::source();
        let syntax = self.syntax_spans(index);
        let colors = syntax
            .iter()
            .take_while(|(range, _)| range.start < raw.len())
            .map(|(range, token)| {
                let range = offset(range.start)..offset(range.end.min(raw.len()));
                (
                    range,
                    HighlightStyle {
                        color: Some(gpui::rgb(palette.ink(*token)).into()),
                        ..Default::default()
                    },
                )
            });
        let selected = self
            .selection_range(index, old)
            .filter(|_| active)
            .map(|range| {
                let start = offset(range.start);
                let mut end = offset(range.end);
                // Give selected empty lines and line breaks a visible cell.
                if range.is_empty() {
                    display.push(' ');
                    end += 1;
                }
                (
                    start..end,
                    HighlightStyle {
                        background_color: Some(gpui::rgb(palette.selection).into()),
                        ..Default::default()
                    },
                )
            });
        if display.is_empty() {
            display.push(' ');
        }
        let selection_start = selected.as_ref().map(|(range, _)| range.start);
        let text = StyledText::new(display);
        let text = if let Some(bg) = selected {
            text.with_highlights(combine_highlights(colors, [bg]))
        } else {
            text.with_highlights(colors)
        };
        let mut code = div()
            .relative()
            .typography(Role::Code)
            .whitespace_nowrap()
            .text_color(rgb(fg))
            .flex_shrink_0();
        if active {
            let cursor = self
                .editor
                .as_ref()
                .map(|_| self.cursor())
                .filter(|(line, _)| *line == index)
                .map(|(_, byte)| offset(byte));
            code = code
                .when(index == self.widest && old.is_none(), |d| {
                    d.min_w(self.pointer.measured_width.get() + END_PADDING)
                })
                .pr(END_PADDING)
                .child(
                    self.pointer
                        .track(index, old, &text, cursor, selection_start),
                );
        }
        code.child(text)
    }
}

impl Workspace {
    pub(in crate::ui) fn preview_panel(&self, p: &Preview, cx: &Cx) -> Div {
        p.pointer.begin_frame();
        let mut header = row()
            .h((Role::Body.line_height() + px(16.)).max(px(40.)))
            .flex_shrink_0()
            .gap(px(6.))
            .px(px(9.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                self.glyph("return", "back", Act::Back, cx)
                    .tooltip(layout::hint("返回".into(), Some("Esc".into()))),
            )
            .child(icon(if p.diff { "diff" } else { "files" }, GOLD, 14.))
            .child(
                label(p.path.clone(), MAIN, Role::Code)
                    .flex_1()
                    .min_w_0()
                    .when(p.has_selection(), |d| {
                        let title = p.pointer.title_bounds.clone();
                        d.relative().child(
                            canvas(move |b, _, _| title.set(b), |_, _, _, _| ())
                                .absolute()
                                .inset_0(),
                        )
                    })
                    .truncate(),
            );
        if p.diff {
            let mut modes = row().rounded(px(7.)).p(px(2.)).bg(rgb(SURFACE));
            for (split, id, title) in [(false, "Unified", "统一视图"), (true, "Split", "分栏视图")]
            {
                let active = self.inspector.note_ui.split == split;
                modes = modes.child(
                    self.button(id, Act::Note(Review::Split(split)), cx)
                        .tooltip(layout::hint(title.into(), None))
                        .h(Role::Body.line_height() + px(8.))
                        .px(px(7.))
                        .rounded(px(5.))
                        .when(active, |b| b.bg(rgb(LINE)))
                        .child(label(
                            title,
                            if active { MAIN } else { SUB },
                            if active { Role::Emphasis } else { Role::Body },
                        )),
                );
            }
            header = header.child(modes);
        } else if let Some(editor) = &p.editor {
            if editor.dirty {
                header = header.child(dot(GOLD));
            }
            if editor.saving {
                header = header.child(label("保存中…", SUB, Role::Hint));
            } else {
                header = header.child(
                    self.glyph(
                        "save-file",
                        "save-file",
                        Act::EditFile(FileAction::Save),
                        cx,
                    )
                    .debug_selector(|| "save-file".into())
                    .tooltip(layout::hint("保存".ui_text(), Some(format!("{MOD}S")))),
                );
            }
        } else if p.opening.is_some() {
            header = header.child(label("读取中…", SUB, Role::Hint));
        } else {
            header = header.child(
                self.glyph(
                    "edit-file",
                    "edit-file",
                    Act::EditFile(FileAction::Edit),
                    cx,
                )
                .debug_selector(|| "edit-file".into())
                .tooltip(layout::hint("编辑".ui_text(), None)),
            );
        }
        let mut panel = col().size_full().overflow_hidden().bg(rgb(CODE)).child(
            header
                .child(
                    self.glyph("copy-preview", "copy", Act::Copy, cx)
                        .debug_selector(|| "copy-preview".into())
                        .tooltip(layout::hint(
                            (if p.has_selection() {
                                "复制选区"
                            } else {
                                "复制全文"
                            })
                            .ui_text(),
                            Some(format!("{MOD}C")),
                        )),
                )
                .child(
                    self.glyph("close-preview", "x", Act::Back, cx)
                        .tooltip(layout::hint("关闭预览".into(), Some("Esc".into())))
                        .debug_selector(|| "close-preview".into()),
                ),
        );
        let split = p.diff_rows.is_some() && self.inspector.note_ui.split;
        let count = p
            .diff_rows
            .as_ref()
            .filter(|_| split)
            .map_or(p.lines.len(), |rows| rows.split.len());
        if count == 0 {
            return panel.child(label("空文件", MUTED, Role::Hint).p(px(16.)));
        }
        if p.diff {
            let mut hints = row()
                .h(Role::Hint.line_height() + px(10.))
                .w_full()
                .flex_shrink_0()
                .bg(rgb(SIDE))
                .border_b_1()
                .border_color(rgb(BORDER));
            if split {
                for (title, c) in [("−   HEAD", RED), ("+   工作区", GREEN)] {
                    hints = hints.child(label(title, c, Role::Badge).flex_1().pl(px(14.)));
                }
            } else {
                hints = hints
                    .children(["原行", "新行"].map(|name| {
                        label(name, MUTED, Role::Caption)
                            .w(gutter_width())
                            .text_right()
                            .pr(px(4.))
                    }))
                    .child(grow())
                    .child(
                        label("点击行号或 + 添加批注", SUB, Role::Hint)
                            .min_w_0()
                            .truncate()
                            .pr(px(12.)),
                    );
            }
            panel = panel.child(hints);
        }
        // Both halves of a split row share the same x offset. Keep the
        // divider and gutters anchored and move only the clipped code.
        let split_width = Rc::new(Cell::new(px(0.)));
        if split {
            panel = panel.child(p.measure_split(split_width.clone()));
        }
        let scroll = self.inspector.preview_scroll.0.borrow().base_handle.clone();
        let handle = scroll.clone();
        let list = uniform_list(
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
                                    return w
                                        .diff_line(p, j, None, cx)
                                        .min_w(split_width.get())
                                        .w_full();
                                }
                                let mut line = row()
                                    .h(source_row_height())
                                    .left(-handle.offset().x)
                                    .w(handle.bounds().size.width);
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
                                return div()
                                    .h(source_row_height())
                                    .w(split_width.get())
                                    .child(line);
                            }
                            return w.diff_line(p, i, None, cx).min_w_full();
                        }
                        row()
                            .bg(rgb(CODE))
                            .h(source_row_height())
                            .min_w_full()
                            .child(
                                label(format!("{:>5}", i + 1), MUTED, Role::Key)
                                    .px(px(12.))
                                    .flex_shrink_0(),
                            )
                            .child(p.source_line(i, None, MAIN, true))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.inspector.preview_scroll.clone())
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(if split { 0 } else { p.widest }));
        panel
            .relative()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::start_preview_drag))
                    .child(scrollbars::inline_viewport(list.cursor_text(), scroll, cx)),
            )
            .child(self.source_overlay(p, cx))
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
            None => (CODE, MAIN),
        };
        let mut gutter = row().flex_shrink_0().h_full();
        for (old, line) in [(true, meta.old), (false, meta.new)] {
            if left.is_none_or(|l| old == l) {
                gutter = gutter.child(
                    label(
                        line.map_or(String::new(), |l| l.to_string()),
                        MUTED,
                        Role::Key,
                    )
                    .min_w(gutter_width())
                    .text_right()
                    .pr(px(4.)),
                );
            }
        }
        let mut item = row().h(source_row_height()).bg(rgb(bg));
        if let Some(anchor) = changed {
            let noted = self
                .inspector
                .notes
                .iter()
                .any(|n| n.path == p.path && n.anchor == anchor && !n.resolved);
            gutter = gutter.child(
                row()
                    .size(NOTE_SLOT)
                    .rounded(px(4.))
                    .justify_center()
                    .when(noted, |d| d.bg(rgb(0x624624)))
                    .group_hover("diff-row", |s| s.bg(rgb(0x7a5023)))
                    .child(icon("plus", if noted { GOLD } else { SUB }, 12.)),
            );
            item = item
                .group("diff-row")
                .hover(|d| d.bg(rgb(if anchor.old { 0x3b2029 } else { 0x17332e })));
            gutter = gutter.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, window, cx| {
                    cx.stop_propagation();
                    w.apply(Act::Note(Review::New(i)), window, cx);
                }),
            );
        } else {
            gutter = gutter.child(div().w(NOTE_SLOT));
        }
        let code = p.source_line(i, left, fg, true);
        item = item.child(gutter);
        if left.is_some() {
            let offset = self
                .inspector
                .preview_scroll
                .0
                .borrow()
                .base_handle
                .offset();
            item.w_full().child(
                row()
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(code.ml(offset.x)),
            )
        } else {
            item.child(code)
        }
    }
}
