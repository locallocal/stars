use super::notes::Action as Review;
use super::*;
#[derive(Clone)]
pub(super) struct Entry {
    path: String,
    depth: usize,
    dir: bool,
    change: Option<usize>,
}
impl Workspace {
    pub(super) fn rebuild_tree(&mut self) {
        self.tree.clear();
        let Some(project) = &self.project else { return };
        if self.diff {
            self.tree
                .extend(project.changes.iter().enumerate().map(|(i, c)| Entry {
                    path: c.path.clone(),
                    depth: 0,
                    dir: false,
                    change: Some(i),
                }));
            return;
        }
        let mut seen = HashSet::new();
        let changes: std::collections::HashMap<_, _> = project
            .changes
            .iter()
            .enumerate()
            .map(|(i, c)| (c.path.as_str(), i))
            .collect();
        'files: for path in &project.files {
            let mut depth = 0;
            for (end, _) in path.match_indices('/') {
                let parent = &path[..end];
                if seen.insert(parent) {
                    self.tree.push(Entry {
                        path: parent.to_owned(),
                        depth,
                        dir: true,
                        change: None,
                    });
                }
                if !self.expanded.contains(parent) {
                    continue 'files;
                }
                depth += 1;
            }
            self.tree.push(Entry {
                path: path.clone(),
                depth,
                dir: false,
                change: changes.get(path.as_str()).copied(),
            });
        }
    }
    fn file_row(&self, i: usize, cx: &Cx) -> Stateful<Div> {
        let e = &self.tree[i];
        let selected = self
            .preview
            .as_ref()
            .is_some_and(|p| p.path == e.path && p.diff == self.diff);
        let action = if e.dir {
            Act::Directory(e.path.clone())
        } else {
            Act::File(e.path.clone(), self.diff)
        };
        let mut item = self
            .button(("entry", i), action, cx)
            .w_full()
            .h(px(29.))
            .rounded(px(4.))
            .overflow_hidden()
            .pl(px(9. + 14. * e.depth.min(10) as f32))
            .when(selected, |d| d.bg(rgb(0x242837)));
        if e.dir {
            item = item
                .child(icon(
                    if self.expanded.contains(&e.path) {
                        "down"
                    } else {
                        "right"
                    },
                    MUTED,
                    12.,
                ))
                .child(icon("folder", SUB, 14.));
        } else if !self.diff {
            item = item
                .child(icon("files", MUTED, 13.))
                .pl(px(28. + 14. * e.depth.min(10) as f32));
        }
        let change = e.change.and_then(|n| self.project.as_ref()?.changes.get(n));
        let c = change.map_or(if selected { MAIN } else { 0xbdc9db }, |c| {
            match c.status.as_str() {
                "D" => RED,
                "A" | "?" => GREEN,
                _ => GOLD,
            }
        });
        let filename = e.path.rsplit('/').next().unwrap_or("");
        if self.diff {
            let parent = e.path.rsplit_once('/').map_or("", |(d, _)| d);
            item = item
                .child(mono(change.map_or("", |c| c.status.as_str()).to_owned(), c, 11.).w(px(11.)))
                .child(
                    row()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .gap(px(6.))
                        .child(label(filename.to_owned(), MAIN, 12.).truncate())
                        .child(label(parent.to_owned(), MUTED, 11.).truncate()),
                );
            if self.notes.iter().any(|n| n.path == e.path && !n.resolved) {
                item = item.child(dot(GOLD));
            }
            if let Some(ch) = change {
                item = if ch.binary {
                    item.child(tag("BIN"))
                } else {
                    item.child(mono(format!("+{}", ch.added), GREEN, 10.))
                        .child(mono(format!("−{}", ch.deleted), RED, 10.))
                };
            }
        } else {
            item = item.child(label(filename.to_owned(), c, 12.5).truncate().flex_1());
            if let Some(ch) = change {
                item = item.child(mono(ch.status.clone(), c, 10.));
            }
        }
        item
    }
    pub(super) fn inspector(&self, width: f32, cx: &Cx) -> impl IntoElement {
        let mut drawer = col()
            .relative()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SURFACE))
            .border_l_1()
            .border_color(rgb(BORDER));
        let count = self.project.as_ref().map_or(0, |p| p.changes.len());
        let mut tabs = row()
            .h(px(44.))
            .flex_shrink_0()
            .gap(px(2.))
            .px(px(6.))
            .border_b_1()
            .border_color(rgb(BORDER));
        for (key, title, a, active) in [
            (
                "files",
                "Files",
                Act::Tab(false),
                self.panel.is_empty() && !self.diff,
            ),
            (
                "diff",
                "Diff",
                Act::Tab(true),
                self.panel.is_empty() && self.diff,
            ),
            (
                "prompts",
                "Prompts",
                Act::Panel("prompts"),
                self.panel == "prompts",
            ),
            (
                "browser",
                "Browser",
                Act::Panel("browser"),
                self.panel == "browser",
            ),
        ] {
            tabs = tabs.child(
                self.button(key, a, cx)
                    .px(px(if width < 305. { 3. } else { 6. }))
                    .gap(px(3.))
                    .justify_center()
                    .h(px(26.))
                    .flex_1()
                    .when(active, |b| b.bg(rgb(0x252d40)))
                    .child(label(
                        title,
                        if active { MAIN } else { SUB },
                        if width < 305. { 11. } else { 12. },
                    ))
                    .when(key == "diff" && count > 0, |d| {
                        d.child(mono(count.to_string(), GOLD, 10.))
                    }),
            );
        }
        drawer = drawer.child(tabs.child(self.glyph("refresh", "reload", Act::Refresh, cx)));
        if let Some(extra) = self.extension_tabs(cx) {
            drawer = drawer.child(extra);
        }
        if self.panel == "extensions" {
            drawer = drawer.child(self.extension_panel(cx));
        } else if self.panel == "prompts" {
            drawer = drawer.child(self.prompts(cx));
        } else if self.panel == "browser" {
            drawer = drawer.child(self.browser_panel(cx));
        } else {
            if let Some(p) = &self.project {
                drawer = drawer.child(
                    row()
                        .h(px(42.))
                        .flex_shrink_0()
                        .gap(px(6.))
                        .px(px(16.))
                        .child(
                            label(
                                if self.diff {
                                    format!(
                                        "变更 · {} 条待办",
                                        self.notes.iter().filter(|n| !n.resolved).count()
                                    )
                                } else {
                                    name(&p.root)
                                },
                                SUB,
                                12.,
                            )
                            .truncate(),
                        )
                        .child(grow())
                        .when(self.diff, |d| {
                            d.child(mono(format!("+{}", p.added), GREEN, 11.))
                                .child(mono(format!("−{}", p.deleted), RED, 11.))
                        })
                        .when(!self.diff, |d| {
                            d.child(mono(p.files.len().to_string(), MUTED, 11.))
                        }),
                );
            }
            if self.tree.is_empty() {
                let (sym, title, sub) = match (self.project.as_deref(), self.diff) {
                    (None, _) => ("folder", "尚未打开项目", "打开目录以浏览本地文件"),
                    (Some(p), true) if !p.is_git => {
                        ("branch", "普通目录", "打开 Git 仓库以查看变更")
                    }
                    (_, true) => ("check", "工作区干净", "没有待审阅的变更"),
                    _ => ("files", "暂无文件", "可在终端中创建文件"),
                };
                drawer = drawer.child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(icon(sym, MUTED, 25.))
                        .child(label(title, SUB, 13.))
                        .child(label(sub, MUTED, 11.)),
                );
            } else {
                drawer = drawer.child(
                    div().flex_1().min_h_0().px(px(7.)).child(
                        uniform_list(
                            "tree",
                            self.tree.len(),
                            cx.processor(|w, range: std::ops::Range<usize>, _, cx| {
                                range.map(|i| w.file_row(i, cx)).collect()
                            }),
                        )
                        .track_scroll(self.file_scroll.clone())
                        .size_full(),
                    ),
                );
            }
            if self.diff && !self.notes.is_empty() {
                drawer = drawer.child(self.review_list(cx));
            }
            drawer = drawer.child(
                row()
                    .flex_shrink_0()
                    .h(px(30.))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .px(px(14.))
                    .gap(px(6.))
                    .child(icon("shield", MUTED, 12.))
                    .child(label(
                        if self.project.as_ref().is_some_and(|p| p.truncated) {
                            "列表已达上限"
                        } else if self.diff {
                            "相对 HEAD · 含未跟踪文件"
                        } else {
                            "本地只读预览"
                        },
                        MUTED,
                        11.,
                    ))
                    .child(grow())
                    .child(mono(format!("{MOD}D"), MUTED, 11.)),
            );
        }
        drawer.child(
            div()
                .id("resize-drawer")
                .absolute()
                .left(px(-3.))
                .top_0()
                .h_full()
                .w(px(6.))
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(|d| d.bg(rgba(0x38bdf84d)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|w, _, _, _| w.dragging = true),
                ),
        )
    }
    pub(super) fn preview_panel(&self, p: &Preview, cx: &Cx) -> Div {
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
                let active = self.note_ui.split == split;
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
        let split = p.diff_rows.is_some() && self.note_ui.split;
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
                let Some(p) = &w.preview else { return vec![] };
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
        .track_scroll(self.preview_scroll.clone());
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
