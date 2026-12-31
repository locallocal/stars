use super::navigation::{GAP, ICON, INSET, ROW, SPACE};
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::ui::settings::shortcuts::Binding;

impl Workspace {
    pub(super) fn sidebar_panel(
        &self,
        wide: bool,
        width: f32,
        height: f32,
        cx: &Cx,
    ) -> impl IntoElement {
        let new_active = self.on_workspace()
            && self.library.current.is_none()
            && self.inspector.preview.is_none();
        let new_session = self
            .plain_button("new-session", Act::New, cx)
            .debug_selector(|| "sidebar-first".into());
        let observatory = self
            .plain_button("observatory", Act::Dashboard, cx)
            .debug_selector(|| "nav-observatory".into());
        if !wide {
            let base = col()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .bg(rgb(SIDE))
                .border_r_1()
                .border_color(rgb(BORDER));
            return base.child(
                col()
                    .id("compact-nav")
                    .size_full()
                    .overflow_y_scroll()
                    .items_center()
                    .pt(px(17.))
                    .gap(px(7.))
                    .child(icon("logo", NAV_ACCENT, 22.))
                    .child(self.navigation(None, cx))
                    .child(self.nav_glyph("open-folder", "folder", Act::Open, cx))
                    .child(Sidebar::rail_item(
                        new_session,
                        "plus",
                        "新建会话",
                        new_active,
                    ))
                    .child(Sidebar::rail_item(
                        observatory,
                        "activity",
                        "观星台",
                        self.obs.visible,
                    ))
                    .child(self.nav_glyph(
                        "stars-accounts",
                        "profile",
                        Act::Modal(Dialog::Profiles),
                        cx,
                    ))
                    .child(self.nav_glyph("jump", "search", Act::Modal(Dialog::Jump), cx))
                    .child(self.nav_glyph("diff-rail", "diff", Act::Tab(InspectorTab::Diff), cx))
                    .child(col().flex_shrink_0().gap(px(8.)).children(
                        self.library.items.iter().map(|s| {
                            let p = preset(&s.agent);
                            let selected =
                                self.on_workspace() && self.library.current == Some(s.id);
                            Sidebar::interactive(
                                self.plain_button(("rail", s.id as usize), Act::Session(s.id), cx),
                                selected,
                            )
                            .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                            .size(px(34.))
                            .justify_center()
                            .when(selected, |d| d.border_1().border_color(rgb(NAV_ACCENT)))
                            .child(p.icon(16.).when(s.pid.is_none(), |logo| logo.opacity(0.55)))
                        }),
                    ))
                    .child(grow())
                    .child(
                        self.nav_glyph("run-rail", "activity", Act::Cycle, cx)
                            .mb(px(12.)),
                    ),
            );
        }
        let sidebar = Sidebar::new(width);
        let search = Sidebar::search(
            self.plain_button("quick-search", Act::Modal(Dialog::Jump), cx),
            "快速跳转".ui_text(),
            false,
        );
        let new_session = Sidebar::item(new_session, "plus", "新建会话", new_active);
        let observatory = Sidebar::item(observatory, "activity", "观星台", self.obs.visible);
        let nav = Sidebar::section()
            .flex_shrink_0()
            .child(sidebar.with_shortcut(new_session, self.shortcut_label(Binding::New)))
            .child(sidebar.with_shortcut(observatory, self.shortcut_label(Binding::Dashboard)))
            .child(self.navigation(Some(sidebar), cx))
            .child(Sidebar::divider())
            .child(
                row()
                    .h(px(ROW))
                    .flex_shrink_0()
                    .px(px(7.))
                    .gap(px(7.))
                    .child(label("项目", SUB, Role::Emphasis))
                    .child(tag(self.roots.len().to_string()))
                    .child(grow())
                    .child(self.nav_glyph("open", "plus", Act::Open, cx)),
            );
        // Keep the project list independently scrollable if it has room for
        // several rows. On shorter windows all navigation scrolls together.
        let projects = self.project_list(sidebar, cx);
        let content = if height >= 780. {
            Sidebar::section()
                .min_h_0()
                .flex_1()
                .child(nav)
                .child(
                    projects
                        .id("project-list")
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll(),
                )
                .into_any_element()
        } else {
            Sidebar::section()
                .id("workspace-nav")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(nav)
                .child(projects.flex_shrink_0())
                .into_any_element()
        };
        let running = Sidebar::footer(self.plain_button("cycle", Act::Cycle, cx))
            .child(
                row()
                    .w(px(ICON))
                    .flex_shrink_0()
                    .justify_center()
                    .child(dot(if self.library.running() > 0 {
                        GREEN
                    } else {
                        MUTED
                    })),
            )
            .child(fitted_label(
                tr!("{0} 个运行中", self.library.running()),
                SUB,
                Role::Number,
            ));
        sidebar
            .frame(false)
            .child(
                sidebar.brand("工作区").child(
                    self.nav_glyph("accounts", "profile", Act::Modal(Dialog::Profiles), cx)
                        .tooltip(navigation::hint("账号与配额".ui_text(), None)),
                ),
            )
            .child(sidebar.with_shortcut(search, self.shortcut_label(Binding::Jump)))
            .child(content)
            .child(sidebar.with_shortcut(running, self.shortcut_label(Binding::Cycle)))
    }

