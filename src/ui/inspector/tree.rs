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
            .debug_selector(move || format!("inspector-entry-{i}"))
            .w_full()
            .h((Role::Code.line_height() + px(8.)).max(px(29.)))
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
                .child(
                    label(
                        change.map_or("", |c| c.status.as_str()).to_owned(),
                        c,
                        Role::Badge,
                    )
                    .min_w(Role::Badge.size()),
                )
                .child(
                    row()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .gap(px(6.))
                        .child(label(filename.to_owned(), MAIN, Role::Body).truncate())
                        .child(label(parent.to_owned(), MUTED, Role::Code).truncate()),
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
                    item.child(label(format!("+{}", ch.added), GREEN, Role::Number))
                        .child(label(format!("−{}", ch.deleted), RED, Role::Number))
                };
            }
        } else {
            item = item.child(
                label(filename.to_owned(), c, Role::Body)
                    .truncate()
                    .flex_1(),
            );
            if (selected && self.inspector.preview.as_ref().is_some_and(Preview::dirty))
                || (!self.inspector.drafts.is_empty()
                    && self.project.as_ref().is_some_and(|project| {
                        self.inspector
                            .drafts
                            .contains_key(&(project.root.clone(), e.path.clone()))
                    }))
            {
                item = item.child(dot(GOLD));
            }
            if let Some(ch) = change {
                item = item.child(label(ch.status.clone(), c, Role::Badge));
            }
        }
        item
    }
    pub(in crate::ui) fn inspector(
        &self,
        width: f32,
        window: &Window,
        cx: &Cx,
    ) -> impl IntoElement {
        let mut drawer = col()
            .debug_selector(|| "inspector".into())
            .relative()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(self.background_options().surface(SURFACE))
            .border_l_1()
            .border_color(rgb(BORDER));
        let count = self.project.as_ref().map_or(0, |p| p.changes.len());
        let items = [
            ("files", "文件", InspectorTab::Files),
            ("diff", "变更", InspectorTab::Diff),
            ("prompts", "提示词历史", InspectorTab::Prompts),
            ("browser", "浏览器", InspectorTab::Browser),
        ]
        .map(|(key, title, tab)| (key, title.ui_text(), tab));
        // Reserve both insets, four gaps and the refresh button. The active
        // tab can change, so budget the emphasized width for every title.
        let mut needed = px(12. + 8. + 28.);
        for (key, title, _) in &items {
            let mut tab_width = Role::Emphasis.text_width(title, window) + px(8.);
            if *key == "diff" && count > 0 {
                tab_width += Role::Number.width_for(count.ilog10() as usize + 1) + px(3.);
            }
            needed += tab_width.max(px(28.));
        }
        let compact = px(width) < needed.max(Role::Body.width_for(24) + px(54.));
        let mut tabs = row()
            .h((Role::Body.line_height() + px(16.)).max(px(44.)))
            .flex_shrink_0()
            .gap(px(2.))
            .px(px(6.))
            .border_b_1()
            .border_color(rgb(BORDER));
        for (key, title, tab) in items {
            let active = self.inspector.tab == tab;
            let tint = if active { MAIN } else { SUB };
            let symbol = if key == "prompts" { "chat" } else { key };
            tabs = tabs.child(
                self.button(key, Act::Tab(tab), cx)
                    .debug_selector(move || format!("inspector-{key}"))
                    .tooltip(layout::hint(title.clone(), None))
                    .px(px(4.))
                    .gap(px(3.))
                    .justify_center()
                    .h(Role::Body.line_height() + px(8.))
                    .min_w(px(28.))
                    .flex_auto()
                    .when(active, |b| b.bg(rgb(0x252d40)))
                    .when(compact && !active, |b| {
                        b.flex_shrink_0().child(icon(symbol, tint, 15.))
                    })
                    .when(!compact || active, |b| {
                        b.child(
                            label(
                                title,
                                tint,
                                if active { Role::Emphasis } else { Role::Body },
                            )
                            .truncate(),
                        )
                    })
                    .when(key == "diff" && count > 0, |d| {
                        d.child(label(count.to_string(), GOLD, Role::Number))
                    }),
            );
        }
        drawer = drawer.child(
            tabs.child(
                self.glyph("refresh", "reload", Act::Refresh, cx)
                    .tooltip(layout::action_hint("刷新项目", Some(Binding::Refresh), cx)),
            ),
        );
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
                                    tr!(
                                        "变更 · {0} 条待办",
                                        self.inspector.notes.iter().filter(|n| !n.resolved).count()
                                    )
                                } else {
                                    name(&p.root)
                                },
                                SUB,
                                Role::Emphasis,
                            )
                            .truncate(),
                        )
                        .child(grow())
                        .when(self.inspector.is_diff(), |d| {
                            d.child(label(format!("+{}", p.added), GREEN, Role::Number))
                                .child(label(format!("−{}", p.deleted), RED, Role::Number))
                        })
                        .when(!self.inspector.is_diff(), |d| {
                            d.child(label(p.files.len().to_string(), MUTED, Role::Number))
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
                        .child(label(title, SUB, Role::Emphasis))
                        .child(label(sub, MUTED, Role::Hint)),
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
            let hint = if self.project.as_ref().is_some_and(|p| p.truncated) {
                "列表已达上限".ui_text()
            } else if self.inspector.is_diff() {
                "相对 HEAD · 含未跟踪文件".ui_text()
            } else if self
                .inspector
                .preview
                .as_ref()
                .is_some_and(|p| p.editor.is_some())
            {
                tr!("编辑中 · {0} 保存", format!("{MOD}S")).into()
            } else {
                "本地文件 · 点击铅笔编辑".ui_text()
            };
            drawer = drawer.child(
                row()
                    .flex_shrink_0()
                    .h(px(30.))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .px(px(14.))
                    .gap(px(6.))
                    .child(icon("shield", MUTED, 12.))
                    .child(label(hint, MUTED, Role::Caption).min_w_0().truncate())
                    .child(grow())
                    .child(label(
                        self.shortcut_label(Binding::Drawer),
                        MUTED,
                        Role::Key,
                    )),
            );
        }
        drawer
    }
}
