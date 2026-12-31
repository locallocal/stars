use super::*;

impl Workspace {
    pub(super) fn sidebar_panel(&self, wide: bool, width: f32, cx: &Cx) -> impl IntoElement {
        let base = col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(BORDER));
        if !wide {
            return base
                .items_center()
                .pt(px(17.))
                .gap(px(7.))
                .child(icon("logo", GOLD, 22.))
                .child(self.navigation(true, cx))
                .child(self.glyph("open-folder", "folder", Act::Open, cx))
                .child(self.glyph("agent", "plus", Act::New, cx))
                .child(self.glyph("stars-obs", "activity", Act::Dashboard, cx))
                .child(self.glyph(
                    "stars-accounts",
                    "profile",
                    Act::Modal(Dialog::Profiles),
                    cx,
                ))
                .child(self.glyph("jump", "search", Act::Modal(Dialog::Jump), cx))
                .child(self.glyph("diff-rail", "diff", Act::Tab(InspectorTab::Diff), cx))
                .child(
                    col()
                        .id("rail")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .gap(px(8.))
                        .children(self.library.items.iter().map(|s| {
                            let p = preset(&s.agent);
                            self.button(("rail", s.id as usize), Act::Session(s.id), cx)
                                .on_drag(panes::Tab(s.id), |t, _, _, cx| cx.new(|_| *t))
                                .size(px(34.))
                                .justify_center()
                                .when(self.library.current == Some(s.id), |d| {
                                    d.bg(rgb(RAISED)).border_1().border_color(rgb(GOLD))
                                })
                                .child(icon(
                                    p.id,
                                    if s.pid.is_some() { p.color } else { MUTED },
                                    16.,
                                ))
                        })),
                )
                .child(
                    self.glyph("run-rail", "activity", Act::Cycle, cx)
                        .mb(px(12.)),
                );
        }
        let now = self.project.as_ref();
        let mut list = col()
            .id("project-list")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .px(px(11.))
            .gap(px(4.));
        for (index, root) in self.roots.iter().enumerate() {
            let active = now.is_some_and(|p| &p.root == root);
            let mut title = self
                .button(("project", index), Act::Inspect(root.clone()), cx)
                .min_w_0()
                .flex_1()
                .h(px(33.))
                .gap(px(7.))
                .overflow_hidden()
                .child(icon(if active { "down" } else { "right" }, MUTED, 12.))
                .child(icon("folder", if active { GOLD } else { SUB }, 15.))
                .child(
                    label(name(root), if active { MAIN } else { SUB }, 13.)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .flex_1(),
                );
            if let Some(p) = now.filter(|p| active && p.is_git) {
                title = title
                    .child(mono(format!("+{}", p.added), GREEN, 10.))
                    .child(mono(format!("−{}", p.deleted), RED, 10.));
            }
            list = list.child(
                row()
                    .group("proj")
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .when(active, |r| r.bg(rgb(RAISED)))
                    .child(title)
                    .child(
                        self.button(
                            ("remove", index),
                            Act::Modal(Dialog::Remove(root.clone())),
                            cx,
                        )
                        .invisible()
                        .group_hover("proj", |b| b.visible())
                        .size(px(23.))
                        .px_0()
                        .justify_center()
                        .child(icon("x", MUTED, 12.)),
                    ),
            );
            if active && let Some(p) = now {
                list = list.child(
                    self.button(
                        "show-changes",
                        Act::Tab(if p.is_git {
                            InspectorTab::Diff
                        } else {
                            InspectorTab::Files
                        }),
                        cx,
                    )
                    .ml(px(18.))
                    .gap(px(8.))
                    .child(icon("diff", SUB, 14.))
                    .child(label("Files & Diff", SUB, 12.))
                    .child(grow())
                    .child(tag(p.changes.len().to_string())),
                );
                if p.is_git {
                    list = list.child(
                        self.button("wt-quick", Act::Modal(Dialog::Create), cx)
                            .ml(px(18.))
                            .child(icon("branch", MUTED, 14.))
                            .child(label("新建工作树", SUB, 12.))
                            .child(grow())
                            .child(icon("plus", MUTED, 12.)),
                    );
                }
            }
            let mut group = col()
                .ml(px(14.))
                .pl(px(11.))
                .mt(px(2.))
                .mb(px(6.))
                .border_l_1()
                .border_color(rgb(LINE))
                .gap(px(5.))
                .flex_shrink_0();
            let sessions = panels::tree(&self.library.items, root);
            if !sessions.is_empty() {
                for (i, depth) in sessions {
                    group = group.child(self.session_row(&self.library.items[i], depth, cx));
                }
                list = list.child(group);
            }
        }
        if self.roots.is_empty() {
            list = list.child(
                self.button("add-directory", Act::Open, cx)
                    .child(icon("folder", SUB, 15.))
                    .child(label("打开本地目录", SUB, 13.)),
            );
        }
        base.child(
            row()
                .px(px(19.))
                .h(px(80.))
                .flex_shrink_0()
                .gap(px(11.))
                .child(icon("logo", GOLD, 30.))
                .child(
                    col()
                        .child(
                            label("Stars", MAIN, 20.)
                                .line_height(px(26.))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(label("Every agent in orbit", MUTED, 11.)),
                ),
        )
        .child(
            col()
                .px(px(13.))
                .gap(px(5.))
                .pb(px(15.))
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    self.button("new-session", Act::New, cx)
                        .bg(rgb(0x202738))
                        .h(px(34.))
                        .child(icon("plus", GOLD, 16.))
                        .child(label("新建会话", MAIN, 13.))
                        .child(grow())
                        .child(mono(format!("{MOD}N"), SUB, 11.)),
                )
                .child(
                    row()
                        .gap(px(3.))
                        .child(
                            self.button("observatory", Act::Dashboard, cx)
                                .flex_1()
                                .child(icon("activity", BLUE, 16.))
                                .child(label("观星台", MAIN, 13.))
                                .child(grow())
                                .child(mono("Observatory", MUTED, 10.)),
                        )
                        .child(self.glyph("accounts", "profile", Act::Modal(Dialog::Profiles), cx)),
                )
                .child(self.navigation(false, cx))
                .child(
                    self.button("quick-search", Act::Modal(Dialog::Jump), cx)
                        .h(px(32.))
                        .child(icon("search", SUB, 15.))
                        .child(label("快速跳转", SUB, 13.))
                        .child(grow())
                        .child(mono(format!("{MOD}K"), MUTED, 11.)),
                ),
        )
        .child(
            row()
                .h(px(46.))
                .flex_shrink_0()
                .px(px(16.))
                .gap(px(7.))
                .child(label("项目", SUB, 12.))
                .child(mono(self.roots.len().to_string(), MUTED, 11.))
                .child(grow())
                .child(self.glyph("open", "plus", Act::Open, cx)),
        )
        .child(list)
        .child(
            row()
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(BORDER))
                .px(px(12.))
                .h(px(45.))
                .child(
                    self.button("cycle", Act::Cycle, cx)
                        .flex_1()
                        .child(dot(if self.library.running() > 0 {
                            GREEN
                        } else {
                            MUTED
                        }))
                        .child(mono(
                            format!("{} {}", self.library.running(), "Running".ui_text()),
                            SUB,
                            12.,
                        ))
                        .child(grow())
                        .child(tag(format!("{MOD}."))),
                ),
        )
    }

    fn session_row(&self, s: &Session, depth: usize, cx: &Cx) -> Div {
        let p = preset(&s.agent);
        let selected = self.library.current == Some(s.id);
        let live = s.pid.is_some();
        let state = if let Some(code) = s.exit {
            format!("{} · {code}", "已退出".ui_text())
        } else if !live {
            "休眠 · 点击重启".into()
        } else if s.metrics.status.is_empty() {
            "运行中".into()
        } else {
            s.metrics.status.clone()
        };
        let relation = match (s.link.parent, s.link.kind.as_str()) {
            (Some(n), "handoff") => format!("{} #{n}", "接棒".ui_text()),
            (Some(n), "review") => format!("{} #{n}", "审查".ui_text()),
            (Some(n), "fork") => format!("{} #{n}", "分叉".ui_text()),
            _ if self
                .library
                .items
                .iter()
                .any(|c| c.link.parent == Some(s.id) && c.link.kind == "handoff") =>
            {
                "已交棒".ui_text().to_string()
            }
            _ => String::new(),
        };
        let color = if state == "等待输入" {
            GOLD
        } else if state == "输出中" {
            BLUE
        } else if s.exit.is_some_and(|c| c != 0) {
            RED
        } else if live {
            GREEN
        } else {
            MUTED
        };
        let state = crate::extensions::locale::translate(&state).unwrap_or(state);

        row()
            .ml(px(depth.min(3) as f32 * 9.))
            .rounded(px(8.))
            .border_1()
            .h(px(54.))
            .flex_shrink_0()
            .border_color(rgb(if selected { 0x855e29 } else { BORDER }))
            .bg(rgb(if selected { 0x211e1d } else { SURFACE }))
            .child(
                self.button(
                    ("session", s.id as usize),
                    if !live && s.metrics.transcript.is_some() {
                        Act::History(s.id)
                    } else {
                        Act::Session(s.id)
                    },
                    cx,
                )
                .on_drag(panes::Tab(s.id), |t, _, _, cx| cx.new(|_| *t))
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(10.))
                .child(icon(p.id, if live { p.color } else { MUTED }, 17.))
                .child(
                    col()
                        .gap(px(3.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap(px(7.))
                                .child(label(p.name, if live { MAIN } else { SUB }, 13.).truncate())
                                .child(mono(format!("#{}", s.id), MUTED, 10.))
                                .when_some(self.hosts.name(s.id), |row, host| {
                                    row.child(label(cut(host, 14), BLUE, 10.).truncate())
                                }),
                        )
                        .child(
                            row()
                                .gap(px(6.))
                                .child(dot(color))
                                .when(!relation.is_empty(), |d| {
                                    d.child(label(relation, GOLD, 10.))
                                })
                                .child(
                                    label(
                                        if !live && s.metrics.transcript.is_some() {
                                            "休眠 · 回看".ui_text().to_string()
                                        } else if s.link.profile != 0 {
                                            format!(
                                                "{} · {state}",
                                                self.profile_label(s.link.profile)
                                            )
                                        } else {
                                            state
                                        },
                                        SUB,
                                        11.,
                                    )
                                    .truncate(),
                                ),
                        ),
                ),
            )
            .child(
                self.button(("stop", s.id as usize), Act::Close(Some(s.id)), cx)
                    .size(px(22.))
                    .mr(px(4.))
                    .px_0()
                    .justify_center()
                    .child(icon("x", MUTED, 12.)),
            )
    }
}