    fn project_list(&self, sidebar: Sidebar, cx: &Cx) -> Div {
        let now = self.project.as_ref();
        let mut list = Sidebar::section();
        for (index, root) in self.roots.iter().enumerate() {
            let active = now.is_some_and(|p| &p.root == root);
            let root_name: SharedString = name(root).into();
            let selected = active && self.on_workspace();
            let mut title = Sidebar::interactive(
                self.plain_button(("project", index), Act::Inspect(root.clone()), cx),
                false,
            )
            .tooltip(navigation::hint(root_name.clone(), None))
            .min_w_0()
            .flex_1()
            .h(px(ROW))
            .gap(px(7.))
            .overflow_hidden()
            .child(Sidebar::symbol(
                if active { "down" } else { "right" },
                false,
                12.,
            ))
            .child(Sidebar::symbol("folder", selected, ICON))
            .child(fitted_label(
                root_name,
                if active { MAIN } else { SUB },
                Role::Emphasis,
            ));
            if let Some(p) = now.filter(|p| {
                active && p.is_git && !sidebar.compact && (p.added > 0 || p.deleted > 0)
            }) {
                let added = format!("+{}", p.added);
                let removed = format!("−{}", p.deleted);
                if Role::Number.width_for(added.len() + removed.chars().count())
                    < px(sidebar.width * 0.32)
                {
                    title = title
                        .child(label(added, GREEN, Role::Number).flex_shrink_0())
                        .child(label(removed, RED, Role::Number).flex_shrink_0());
                }
            }
            list = list.child(
                row()
                    .group("proj")
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .when(selected, |r| r.bg(rgb(RAISED)))
                    .child(title)
                    .child(
                        Sidebar::interactive(
                            self.plain_button(
                                ("remove", index),
                                Act::Modal(Dialog::Remove(root.clone())),
                                cx,
                            ),
                            false,
                        )
                        .invisible()
                        .group_hover("proj", |b| b.visible())
                        .size(px(23.))
                        .px_0()
                        .justify_center()
                        .child(Sidebar::symbol("x", false, 12.)),
                    ),
            );
            if active && let Some(p) = now {
                list = list.child(
                    Sidebar::interactive(
                        self.plain_button(
                            "show-changes",
                            Act::Tab(if p.is_git {
                                InspectorTab::Diff
                            } else {
                                InspectorTab::Files
                            }),
                            cx,
                        ),
                        false,
                    )
                    .ml(px(INSET))
                    .h(px(ROW))
                    .gap(px(GAP))
                    .child(Sidebar::symbol("diff", false, ICON))
                    .tooltip(navigation::hint("文件与变更".ui_text(), None))
                    .child(fitted_label("文件与变更", SUB, Role::Body))
                    .child(tag(p.changes.len().to_string())),
                );
                if p.is_git {
                    list = list.child(
                        Sidebar::interactive(
                            self.plain_button("wt-quick", Act::Modal(Dialog::Create), cx),
                            false,
                        )
                        .ml(px(INSET))
                        .h(px(ROW))
                        .gap(px(GAP))
                        .child(Sidebar::symbol("branch", false, ICON))
                        .tooltip(navigation::hint("新建工作树".ui_text(), None))
                        .child(fitted_label("新建工作树", SUB, Role::Body))
                        .child(Sidebar::symbol("plus", false, 12.)),
                    );
                }
            }
            let mut group = col()
                .ml(px(INSET))
                .pl(px(11.))
                .mb(px(SPACE))
                .border_l_1()
                .border_color(rgb(LINE))
                .gap(px(SPACE))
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
            list = list.child(Sidebar::item(
                self.plain_button("add-directory", Act::Open, cx),
                "folder",
                "打开本地目录",
                false,
            ));
        }
        list
    }

    fn session_row(&self, s: &Session, depth: usize, cx: &Cx) -> Div {
        let p = preset(&s.agent);
        let selected = self.on_workspace() && self.library.current == Some(s.id);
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
            .rounded(px(6.))
            .border_1()
            .h((Role::Body.line_height() + Role::Caption.line_height() + px(14.)).max(px(54.)))
            .flex_shrink_0()
            .border_color(rgb(if selected { NAV_ACCENT } else { BORDER }))
            .bg(rgb(SURFACE))
            .when(selected, |d| d.bg(Sidebar::selection()))
            .child(
                Sidebar::interactive(
                    self.plain_button(
                        ("session", s.id as usize),
                        if !live && s.metrics.transcript.is_some() {
                            Act::History(s.id)
                        } else {
                            Act::Session(s.id)
                        },
                        cx,
                    ),
                    selected,
                )
                .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(10.))
                .child(p.icon(ICON).when(!live, |logo| logo.opacity(0.55)))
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
                Sidebar::interactive(
                    self.plain_button(("stop", s.id as usize), Act::Close(Some(s.id)), cx),
                    false,
                )
                .size(px(22.))
                .mr(px(4.))
                .px_0()
                .justify_center()
                .child(Sidebar::symbol("x", false, 12.)),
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
