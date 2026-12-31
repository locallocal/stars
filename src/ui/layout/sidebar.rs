use super::activity::Signal;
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
                .bg(self.background_options().surface(SIDE))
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
                            let signal = self.session_status(s).0.signal(p, s.id);
                            let selected =
                                self.on_workspace() && self.library.current == Some(s.id);
                            Sidebar::interactive(
                                self.plain_button(("rail", s.id as usize), Act::Session(s.id), cx),
                                selected,
                            )
                            .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                            .size(px(34.))
                            .relative()
                            .justify_center()
                            .when(selected, |d| d.border_1().border_color(rgb(NAV_ACCENT)))
                            .child(p.icon(16.).when(s.pid.is_none(), |logo| logo.opacity(0.55)))
                            .child(
                                div()
                                    .debug_selector(|| format!("rail-status-{}", s.id))
                                    .absolute()
                                    .bottom_0()
                                    .right_0()
                                    .rounded_full()
                                    .bg(rgb(SIDE))
                                    .p(px(1.))
                                    .child(signal.indicator(9., &self.layout.motion)),
                            )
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
        let (projects, active) = self.project_list(sidebar, cx);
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
                    .child(dot(if active > 0 { GREEN } else { MUTED })),
            )
            .child(fitted_label(tr!("{0} 个运行中", active), SUB, Role::Number));
        sidebar
            .frame(false, self.background_options())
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

    fn project_list(&self, sidebar: Sidebar, cx: &Cx) -> (Div, usize) {
        let now = self.project.as_ref();
        let mut running = 0;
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
            let sessions = panels::tree(&self.library.items, root);
            if !active && sessions.is_empty() {
                continue;
            }
            let mut group = Sidebar::section().relative().flex_shrink_0();
            if active && let Some(p) = now {
                group = group.child(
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
                    group = group.child(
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
            if !sessions.is_empty() {
                let mut branches = Vec::with_capacity(sessions.len());
                for (i, depth) in sessions {
                    let session = &self.library.items[i];
                    let (state, text) = self.session_status(session);
                    running += usize::from(state.active());
                    let signal = state.signal(preset(&session.agent), session.id);
                    branches.push((depth, signal));
                    group = group.child(self.session_row(session, depth, signal, text, cx));
                }
                group = group
                    .mb(px(SPACE))
                    .debug_selector(|| format!("project-tree-{index}"))
                    .child(connections::tree(branches, &self.layout.motion));
            }
            list = list.child(group);
        }
        if self.roots.is_empty() {
            list = list.child(Sidebar::item(
                self.plain_button("add-directory", Act::Open, cx),
                "folder",
                "打开本地目录",
                false,
            ));
        }
        (list, running)
    }

    fn session_row(
        &self,
        s: &Session,
        depth: usize,
        signal: Signal,
        state: SharedString,
        cx: &Cx,
    ) -> Div {
        let p = preset(&s.agent);
        let selected = self.on_workspace() && self.library.current == Some(s.id);
        let live = s.pid.is_some();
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
            .debug_selector(|| format!("session-row-{}", s.id))
            .ml(connections::indent(depth))
            .rounded(px(6.))
            .border_1()
            .h(connections::row_height())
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
                                .child(signal.indicator(11., &self.layout.motion))
                                .when(!relation.is_empty(), |d| {
                                    d.child(label(relation, GOLD, Role::Caption).truncate())
                                })
                                .child(
                                    label(
                                        if s.link.profile != 0 {
                                            format!(
                                                "{} · {state}",
                                                self.profile_label(s.link.profile)
                                            )
                                            .into()
                                        } else {
                                            state
                                        },
                                        SUB,
                                        Role::Caption,
                                    )
                                    .text_color(signal.ink)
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
