//! The launcher keeps labels, pointer targets and the painted orbit in one
//! coordinate system. Filtering never moves an agent or renumbers its key.
use super::*;
use crate::extensions::themes::{self, NAV_ACCENT, NAV_ICON};
use crate::ui::{layout::hint, settings::shortcuts::Binding};
use orbit::{HUB, NODES, RADIUS, accent};

#[cfg(test)]
mod tests;

// The numbered arc uses the edge nearest its node. The second arc centers
// its unnumbered labels, including the longer DeepSeek Harness name.
const LABELS: [(f32, f32); AGENTS.len()] = [
    (308., 64.),
    (195., 99.),
    (139., 151.),
    (368., 64.),
    (471., 99.),
    (528., 151.),
    (99., 220.),
    (86., 286.),
    (560., 220.),
    (578., 286.),
    (113., 329.),
    (224., 84.5),
    (432., 84.5),
    (543., 329.),
];

#[derive(Clone, Copy)]
struct Scale(f32);

impl Scale {
    const WIDTH: f32 = orbit::WIDTH;
    const HEIGHT: f32 = 453.;

    fn fit(viewport: Size<Pixels>) -> Self {
        let desired = f32::from(Role::Body.size()) / 12.;
        Self(
            desired
                .max(1.)
                .min((f32::from(viewport.width) - 24.) / Self::WIDTH)
                .min((f32::from(viewport.height) - 48.) / Self::HEIGHT)
                .max(0.5),
        )
    }

    fn px(self, units: f32) -> Pixels {
        px(units * self.0)
    }

    // Keep the chosen font and role, constraining type only when the window
    // cannot accommodate the preferred size of the full fan.
    fn text(self, title: impl Into<SharedString>, color: u32, role: Role) -> Div {
        let limit = match role {
            Role::Heading => 15.5,
            Role::Key => 11.,
            _ => 12.,
        };
        let size = if matches!(role, Role::Heading) {
            role.size() + px(2.)
        } else {
            role.size()
        };
        label(title, color, role)
            .text_size(size.min(self.px(limit)))
            .line_height(role.line_height().min(self.px(limit + 5.)))
    }

    fn key(self, title: impl Into<SharedString>, color: u32) -> Div {
        let title = title.into();
        let symbol = matches!(title.as_ref(), "←" | "→" | "↵");
        row()
            .justify_center()
            .flex_none()
            .min_w(self.px(18.))
            .h(self.px(16.))
            .px(self.px(4.))
            .rounded(self.px(3.5))
            .border_1()
            .border_color(Hsla::from(rgb(color)).alpha(if color == NAV_ACCENT { 1. } else { 0.54 }))
            .child(self.text(title, color, Role::Key).when(symbol, |d| {
                d.typography(Role::Body)
                    .text_size(self.px(14.))
                    .line_height(self.px(16.))
            }))
    }
}

