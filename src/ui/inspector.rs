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
            .gap(px(5.))
            .px(px(12.))
            .border_b_1()
            .border_color(rgb(BORDER));
        for (diff, title, key) in [(false, "Files", "files"), (true, "Diff", "diff")] {
            let active = diff == self.diff;
            tabs = tabs.child(
                self.button(key, Act::Tab(diff), cx)
                    .flex_1()
                    .justify_center()
                    .h(px(26.))
                    .when(active, |b| b.bg(rgb(0x252d40)))
                    .child(icon(key, if active { MAIN } else { MUTED }, 13.))
                    .child(label(title, if active { MAIN } else { SUB }, 12.))
                    .when(diff, |d| {
                        d.child(mono(
                            count.to_string(),
                            if count == 0 { MUTED } else { GOLD },
                            11.,
                        ))
                    }),
            );
        }
        drawer = drawer.child(tabs.child(self.glyph("refresh", "reload", Act::Refresh, cx)));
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
                                "工作区变更".to_string()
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
                (Some(p), true) if !p.is_git => ("branch", "普通目录", "打开 Git 仓库以查看变更"),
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
        let header = row()
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(10.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(self.glyph("return", "back", Act::Back, cx))
            .child(icon(if p.diff { "diff" } else { "files" }, GOLD, 14.))
            .child(mono(p.path.clone(), MAIN, 12.).flex_1().truncate())
            .child(self.glyph("copy-preview", "copy", Act::Copy, cx))
            .child(self.glyph("close-preview", "x", Act::Back, cx));
        let mut panel = col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(CODE))
            .child(header);
        if p.lines.is_empty() {
            panel = panel.child(label("空文件", MUTED, 12.).p(px(16.)));
        } else {
            panel = panel.child(
                div().flex_1().min_h_0().overflow_hidden().child(
                    uniform_list(
                        "preview",
                        p.lines.len(),
                        cx.processor(|w, range: std::ops::Range<usize>, _, _| {
                            let Some(p) = &w.preview else { return vec![] };
                            range
                                .map(|i| {
                                    let text = &p.lines[i];
                                    let (bg, fg) = if !p.diff {
                                        (CODE, 0xc9d5e9)
                                    } else if text.starts_with("@@") {
                                        (0x15253a, BLUE)
                                    } else if text.starts_with("+++")
                                        || text.starts_with("---")
                                        || text.starts_with("diff --")
                                    {
                                        (SURFACE, SUB)
                                    } else if text.starts_with('+') {
                                        (0x112724, 0x8bebc8)
                                    } else if text.starts_with('-') {
                                        (0x2b1923, 0xff9c9c)
                                    } else {
                                        (CODE, 0xc9d5e9)
                                    };
                                    row()
                                        .bg(rgb(bg))
                                        .h(px(20.))
                                        .min_w_full()
                                        .child(
                                            mono(format!("{:>5}", i + 1), MUTED, 11.)
                                                .px(px(12.))
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            mono(text.clone(), fg, 12.5)
                                                .pr(px(18.))
                                                .flex_shrink_0(),
                                        )
                                })
                                .collect()
                        }),
                    )
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(Some(p.widest))
                    .track_scroll(self.preview_scroll.clone())
                    .size_full(),
                ),
            );
        }
        panel
    }
}
