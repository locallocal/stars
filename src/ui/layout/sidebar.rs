use super::*;
use crate::ui::settings::shortcuts::Binding;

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
            return base.child(
                col()
                    .id("compact-nav")
                    .size_full()
                    .overflow_y_scroll()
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
                    .child(col().flex_shrink_0().gap(px(8.)).children(
                        self.library.items.iter().map(|s| {
                            let p = preset(&s.agent);
                            self.button(("rail", s.id as usize), Act::Session(s.id), cx)
                                .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                                .size(px(34.))
                                .justify_center()
                                .when(self.library.current == Some(s.id), |d| {
                                    d.bg(rgb(RAISED)).border_1().border_color(rgb(GOLD))
                                })
                                .child(p.icon(16.).when(s.pid.is_none(), |logo| logo.opacity(0.55)))
                        }),
                    ))
                    .child(grow())
                    .child(
                        self.glyph("run-rail", "activity", Act::Cycle, cx)
                            .mb(px(12.)),
                    ),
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
                    label(name(root), if active { MAIN } else { SUB }, Role::Emphasis)
                        .truncate()
                        .flex_1(),
                );
            if let Some(p) = now.filter(|p| active && p.is_git) {
                title = title
                    .child(label(format!("+{}", p.added), GREEN, Role::Number))
                    .child(label(format!("−{}", p.deleted), RED, Role::Number));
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
                    .child(label("文件与变更", SUB, Role::Body).truncate())
                    .child(grow())
                    .child(tag(p.changes.len().to_string())),
                );
                if p.is_git {
                    list = list.child(
                        self.button("wt-quick", Act::Modal(Dialog::Create), cx)
                            .ml(px(18.))
                            .child(icon("branch", MUTED, 14.))
                            .child(label("新建工作树", SUB, Role::Body).truncate())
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
                    .child(label("打开本地目录", SUB, Role::Body)),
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
                        .min_w_0()
                        .child(label("Stars", MAIN, Role::Page))
                        .child(label("每个 Agent，各在其位", MUTED, Role::Caption).truncate()),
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
                        .child(label("新建会话", MAIN, Role::Emphasis).truncate())
                        .child(grow())
                        .child(label(self.shortcut_label(Binding::New), SUB, Role::Key)),
                )
                .child(
                    row()
                        .gap(px(3.))
                        .child(
                            self.button("observatory", Act::Dashboard, cx)
                                .flex_1()
                                .child(icon("activity", BLUE, 16.))
                                .child(label("观星台", MAIN, Role::Body).truncate())
                                .child(grow())
                                .when(Role::Body.size() <= px(16.), |d| {
                                    d.child(label(
                                        self.shortcut_label(Binding::Dashboard),
                                        MUTED,
                                        Role::Key,
                                    ))
                                }),
                        )
                        .child(self.glyph("accounts", "profile", Act::Modal(Dialog::Profiles), cx)),
                )
                .child(self.navigation(false, cx))
                .child(
                    self.button("quick-search", Act::Modal(Dialog::Jump), cx)
                        .h(px(32.))
                        .child(icon("search", SUB, 15.))
                        .child(label("快速跳转", SUB, Role::Body).truncate())
                        .child(grow())
                        .child(label(self.shortcut_label(Binding::Jump), MUTED, Role::Key)),
                ),
        )
        .child(
            row()
                .h(px(46.))
                .flex_shrink_0()
                .px(px(16.))
                .gap(px(7.))
                .child(label("项目", SUB, Role::Emphasis))
                .child(label(self.roots.len().to_string(), MUTED, Role::Number))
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
                        .child(label(
                            tr!("{0} 个运行中", self.library.running()),
                            SUB,
                            Role::Number,
                        ))
                        .child(grow())
                        .child(keycap(self.shortcut_label(Binding::Cycle))),
                ),
        )
    }

    fn session_row(&self, s: &Session, depth: usize, cx: &Cx) -> Div {
        let p = preset(&s.agent);
        let selected = self.library.current == Some(s.id);
        let live = s.pid.is_some();
        let (state, color) = session_status(s);
        let relation = match (s.link.parent, s.link.kind.as_str()) {
            (Some(n), "handoff") => tr!("接棒 #{0}", n),
            (Some(n), "review") => tr!("审查 #{0}", n),
            (Some(n), "fork") => tr!("分叉 #{0}", n),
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

        row()
            .ml(px(depth.min(3) as f32 * 9.))
            .rounded(px(8.))
            .border_1()
            .h((Role::Body.line_height() + Role::Caption.line_height() + px(14.)).max(px(54.)))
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
                .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(10.))
                .child(p.icon(17.).when(!live, |logo| logo.opacity(0.55)))
                .child(
                    col()
                        .gap(px(3.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap(px(7.))
                                .child(
                                    label(
                                        p.name,
                                        if live { MAIN } else { SUB },
                                        if selected { Role::Emphasis } else { Role::Body },
                                    )
                                    .truncate(),
                                )
                                .child(label(format!("#{}", s.id), MUTED, Role::Key))
                                .when_some(self.hosts.name(s.id), |row, host| {
                                    row.child(
                                        label(cut(host.as_str(), 14), BLUE, Role::Caption)
                                            .truncate(),
                                    )
                                }),
                        )
                        .child(
                            row()
                                .gap(px(6.))
                                .child(dot(color))
                                .when(!relation.is_empty(), |d| {
                                    d.child(label(relation, GOLD, Role::Caption).truncate())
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
                                        Role::Caption,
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

// Match only statuses produced by the telemetry adapters. A host may supply
// other text that should be displayed verbatim.
fn session_status(s: &Session) -> (String, u32) {
    if let Some(code) = s.exit {
        return (
            tr!("已退出 · {0}", code),
            if code != 0 { RED } else { MUTED },
        );
    }
    let (status, color) = match s.metrics.status.as_str() {
        _ if s.pid.is_none() => ("休眠 · 点击重启", MUTED),
        "" | "运行中" => ("运行中", GREEN),
        "等待输入" => ("等待输入", GOLD),
        "输出中" => ("输出中", BLUE),
        "执行中" => ("执行中", GREEN),
        "空闲" => ("空闲", GREEN),
        "思考中" => ("思考中", GREEN),
        "出错" => ("出错", GREEN),
        "命令失败" => ("命令失败", GREEN),
        _ => return (s.metrics.status.clone(), GREEN),
    };
    (status.ui_text().to_string(), color)
}