impl Workspace {
    pub(super) fn quick_launcher(&self, viewport: Size<Pixels>, cx: &Cx) -> AnyElement {
        let s = Scale::fit(viewport);
        let selected = self
            .quick_enabled(self.dialog.index)
            .then_some(self.dialog.index);
        let scrim = if themes::is_light() {
            Hsla::from(rgb(MAIN)).alpha(0.28)
        } else {
            Hsla::from(rgb(CANVAS)).alpha(0.8)
        };
        let arc = self.quick_arc();
        let mut panel = div()
            .id("quick-panel")
            .debug_selector(|| "quick-panel".into())
            .relative()
            .flex_none()
            .w(s.px(Scale::WIDTH) + px(2.))
            .h(s.px(Scale::HEIGHT) + px(2.))
            .rounded(s.px(13.))
            .border_1()
            .border_color(Hsla::from(rgb(LINE)).blend(Hsla::from(rgb(SUB)).alpha(0.35)))
            .bg(rgb(SURFACE))
            .shadow_xl()
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|w, event: &MouseDownEvent, window, cx| {
                if event.button != MouseButton::Left || w.dropdown.is_some() {
                    return;
                }
                cx.stop_propagation();
                w.apply(Act::Dismiss, window, cx);
            }))
            .child(orbit::orbit(arc, selected, self.dialog.quick_hovered))
            .child(self.quick_header(s, cx));

        let target = self.launch_target();
        let remote_label = target.map(|_| self.launch_target_label(target));
        for &i in arc {
            let agent = AGENTS[i];
            let chosen = selected == Some(i);
            let enabled = self.quick_enabled(i);
            let tip = enabled.then(|| {
                remote_label
                    .clone()
                    .unwrap_or_else(|| self.launcher.program_hint(agent.id))
            });
            let available = target.map_or_else(
                || self.launcher.available.contains(&agent.id),
                |id| {
                    self.hosts
                        .detected
                        .get(&id)
                        .is_none_or(|found| found.contains(&agent.id))
                },
            );
            let (x, y) = NODES[i];
            let (edge, line) = LABELS[i];
            let left = x < HUB.0;
            let side = if left { edge } else { Scale::WIDTH - edge };
            let ink = if chosen {
                NAV_ACCENT
            } else if available {
                MAIN
            } else {
                NAV_ICON
            };
            let tile = self
                .quick_target(i, "quick-agent", tip.clone(), cx)
                .left(s.px(x - 22.))
                .top(s.px(y - 22.))
                .size(s.px(44.))
                .justify_center()
                .rounded_full()
                .bg(rgb(if themes::is_light() { RAISED } else { CODE }))
                .border_1()
                .border_color(Hsla::from(rgb(LINE)).blend(Hsla::from(rgb(SUB)).alpha(0.26)))
                .when(!enabled, |d| d.bg(rgb(SURFACE)).border_color(rgb(BORDER)))
                .when(chosen, |d| {
                    d.border(s.px(1.5))
                        .border_color(accent())
                        .shadow(vec![BoxShadow {
                            color: accent().alpha(if themes::is_light() { 0.3 } else { 0.48 }),
                            offset: Point::default(),
                            blur_radius: s.px(13.),
                            spread_radius: s.px(1.),
                        }])
                })
                .child(
                    agent
                        .icon(26. * s.0)
                        .when(!available && !chosen, |el| el.opacity(0.65))
                        .when(!enabled, |el| el.opacity(0.26)),
                );

            let name = self
                .quick_target(i, "quick-label", tip, cx)
                .when(!enabled, |el| el.opacity(0.26))
                .top(s.px(line - 11.))
                .h(s.px(22.))
                .when_else(
                    i < quick::PAGE_SIZE,
                    |el| {
                        el.when(left, |el| el.right(s.px(Scale::WIDTH - edge)))
                            .when(!left, |el| el.left(s.px(edge)))
                            .max_w(s.px(side - 7.))
                            .gap(s.px(7.))
                            .child(s.key(
                                ((i + 1) % 10).to_string(),
                                if chosen { NAV_ACCENT } else { MAIN },
                            ))
                    },
                    |el| el.left(s.px(edge - 87.)).w(s.px(174.)).justify_center(),
                )
                .child(
                    s.text(agent.name, ink, Role::Emphasis)
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w_0()
                        .truncate(),
                );
            panel = panel.child(tile).child(name);
        }

        div()
            .id("quick-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            // Leave the system window buttons above the panel on short screens.
            .pt((s.px(Scale::HEIGHT) + px(72.) - viewport.height).clamp(px(0.), px(24.)))
            .bg(scrim)
            .child(
                panel
                    .child(self.quick_search_field(s, cx))
                    .child(self.quick_launch_control(s, selected, cx))
                    .child(self.quick_footer(s, cx)),
            )
            .into_any_element()
    }

    fn quick_target(
        &self,
        i: usize,
        id: &'static str,
        tip: Option<SharedString>,
        cx: &Cx,
    ) -> Stateful<Div> {
        row()
            .id((id, i))
            .debug_selector(move || format!("{id}-{}", AGENTS[i].id))
            .absolute()
            .when_some(tip, |el, tip| {
                el.cursor_pointer()
                    .tooltip(hint(tip, None))
                    .on_mouse_move(cx.listener(move |w, _, _, cx| w.quick_select(i, cx)))
                    .on_click(cx.listener(move |w, _, win, cx| {
                        w.quick_select(i, cx);
                        w.apply(Act::Submit, win, cx);
                    }))
            })
    }

    fn quick_header(&self, s: Scale, cx: &Cx) -> Div {
        let page = self.dialog.index / quick::PAGE_SIZE + 1;
        let target = self.quick_page_target(false);
        let pager = row()
            .id("quick-page")
            .debug_selector(|| "quick-page".into())
            .absolute()
            .left(s.px(10.))
            .px(s.px(8.))
            .gap(s.px(5.))
            .h(s.px(26.))
            .rounded(s.px(6.))
            .border_1()
            .border_color(rgb(LINE))
            .when(target.is_none(), |d| d.opacity(0.5))
            .when_some(target, |d, index| {
                d.cursor_pointer()
                    .hover(|d| d.bg(gpui::rgb(themes::navigation().hover)))
                    .on_click(cx.listener(move |w, _, _, cx| w.quick_select(index, cx)))
                    .tooltip(hint("切换".ui_text(), Some("PgUp / PgDn".into())))
            })
            .child(s.text(format!("{page} / {}", quick::PAGE_COUNT), MAIN, Role::Key))
            .child(icon("right", NAV_ACCENT, 14. * s.0));
        row()
            .absolute()
            .top_0()
            .w_full()
            .h(s.px(43.))
            .justify_center()
            .gap(s.px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(pager)
            .child(
                s.text("快速启动 Agent", MAIN, Role::Heading)
                    .font_weight(FontWeight::BOLD),
            )
            .child(s.text("·", SUB, Role::Heading))
            .child(
                row()
                    .h(s.px(21.))
                    .px(s.px(6.))
                    .rounded(s.px(5.))
                    .border_1()
                    .border_color(rgb(SUB))
                    .child(
                        s.text(
                            self.shortcut_label(Binding::Quick)
                                .replace("⌥Space", "⌥ Space"),
                            MAIN,
                            Role::Body,
                        ),
                    ),
            )
            .child(
                self.button("quick-close", Act::Dismiss, cx)
                    .px_0()
                    .justify_center()
                    .child(icon("x", SUB, 21. * s.0))
                    .debug_selector(|| "quick-close".into())
                    .absolute()
                    .right(s.px(9.))
                    .size(s.px(29.))
                    .tooltip(hint("关闭".ui_text(), Some("Esc".into()))),
            )
    }

    fn quick_search_field(&self, s: Scale, cx: &Cx) -> Stateful<Div> {
        let focused = self.dialog.quick_search || !self.marked.is_empty();
        let border = if focused {
            accent()
        } else {
            Hsla::from(rgb(LINE)).blend(Hsla::from(rgb(SUB)).alpha(0.4))
        };
        let empty = self.dialog.query.is_empty() && self.marked.is_empty();
        let text = row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .when(!empty, |d| {
                d.justify_end()
                    .child(
                        s.text(self.dialog.query.clone(), MAIN, Role::Body)
                            .flex_none(),
                    )
                    .child(
                        s.text(self.marked.clone(), NAV_ACCENT, Role::Body)
                            .underline()
                            .flex_none(),
                    )
            })
            .when(focused, |d| {
                let caret = self.dialog.quick_caret.clone();
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, win, cx| {
                            caret.set(bounds);
                            caret::place(bounds, win, cx);
                        },
                    )
                    .w(px(1.5))
                    .h(s.px(16.))
                    .flex_none(),
                )
            })
            .when(empty, |d| {
                d.child(s.text("搜索 Agent…", NAV_ICON, Role::Body).truncate())
            })
            .when(!empty, |d| d.child(grow()));

        row()
            .id("quick-search-field")
            .debug_selector(|| "quick-search-field".into())
            .absolute()
            .left(s.px(207.))
            .top(s.px(196.))
            .w(s.px(242.))
            .h(s.px(35.))
            .gap(s.px(8.))
            .pl(s.px(12.))
            .pr(s.px(9.))
            .bg(rgb(RAISED))
            .rounded(s.px(8.))
            .shadow_md()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(s.px(8.))
                    .border_1()
                    .border_color(border),
            )
            .cursor_text()
            .on_click(cx.listener(|w, _, _, cx| w.quick_focus(cx)))
            .child(notch(s, border))
            .child(icon(
                "search",
                if focused { NAV_ACCENT } else { NAV_ICON },
                17. * s.0,
            ))
            .child(text)
            .when(empty, |d| {
                d.child(s.key(format!("{MOD}K"), MAIN).h(s.px(19.)).min_w(s.px(31.)))
            })
            .when(!empty, |d| {
                d.child(
                    row()
                        .id("quick-clear")
                        .debug_selector(|| "quick-clear".into())
                        .cursor_pointer()
                        .size(s.px(22.))
                        .flex_none()
                        .rounded_full()
                        .justify_center()
                        .hover(|d| d.bg(rgb(LINE)))
                        .on_click(cx.listener(|w, _, _, cx| {
                            cx.stop_propagation();
                            w.quick_clear(cx);
                        }))
                        .tooltip(hint("清除".ui_text(), None))
                        .child(icon("x", MAIN, 17. * s.0)),
                )
            })
    }

    fn quick_launch_control(&self, s: Scale, selected: Option<usize>, cx: &Cx) -> Div {
        let caption = match selected.map(|i| AGENTS[i]) {
            None if self.launcher.loading_project => "读取中…".ui_text().to_string(),
            None if !self.marked.is_empty() => "搜索 Agent…".ui_text().to_string(),
            None => "没有匹配结果".ui_text().to_string(),
            Some(_) if self.project.is_none() => "打开项目".ui_text().to_string(),
            Some(p)
                if self.launch_target().is_none() && !self.launcher.available.contains(&p.id) =>
            {
                tr!("配置 {0}", p.name)
            }
            Some(p) => tr!("启动 {0}", p.name),
        };
        let launch = |id: &'static str| {
            row()
                .id(id)
                .debug_selector(move || id.into())
                .justify_center()
                .when(selected.is_some(), |target| {
                    target
                        .cursor_pointer()
                        .on_hover(cx.listener(|w, hovered: &bool, _, cx| {
                            w.dialog.quick_hovered = *hovered;
                            cx.notify();
                        }))
                        .on_click(cx.listener(|w, _, win, cx| w.apply(Act::Submit, win, cx)))
                })
        };
        col()
            .absolute()
            .top(s.px(HUB.1 - RADIUS))
            .left_0()
            .w_full()
            .items_center()
            .gap(s.px(8.))
            .child(launch("quick-go").size(s.px(RADIUS * 2.)).rounded_full())
            .child(
                launch("quick-caption")
                    .h(s.px(31.))
                    .gap(s.px(8.))
                    .px(s.px(8.))
                    .child(s.text(
                        caption,
                        if selected.is_some() { MAIN } else { NAV_ICON },
                        Role::Heading,
                    ))
                    .when(selected.is_some(), |line| {
                        line.child(s.key("↵", NAV_ACCENT).w(s.px(24.)).h(s.px(18.)))
                    }),
            )
    }

    fn quick_footer(&self, s: Scale, cx: &Cx) -> Div {
        let target = self.launch_target();
        let show_host =
            self.project.is_some() && (!self.hosts.configs().is_empty() || target.is_some());
        let account = if self.profile == 0 {
            "默认账号".ui_text().to_string()
        } else {
            self.profile_label(self.profile)
        };
        let entry = |row: Stateful<Div>, symbol, title: String| {
            row.flex_shrink()
                .min_w_0()
                .max_w(s.px(176.))
                .h(s.px(29.))
                .gap(s.px(6.))
                .px(s.px(9.))
                .tooltip(hint(title.clone().into(), None))
                .child(icon(symbol, MAIN, 16. * s.0))
                .child(s.text(title, MAIN, Role::Body).min_w_0().truncate())
        };
        let arrow = |id: &'static str, symbol: &'static str, previous| {
            s.key(symbol, MAIN)
                .id(id)
                .debug_selector(move || id.into())
                .cursor_pointer()
                .hover(|d| d.bg(gpui::rgb(themes::navigation().hover)))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.step_quick(previous);
                    cx.notify();
                }))
        };
        row()
            .absolute()
            .bottom_0()
            .left(s.px(13.))
            .right(s.px(13.))
            .h(s.px(43.))
            .px(s.px(3.))
            .gap(s.px(6.))
            .border_t_1()
            .border_color(rgb(LINE))
            .when(show_host, |footer| {
                footer.child(
                    entry(
                        self.dropdown_button("quick-host", dropdown::Kind::LaunchHost, cx),
                        "hosts",
                        self.launch_target_label(target).to_string(),
                    )
                    .debug_selector(|| "quick-host".into())
                    .max_w(s.px(132.))
                    .child(icon("down", SUB, 12. * s.0)),
                )
            })
            .when(target.is_none(), |footer| {
                let can_choose = self.project.is_some() && self.profiles.len() > 1;
                let button = if can_choose {
                    self.dropdown_button("quick-account", dropdown::Kind::LaunchAccount, cx)
                } else {
                    row().id("quick-account")
                };
                footer.child(
                    entry(button, "profile", account)
                        .debug_selector(|| "quick-account".into())
                        .when(can_choose, |d| d.child(icon("down", SUB, 12. * s.0))),
                )
            })
            .child(div().flex_none().w(px(1.)).h(s.px(15.)).bg(rgb(LINE)))
            .when(!self.launcher.loading_project, |el| {
                el.child(
                    match self.project.as_deref() {
                        Some(project) => entry(
                            row().id("quick-project"),
                            "folder",
                            self.workspace.project_name(&project.root),
                        ),
                        None => entry(
                            self.plain_button("quick-project", Act::Open, cx),
                            "folder",
                            "打开项目".ui_text().to_string(),
                        ),
                    }
                    .debug_selector(|| "quick-project".into()),
                )
            })
            .when(self.launcher.loading_project, |el| {
                el.child(s.text("读取中…", NAV_ICON, Role::Body))
            })
            .child(grow())
            .child(arrow("quick-previous", "←", true))
            .child(arrow("quick-next", "→", false))
            .child(s.text("切换", MAIN, Role::Body).flex_none())
            .child(
                self.plain_button("quick-escape", Act::Dismiss, cx)
                    .ml(s.px(13.))
                    .px(s.px(6.))
                    .gap(s.px(6.))
                    .h(s.px(29.))
                    .debug_selector(|| "quick-escape".into())
                    .hover(|d| d.bg(gpui::rgb(themes::navigation().hover)))
                    .child(s.key("Esc", MAIN))
                    .child(s.text("关闭", MAIN, Role::Body).flex_none()),
            )
    }
}

// Cover the field's lower border with a pointer in the same surface color.
fn notch(s: Scale, border: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let left = point(b.left(), b.top());
            let tip = point(b.center().x, b.bottom());
            let right = point(b.right(), b.top());
            let mut fill = PathBuilder::fill();
            fill.move_to(left);
            fill.line_to(tip);
            fill.line_to(right);
            fill.close();
            if let Ok(path) = fill.build() {
                win.paint_path(path, rgb(RAISED));
            }
            let mut edge = PathBuilder::stroke(px(1.));
            edge.move_to(left);
            edge.line_to(tip);
            edge.line_to(right);
            if let Ok(path) = edge.build() {
                win.paint_path(path, border);
            }
        },
    )
    .absolute()
    .left(s.px(112.))
    .bottom(-s.px(7.5))
    .w(s.px(18.))
    .h(s.px(8.5))
}
