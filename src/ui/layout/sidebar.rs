use super::activity::Signal;
use super::navigation::{GAP, GLYPH_BUTTON, ICON, INSET, ROW, SPACE};
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::ui::settings::shortcuts::Binding;
use unicode_width::UnicodeWidthStr;

const FOOTER_GAP: f32 = 5.;

fn session_action(s: &Session) -> Act {
    if s.pid.is_none() && s.metrics.transcript.is_some() {
        Act::History(s.id)
    } else {
        Act::Session(s.id)
    }
}

impl Workspace {
    fn new_session_link(&self, cx: &Cx) -> Stateful<Div> {
        let new_active = self.on_workspace()
            && self.library.current.is_none()
            && self.inspector.preview.is_none();
        let new_session = self
            .plain_button("new-session", Act::New, cx)
            .debug_selector(|| "new-temp-session".into());
        Sidebar::item(new_session, "plus", "新建临时会话", new_active)
    }

    pub(super) fn sidebar_panel(&self, wide: bool, width: f32, height: f32, cx: &Cx) -> Div {
        let sidebar = Sidebar::new(width);
        if !wide {
            return self.rail_navigation(sidebar, cx);
        }
        let switch = self
            .sidebar_switch("toggle-rail", Act::ToggleRail, false, cx)
            .tooltip(navigation::hint("切为图标栏".ui_text(), None));
        let controls = [
            Sidebar::glyph(
                self.plain_button("observatory", Act::Dashboard, cx),
                "activity",
                self.obs.visible,
            )
            .debug_selector(|| "nav-observatory".into())
            .tooltip(navigation::hint(
                "用量与监控".ui_text(),
                Some(self.shortcut_label(Binding::Dashboard)),
            )),
            self.settings_button(cx),
            switch,
        ];
        let cycle = self.shortcut_label(Binding::Cycle);
        let search = Sidebar::search(
            self.plain_button("quick-search", Act::Modal(Dialog::Jump), cx),
            "快速搜索".ui_text(),
            false,
        );
        let active = self
            .library
            .items
            .iter()
            .filter(|s| self.session_activity(s).active())
            .count();
        let count = self
            .roots
            .iter()
            .filter(|r| self.workspace.project_root(r) == r.as_path())
            .count();
        let mut nav = Sidebar::section().id("workspace-nav").child(
            self.section_header(1, "项目", count, cx)
                .debug_selector(|| "sidebar-first".into()),
        );
        if self.workspace.open(1) {
            nav = nav.child(self.project_list(sidebar, cx).flex_shrink_0());
        }
        nav = nav.child(Sidebar::divider()).child(self.section_header(
            2,
            "助手",
            self.bots.count(),
            cx,
        ));
        if self.workspace.open(2) {
            for bot in self.bots.assistants() {
                let id = bot.id;
                let queued = self.bots.queue_len(id);
                let busy = self.bots.busy(id);
                let action = if busy || queued > 0 || !bot.enabled {
                    bots::Action::Queue(id)
                } else {
                    bots::Action::Run(id)
                };
                nav = nav.child(
                    Sidebar::interactive(
                        self.plain_button(("workspace-bot", id as usize), Act::Bots(action), cx),
                        false,
                    )
                    .ml(px(INSET))
                    .h(px(ROW))
                    .min_w_0()
                    .child(preset(&bot.agent).icon(ICON))
                    .child(fitted_label(
                        bot.name.clone(),
                        if bot.enabled { MAIN } else { MUTED },
                        Role::Body,
                    ))
                    .when(queued > 0, |d| d.child(tag(queued.to_string())))
                    .child(dot(if busy {
                        GREEN
                    } else if bot.enabled {
                        BLUE
                    } else {
                        MUTED
                    })),
                );
            }
        }
        nav = nav.child(Sidebar::divider()).child(self.section_header(
            4,
            "运行环境",
            self.hosts.configs().len() + 1,
            cx,
        ));
        if self.workspace.open(4) {
            let local = "本机".ui_text();
            for (id, title) in std::iter::once((None, local.as_str())).chain(
                self.hosts
                    .configs()
                    .iter()
                    .map(|h| (Some(h.id), h.name.as_str())),
            ) {
                let (status, ink) = self.host_status(id);
                nav = nav.child(
                    Sidebar::interactive(
                        self.plain_button(
                            ("workspace-host", id.unwrap_or(0) as usize),
                            Act::Hosts(hosts::Action::Select(id)),
                            cx,
                        ),
                        false,
                    )
                    .tooltip(navigation::hint(status.ui_text(), None))
                    .ml(px(INSET))
                    .h(px(ROW))
                    .min_w_0()
                    .child(Sidebar::symbol(
                        if id.is_none() {
                            "terminal"
                        } else {
                            "host-rack"
                        },
                        false,
                        ICON,
                    ))
                    .child(fitted_label(title.to_owned(), MAIN, Role::Body))
                    .child(dot(ink)),
                );
            }
        }
        let content = scrollbars::vertical_viewport(
            nav,
            if height >= 780. {
                &self.layout.project_scroll
            } else {
                &self.layout.navigation_scroll
            },
            cx,
        );
        let running_width =
            width - 2. * INSET - 1. - controls.len() as f32 * (GLYPH_BUTTON + FOOTER_GAP);
        sidebar
            .frame(false, self.background_options())
            .child(sidebar.brand("工作区", &self.layout.logo))
            .child(sidebar.with_shortcut(search, self.shortcut_label(Binding::Jump)))
            .child(content)
            .child(
                row()
                    .debug_selector(|| "sidebar-footer".into())
                    .h(px(ROW))
                    .w_full()
                    .flex_none()
                    .gap(px(FOOTER_GAP))
                    .child(self.running_button(active, running_width, cycle, cx))
                    .children(controls),
            )
    }

