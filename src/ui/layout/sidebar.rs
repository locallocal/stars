use super::activity::Signal;
use super::navigation::{GAP, GLYPH_BUTTON, ICON, INSET, ROW, SPACE};
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::ui::settings::shortcuts::Binding;
use unicode_width::UnicodeWidthStr;

const RAIL_ROW: f32 = 45.;
const FOOTER_GAP: f32 = 5.;

fn session_action(s: &Session) -> Act {
    if s.pid.is_none() && s.metrics.transcript.is_some() {
        Act::History(s.id)
    } else {
        Act::Session(s.id)
    }
}

impl Workspace {
    fn primary_links(&self, wide: bool, cx: &Cx) -> (Stateful<Div>, Stateful<Div>) {
        let new_active = self.on_workspace()
            && self.library.current.is_none()
            && self.inspector.preview.is_none();
        let new_session = self
            .plain_button("new-session", Act::New, cx)
            .debug_selector(|| "sidebar-first".into());
        let observatory = self
            .plain_button("observatory", Act::Dashboard, cx)
            .debug_selector(|| "nav-observatory".into());
        let item = if wide {
            Sidebar::item
        } else {
            Sidebar::rail_item
        };
        (
            item(new_session, "plus", "新建会话", new_active),
            item(observatory, "activity", "用量与监控", self.obs.visible),
        )
    }

