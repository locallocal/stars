//! The file tree, diff list and inspector tabs.
use super::*;
use crate::ui::settings::shortcuts::Binding;

impl Workspace {
    fn file_row(&self, i: usize, cx: &Cx) -> Stateful<Div> {
        let e = &self.inspector.tree[i];
        let selected = self
            .inspector
            .preview
            .as_ref()
            .is_some_and(|p| p.path == e.path && p.diff == self.inspector.is_diff());
        let action = if e.dir {
            Act::Directory(e.path.clone())
        } else {
            Act::File(e.path.clone(), self.inspector.is_diff())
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
                    if self.inspector.expanded.contains(&e.path) {
                        "down"
                    } else {
                        "right"
                    },
                    MUTED,
                    12.,
                ))
                .child(icon("folder", SUB, 14.));
        } else if !self.inspector.is_diff() {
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
        if self.inspector.is_diff() {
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
            if self
                .inspector
                .notes
                .iter()
                .any(|n| n.path == e.path && !n.resolved)
            {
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
    pub(in crate::ui) fn inspector(&self, width: f32, cx: &Cx) -> impl IntoElement {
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
        for (key, title, tab) in [
            ("files", "Files", InspectorTab::Files),
            ("diff", "Diff", InspectorTab::Diff),
            ("prompts", "Prompts", InspectorTab::Prompts),
            ("browser", "Browser", InspectorTab::Browser),
        ] {
            let active = self.inspector.tab == tab;
            tabs = tabs.child(
                self.button(key, Act::Tab(tab), cx)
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
        if self.inspector.tab == InspectorTab::Extension {
            drawer = drawer.child(self.extension_panel(cx));
        } else if self.inspector.tab == InspectorTab::Prompts {
            drawer = drawer.child(self.prompts(cx));
        } else if self.inspector.tab == InspectorTab::Browser {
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
                                if self.inspector.is_diff() {
                                    format!(
                                        "变更 · {} 条待办",
                                        self.inspector.notes.iter().filter(|n| !n.resolved).count()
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
                        .when(self.inspector.is_diff(), |d| {
                            d.child(mono(format!("+{}", p.added), GREEN, 11.))
                                .child(mono(format!("−{}", p.deleted), RED, 11.))
                        })
                        .when(!self.inspector.is_diff(), |d| {
                            d.child(mono(p.files.len().to_string(), MUTED, 11.))
                        }),
                );
            }
            if self.inspector.tree.is_empty() {
                let (sym, title, sub) = match (self.project.as_deref(), self.inspector.is_diff()) {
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
                            self.inspector.tree.len(),
                            cx.processor(|w, range: std::ops::Range<usize>, _, cx| {
                                range.map(|i| w.file_row(i, cx)).collect()
                            }),
                        )
                        .track_scroll(self.inspector.file_scroll.clone())
                        .size_full(),
                    ),
                );
            }
            if self.inspector.is_diff() && !self.inspector.notes.is_empty() {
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
                        } else if self.inspector.is_diff() {
                            "相对 HEAD · 含未跟踪文件"
                        } else {
                            "本地只读预览"
                        },
                        MUTED,
                        11.,
                    ))
                    .child(grow())
                    .child(mono(self.shortcut_label(Binding::Drawer), MUTED, 11.)),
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
                    cx.listener(|w, _, _, _| w.layout.dragging = true),
                ),
        )
    }
}