    fn section_header(
        &self,
        section: u8,
        title: &'static str,
        count: usize,
        cx: &Cx,
    ) -> Stateful<Div> {
        let (symbol, selected, action, add) = match section {
            1 => (
                "folder",
                false,
                Act::Space(spaces::Action::Fold(1)),
                Act::Open,
            ),
            2 => (
                "bots",
                self.deck == Some(Deck::Bots),
                Act::Bots(bots::Action::Home),
                Act::Bots(bots::Action::New),
            ),
            _ => (
                "hosts",
                self.deck == Some(Deck::Hosts),
                Act::Deck(Some(Deck::Hosts)),
                Act::Hosts(hosts::Action::New),
            ),
        };
        let open = self.workspace.open(section);
        Sidebar::interactive(
            row()
                .id(("section", section as usize))
                .h(px(ROW))
                .flex_none()
                .rounded(px(6.))
                .gap(px(2.)),
            selected,
        )
        .child(
            self.plain_button(
                ("fold-section", section as usize),
                Act::Space(spaces::Action::Fold(section)),
                cx,
            )
            .w(px(22.))
            .px_0()
            .justify_center()
            .child(Sidebar::symbol(
                if open { "down" } else { "right" },
                false,
                12.,
            )),
        )
        .child(
            self.plain_button(("section-link", section as usize), action, cx)
                .debug_selector(move || format!("nav-{symbol}"))
                .h(px(ROW))
                .min_w_0()
                .flex_1()
                .px(px(3.))
                .child(Sidebar::symbol(symbol, selected, ICON))
                .child(fitted_label(
                    title,
                    if selected { NAV_ACCENT } else { MAIN },
                    Role::Emphasis,
                ))
                .child(tag(count.to_string())),
        )
        .child(self.nav_glyph(
            match section {
                1 => "open",
                2 => "add-bot",
                _ => "add-host",
            },
            "plus",
            add,
            cx,
        ))
    }

    fn running_button(
        &self,
        active: usize,
        width: f32,
        shortcut: String,
        cx: &Cx,
    ) -> Stateful<Div> {
        // Leave room for the localized count before showing the keycap.
        // On narrow sidebars keep the number and put the full status in the hint.
        const GAP: f32 = 6.;
        const PAD: f32 = 5.;
        let available = px(width - 2. * PAD - 6. - GAP); // status dot
        let status = tr!("{0} 个运行中", active);
        let label_width = Role::Number.width_for(status.width());
        let key_width = Role::Key.width_for(shortcut.width()) + px(12. + GAP);
        let action = "切换活跃会话".ui_text();
        let (text, hint) = if available >= label_width {
            (status, action)
        } else {
            (active.to_string(), format!("{action} · {status}").into())
        };
        Sidebar::interactive(
            Sidebar::control(self.plain_button("cycle", Act::Cycle, cx)),
            false,
        )
        .debug_selector(|| "cycle-sessions".into())
        .tooltip(navigation::hint(hint, Some(shortcut.clone())))
        .flex_1()
        .px(px(PAD))
        .gap(px(GAP))
        .child(dot(if active > 0 { GREEN } else { MUTED }))
        .child(fitted_label(text, SUB, Role::Number).debug_selector(|| "cycle-label".into()))
        .when(available >= label_width + key_width, |d| {
            d.child(
                keycap(shortcut)
                    .debug_selector(|| "cycle-shortcut".into())
                    .flex_none(),
            )
        })
    }

    // Only workspace sections belong on the rail. Project actions and
    // sessions are built when the full sidebar is visible.
    fn rail_navigation(&self, sidebar: Sidebar, cx: &Cx) -> Div {
        let selected = match self.deck {
            _ if self.obs.visible => None,
            Some(Deck::Bots) => Some("bots"),
            Some(Deck::Hosts) => Some("hosts"),
            _ => Some("folder"),
        };
        let mut rail = sidebar
            .frame(false, self.background_options())
            .debug_selector(|| "compact-nav".into())
            .items_center()
            .px_0()
            .pt(px(10.))
            .gap(px(6.));
        for (symbol, title, action) in [
            ("folder", "项目", Act::ShowProjects),
            ("bots", "助手", Act::Bots(bots::Action::Home)),
            ("hosts", "运行环境", Act::Deck(Some(Deck::Hosts))),
        ] {
            let button = self
                .plain_button(symbol, action, cx)
                .debug_selector(move || format!("nav-{symbol}"));
            rail = rail.child(Sidebar::rail_item(
                button,
                symbol,
                title,
                selected == Some(symbol),
            ));
        }
        rail
    }