    pub(super) fn sidebar_panel(&mut self, wide: bool, width: f32, height: f32, cx: &Cx) -> Div {
        let switch = self
            .sidebar_switch("toggle-rail", Act::ToggleRail, !wide, cx)
            .tooltip(navigation::hint(
                (if wide {
                    "切为图标栏"
                } else {
                    "展开侧栏"
                })
                .ui_text(),
                None,
            ));
        let controls = [
            switch,
            self.nav_glyph("accounts", "profile", Act::Modal(Dialog::Profiles), cx)
                .debug_selector(|| "accounts".into())
                .tooltip(navigation::hint("账号与配额".ui_text(), None)),
            self.settings_button(cx),
        ];
        let cycle = self.shortcut_label(Binding::Cycle);
        if !wide {
            // Keep all four controls outside the scrollable session list.
            let footer = col()
                .debug_selector(|| "sidebar-footer".into())
                .items_center()
                .flex_none()
                .border_t_1()
                .border_color(rgb(BORDER))
                .pt(px(6.))
                .pb(px(12.))
                .gap(px(FOOTER_GAP))
                .child(
                    self.nav_glyph("run-rail", "activity", Act::Cycle, cx)
                        .debug_selector(|| "cycle-sessions".into())
                        .tooltip(navigation::hint("切换活跃会话".ui_text(), Some(cycle))),
                )
                .children(controls);
            return col()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .bg(self.background_options().surface(SIDE))
                .border_r_1()
                .border_color(rgb(BORDER))
                .child(self.rail_list(cx))
                .child(footer);
        }
        let sidebar = Sidebar::new(width);
        let search = Sidebar::search(
            self.plain_button("quick-search", Act::Modal(Dialog::Jump), cx),
            "快速搜索".ui_text(),
            false,
        );
        let (new_session, observatory) = self.primary_links(true, cx);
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
        let content =
            if height >= 780. {
                Sidebar::section().min_h_0().flex_1().child(nav).child(
                    scrollbars::vertical_viewport(
                        projects.id("project-list"),
                        &self.layout.project_scroll,
                        cx,
                    ),
                )
            } else {
                scrollbars::vertical_viewport(
                    Sidebar::section()
                        .id("workspace-nav")
                        .child(nav)
                        .child(projects.flex_shrink_0()),
                    &self.layout.navigation_scroll,
                    cx,
                )
            };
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

    fn rail_list(&mut self, cx: &Cx) -> gpui::List {
        // A single scroll region keeps short windows usable. Row zero holds
        // navigation. All other rows have equal height, so only the tail of
        // the measurement cache changes when sessions are added or removed.
        let count = self.library.items.len() + 1;
        let reduce = self.background_options().reduced_motion;
        let mounted = self.layout.rail.is_some();
        // Measure past the navigation block even at minimum window height
        // so a single wheel gesture can reach the first session.
        let state = self
            .layout
            .rail
            .get_or_insert_with(|| ListState::new(count, ListAlignment::Top, px(RAIL_ROW * 5.)));
        let old = state.item_count();
        if old != count {
            state.splice(old.min(count)..old, count.saturating_sub(old));
        }
        // Follow a newly selected session once. Subsequent redraws must not
        // pull the user back when they scroll to a different row.
        if self.layout.rail_current != self.library.current {
            self.layout.rail_current = self.library.current;
            if let Some(id) = self.library.current
                && let Some(index) = self.library.items.iter().position(|s| s.id == id)
                && (mounted || index > 0)
            {
                let item_ix = index + 1;
                if state.bounds_for_item(item_ix).is_some() {
                    state.scroll_to_reveal_item(item_ix);
                } else {
                    state.scroll_to(ListOffset {
                        item_ix,
                        offset_in_item: px(0.),
                    });
                }
            }
        }
        list(
            state.clone(),
            cx.processor(move |w, index: usize, _, cx| {
                if index == 0 {
                    return w.rail_navigation(cx).into_any_element();
                }
                row()
                    .w_full()
                    .h(px(RAIL_ROW))
                    .justify_center()
                    .child(w.rail_session(&w.library.items[index - 1], reduce, cx))
                    .into_any_element()
            }),
        )
        .min_h_0()
        .flex_1()
        .w_full()
    }

    fn rail_navigation(&self, cx: &Cx) -> Stateful<Div> {
        let (new_session, observatory) = self.primary_links(false, cx);
        col()
            .id("compact-nav")
            .w_full()
            .items_center()
            .pt(px(10.))
            .pb(px(3.))
            .gap(px(5.))
            .child(self.layout.logo.mark(22.))
            .child(
                self.nav_glyph("jump", "search", Act::Modal(Dialog::Jump), cx)
                    .tooltip(navigation::hint(
                        "快速搜索".ui_text(),
                        Some(self.shortcut_label(Binding::Jump)),
                    )),
            )
            .child(new_session)
            .child(observatory)
            .child(self.navigation(None, cx))
            .child(
                self.nav_glyph("open-folder", "folder", Act::Open, cx)
                    .tooltip(navigation::hint(
                        "打开项目".ui_text(),
                        Some(self.shortcut_label(Binding::Open)),
                    )),
            )
            .child(
                self.nav_glyph("diff-rail", "diff", Act::Tab(InspectorTab::Diff), cx)
                    .tooltip(navigation::hint("文件与变更".ui_text(), None)),
            )
            .when(!self.library.items.is_empty(), |list| {
                list.child(
                    div()
                        .w(px(31.))
                        .h(px(1.))
                        .my(px(4.))
                        .bg(rgb(LINE))
                        .flex_none(),
                )
            })
    }

    fn rail_session(&self, s: &Session, reduce: bool, cx: &Cx) -> Stateful<Div> {
        let id = s.id;
        let agent = preset(&s.agent);
        let signal = self.session_activity(s).signal(agent, id);
        let selected = self.on_workspace() && self.library.current == Some(id);
        let workspace = cx.weak_entity();
        Sidebar::interactive(
            self.plain_button(("rail", id as usize), session_action(s), cx),
            selected,
        )
        .debug_selector(move || format!("rail-session-{id}"))
        .on_drag(panes::Tab(id, agent), |t, _, _, cx| cx.new(|_| *t))
        .tooltip(move |window, cx| {
            // Resolve the current state and project only when the hint opens.
            let title = workspace
                .upgrade()
                .and_then(|w| {
                    let w = w.read(cx);
                    let s = w.library.items.iter().find(|s| s.id == id)?;
                    let project = cut(&name(&s.root), 24);
                    let status = w.session_status(s).1;
                    Some(format!("{} #{id} · {project} · {status}", agent.name).into())
                })
                .unwrap_or_else(|| agent.name.into());
            navigation::hint(title, None)(window, cx)
        })
        .size(px(40.))
        .px_0()
        .rounded(px(9.))
        .justify_center()
        .relative()
        .when(selected, |d| d.border_1().border_color(rgb(NAV_ACCENT)))
        .child(
            row()
                .debug_selector(move || format!("rail-status-{id}"))
                .relative()
                .size(px(32.))
                .justify_center()
                .child(signal.rail_ring(&self.layout.motion, reduce))
                .child(
                    agent
                        .icon(17.)
                        .when(s.pid.is_none(), |logo| logo.opacity(0.55)),
                ),
        )
        .when(!signal.state.active(), |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .rounded_full()
                    .bg(rgb(SIDE))
                    .p(px(1.))
                    .child(signal.indicator(10., &self.layout.motion)),
            )
        })
    }

    fn project_list(&self, sidebar: Sidebar, cx: &Cx) -> (Div, usize) {
        let now = self.project.as_ref();
        let mut running = 0;
        let mut list = Sidebar::section();
        for (index, root) in self.roots.iter().enumerate() {
            let active = now.is_some_and(|p| &p.root == root);
            let collapsed = self.layout.collapsed_projects.contains(root);
            let mut has_children = active;
            let sessions = if collapsed {
                // Keep the footer count accurate without building hidden session trees.
                for session in self.library.items.iter().filter(|s| &s.root == root) {
                    has_children = true;
                    running += usize::from(self.session_activity(session).active());
                }
                Vec::new()
            } else {
                let sessions = panels::tree(&self.library.items, root);
                has_children |= !sessions.is_empty();
                sessions
            };
            let expanded = has_children && !collapsed;
            let toggle = if has_children {
                Act::ToggleProject(root.clone())
            } else {
                Act::Inspect(root.clone())
            };
            let root_name: SharedString = name(root).into();
            let selected = active && self.on_workspace();
            let mut title = self
                .plain_button(("project", index), Act::Inspect(root.clone()), cx)
                .tooltip(navigation::hint(root_name.clone(), None))
                .min_w_0()
                .flex_1()
                .h(px(ROW))
                .pl_0()
                .gap(px(7.))
                .overflow_hidden()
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