    fn project_list(&self, sidebar: Sidebar, cx: &Cx) -> Div {
        let now = self.project.as_ref();
        let mut list = Sidebar::section();
        let mut sessions_by_project: HashMap<&Path, Vec<usize>> = HashMap::new();
        for (index, session) in self.library.items.iter().enumerate() {
            sessions_by_project
                .entry(self.workspace.project_root(&session.root))
                .or_default()
                .push(index);
        }
        for (index, root) in self
            .roots
            .iter()
            .filter(|root| self.workspace.project_root(root) == root.as_path())
            .enumerate()
        {
            let active = now.is_some_and(|p| self.workspace.project_root(&p.root) == root);
            let indices = sessions_by_project
                .remove(root.as_path())
                .unwrap_or_default();
            let expanded =
                (active || !indices.is_empty()) && !self.layout.collapsed_projects.contains(root);
            let toggle = if active || !indices.is_empty() {
                Act::ToggleProject(root.clone())
            } else {
                Act::Inspect(root.clone())
            };
            let root_name: SharedString = self.workspace.project_name(root).into();
            let selected = active
                && (self.on_workspace()
                    || matches!(
                        self.deck,
                        Some(
                            Deck::Tasks | Deck::ProjectBot | Deck::Runs | Deck::Race | Deck::Issues
                        )
                    ));
            let mut title = self
                .plain_button(("project", index), Act::Inspect(root.clone()), cx)
                .tooltip(navigation::hint(root_name.clone(), None))
                .min_w_0()
                .flex_1()
                .h(px(ROW))
                .pl_0()
                .gap(px(7.))
                .overflow_hidden()
                .child(
                    if self
                        .workspace
                        .catalog
                        .projects
                        .get(root)
                        .is_some_and(|p| p.pinned)
                    {
                        icon("folder", GOLD, ICON)
                    } else {
                        Sidebar::symbol("folder", selected, ICON)
                    },
                )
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
                Sidebar::interactive(
                    row()
                        .id(("project-row", index))
                        .debug_selector(move || format!("sidebar-project-{index}"))
                        .flex_shrink_0()
                        .rounded(px(6.))
                        .when(selected, |r| r.bg(rgb(RAISED))),
                    false,
                )
                .child(
                    self.plain_button(("toggle-project", index), toggle, cx)
                        .debug_selector(move || format!("toggle-project-{index}"))
                        .h(px(ROW))
                        .pr(px(7.))
                        .child(Sidebar::symbol(
                            if expanded { "down" } else { "right" },
                            false,
                            12.,
                        )),
                )
                .child(title)
                .when(active, |d| {
                    d.child(
                        self.dropdown_button(
                            "project-options",
                            dropdown::Kind::Space(spaces::Picker::Project),
                            cx,
                        )
                        .debug_selector(|| "project-options".into())
                        .size(px(23.))
                        .px_0()
                        .justify_center()
                        .border_0()
                        .bg(transparent_black())
                        .child(label("···", SUB, Role::Emphasis)),
                    )
                })
                .child(
                    self.plain_button(
                        ("remove", index),
                        Act::Modal(Dialog::Remove(root.clone())),
                        cx,
                    )
                    .debug_selector(move || format!("remove-project-{index}"))
                    .invisible()
                    .group_hover(navigation::NAV_BUTTON, |b| b.visible())
                    .size(px(23.))
                    .px_0()
                    .justify_center()
                    .child(Sidebar::symbol("x", false, 12.)),
                ),
            );
            if !expanded {
                continue;
            }
            let mut group = Sidebar::section().relative().flex_shrink_0();
            if active && let Some(p) = now {
                group = group.child(self.project_navigation(sidebar, cx).ml(px(INSET)));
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
            if active {
                group =
                    group.child(div().ml(px(INSET)).child(sidebar.with_shortcut(
                        self.new_session_link(cx),
                        self.shortcut_label(Binding::New),
                    )));
            }
            if !indices.is_empty() {
                let sessions = panels::tree(&self.library.items, indices);
                let mut branches = Vec::with_capacity(sessions.len());
                for (i, depth) in sessions {
                    let session = &self.library.items[i];
                    let (state, text) = self.session_status(session);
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
        list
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
            (Some(n), "handoff") => tr!("接续自 #{0}", n),
            (Some(n), "review") => tr!("审查 #{0}", n),
            (Some(n), "fork") => tr!("分支自 #{0}", n),
            _ if self
                .library
                .items
                .iter()
                .any(|c| c.link.parent == Some(s.id) && c.link.kind == "handoff") =>
            {
                "已交接".ui_text().to_string()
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
                    self.plain_button(("session", s.id as usize), session_action(s), cx),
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
