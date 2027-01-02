//! A transient session switcher. The handles and panel share one hit area,
//! including the gap between them, without shifting the terminal's grid.
use super::activity::Activity;
use super::*;
use crate::extensions::themes;
use crate::ui::settings::{notifications::Turn, shortcuts::Binding};

const TOP: f32 = 54.;
const HIT_WIDTH: f32 = 12.;
const CYAN: u32 = 0x38dbed;
const AMBER: u32 = 0xf5ae3c;
const MINT: u32 = 0x53e9ac;

#[derive(Default)]
pub(in crate::ui) struct State {
    scroll: Option<UniformListScrollHandle>,
}

impl State {
    pub(in crate::ui) fn close(&mut self) -> bool {
        self.scroll.take().is_some()
    }

    pub(in crate::ui) fn is_open(&self) -> bool {
        self.scroll.is_some()
    }
}

fn live(s: &Session) -> bool {
    !s.bot_managed() && s.pid.is_some() && s.exit.is_none()
}

fn ink(accent: u32) -> Hsla {
    gpui::rgb(themes::activity_ink(accent)).into()
}

impl Workspace {
    fn open_peek(&mut self, cx: &mut Cx) {
        if self.layout.peek.is_open() || cx.has_active_drag() {
            return;
        }
        let scroll = UniformListScrollHandle::new();
        if let Some(index) = self
            .library
            .items
            .iter()
            .filter(|s| live(s))
            .position(|s| Some(s.id) == self.library.current)
        {
            scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
        self.layout.peek.scroll = Some(scroll);
        cx.notify();
    }

    fn close_peek(&mut self, cx: &mut Cx) {
        if self.layout.peek.close() {
            cx.notify();
        }
    }

    pub(super) fn session_peek(&mut self, height: f32, cx: &Cx) -> Div {
        // Keep only live indices while open. Rows are built lazily by GPUI.
        let scroll = self.layout.peek.scroll.clone();
        let mut rows = Vec::new();
        let mut running = false;
        let mut attention = false;
        let mut done = false;
        for (index, session) in self.library.items.iter().enumerate() {
            if !live(session) {
                continue;
            }
            let activity = self.session_activity(session);
            running |= activity.active();
            attention |= suggest_handoff(session)
                || matches!(activity, Activity::Waiting | Activity::Failed);
            done |= matches!(activity, Activity::Idle | Activity::Stopped);
            if scroll.is_some() {
                rows.push(index);
            } else if running && attention && done {
                break;
            }
        }
        if !(running || attention || done) {
            self.layout.peek.close();
            return div().absolute();
        }
        let strips = col()
            .id("session-edge")
            .debug_selector(|| "session-edge".into())
            .cursor_pointer()
            .w(px(HIT_WIDTH))
            .flex_none()
            .pl(px(2.))
            .gap(px(4.))
            .when(running, |d| {
                d.child(self.edge_strip("edge-running", CYAN, true))
            })
            .when(attention, |d| {
                d.child(self.edge_strip("edge-attention", AMBER, false))
            })
            .when(done, |d| d.child(self.edge_strip("edge-done", MINT, false)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    cx.stop_propagation();
                    w.open_peek(cx);
                }),
            )
            .when(scroll.is_none(), |d| {
                d.on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, _, cx| {
                    if e.pressed_button.is_none() {
                        w.open_peek(cx);
                    }
                }))
            });
        row()
            .absolute()
            .left_0()
            .top(px(TOP))
            .items_start()
            .occlude()
            .gap(px(4.))
            .child(strips)
            .when_some(scroll, |d, handle| {
                d.child(self.peek_panel(rows, handle, height, cx))
                    .on_mouse_down_out(cx.listener(|w, _, _, cx| w.close_peek(cx)))
                    .child(self.caret.cover())
                    .child(peek_exit(cx))
            })
    }

    fn edge_strip(&self, id: &'static str, accent: u32, animate: bool) -> impl IntoElement {
        let motion = self.layout.motion.clone();
        let animate = animate && !self.background_options().reduced_motion;
        let color = ink(accent);
        div()
            .debug_selector(move || id.into())
            .w(px(5.))
            .h(px(46.))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mut alpha = 1.;
                        if animate
                            && window.is_window_active()
                            && let Some(time) = motion.time(window, false)
                        {
                            alpha = 0.85 + 0.15 * (time as f32 * 2.8).sin();
                        }
                        window.paint_quad(
                            fill(bounds.dilate(px(2.)), color.opacity(alpha * 0.1))
                                .corner_radii(px(5.)),
                        );
                        window.paint_quad(fill(bounds, color.opacity(alpha)).corner_radii(px(3.)));
                    },
                )
                .size_full(),
            )
    }

    fn peek_panel(
        &self,
        rows: Vec<usize>,
        scroll: UniformListScrollHandle,
        height: f32,
        cx: &Cx,
    ) -> Div {
        let max_height = px(height - TOP - 16.);
        let row_height = connections::row_height();
        let header_height = Role::Heading.line_height() + px(24.);
        let list_height =
            (row_height * rows.len().min(8) as f32).min(max_height - header_height - px(18.));
        let expand =
            Sidebar::interactive(self.plain_button("peek-expand", Act::ToggleSide, cx), false)
                .debug_selector(|| "peek-expand".into())
                .min_w_0()
                .flex_shrink()
                .max_w(relative(0.58))
                .child(Sidebar::symbol("sidebar", false, 15.))
                .child(label("展开侧栏", SUB, Role::Hint).truncate())
                .tooltip(hint(
                    "展开侧栏".ui_text(),
                    Some(self.shortcut_label(Binding::Side)),
                ));
        col()
            .debug_selector(|| "session-peek".into())
            .w((Role::Body.width_for(35) + px(80.)).max(px(336.)))
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .rounded(px(12.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .h(header_height)
                    .px(px(12.))
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(fitted_label("会话速览", MAIN, Role::Heading))
                    .child(expand),
            )
            .child(
                div().m(px(8.)).h(list_height).overflow_hidden().child(
                    uniform_list(
                        "peek-list",
                        rows.len(),
                        cx.processor(move |w, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|i| w.library.items.get(rows[i]))
                                .map(|s| w.peek_row(s, cx))
                                .collect()
                        }),
                    )
                    .track_scroll(scroll)
                    .size_full(),
                ),
            )
    }

    fn peek_row(&self, session: &Session, cx: &Cx) -> Stateful<Div> {
        let id = session.id;
        let agent = preset(&session.agent);
        let selected = self.library.current == Some(id);
        let (activity, mut status) = self.session_status(session);
        let color = match activity {
            Activity::Waiting => ink(AMBER),
            Activity::Failed => ink(themes::color(RED)),
            Activity::Idle | Activity::Stopped => {
                if self.observed_turn(id) == Some(Turn::Done) {
                    status = "已完成".ui_text();
                }
                ink(MINT)
            }
            _ => ink(CYAN),
        };
        let mut project = name(&session.root);
        if let Some(host) = self.hosts.name(id) {
            project.push_str(" · ");
            project.push_str(&host);
        }
        let accent = ink(CYAN);
        row()
            .id(("peek-session", id as usize))
            .when_else(
                selected,
                |d| {
                    d.bg(accent.opacity(0.12))
                        .border_1()
                        .border_color(accent.opacity(0.34))
                        .hover(move |d| d.bg(accent.opacity(0.15)))
                        .active(move |d| d.bg(accent.opacity(0.18)))
                },
                |d| Sidebar::interactive(d, false),
            )
            .debug_selector(move || format!("peek-session-{id}"))
            .h(connections::row_height())
            .w_full()
            .px(px(if selected { 9. } else { 10. }))
            .gap(px(10.))
            .cursor_pointer()
            .rounded(px(7.))
            .child(agent.icon(24.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        row()
                            .gap(px(5.))
                            .child(label(agent.name, MAIN, Role::Emphasis).truncate())
                            .child(label(format!("#{id}"), MUTED, Role::Key).flex_none()),
                    )
                    .child(label(project, SUB, Role::Hint).truncate()),
            )
            .when(suggest_handoff(session), |d| {
                d.child(
                    div()
                        .id(("peek-handoff", id as usize))
                        .tooltip(hint("建议交接会话".ui_text(), None))
                        .child(icon("handoff", SUB, 15.).text_color(ink(AMBER))),
                )
            })
            .child(
                row()
                    .gap(px(6.))
                    .max_w(relative(0.44))
                    .min_w_0()
                    .child(div().size(px(7.)).rounded_full().flex_none().bg(color))
                    .child(label(status, MAIN, Role::Hint).text_color(color).truncate()),
            )
            .on_click(cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                w.close_peek(cx);
                if w.on_workspace() && w.library.current == Some(id) {
                    return;
                }
                // The agent may have exited since pointer-down. Never let a
                // stale quick-switch action turn into a restart.
                if w.library.items.iter().any(|s| s.id == id && live(s)) {
                    w.apply(Act::Session(id), window, cx);
                }
            }))
    }
}

// A click may open the panel before any mouse-move. Test the whole painted
// envelope so the first move outside closes it even in that case.
fn peek_exit(cx: &Cx) -> impl IntoElement {
    let close = cx.listener(|w, _: &(), _, cx| w.close_peek(cx));
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let close = Rc::new(close);
            let leave = close.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                    leave(&(), window, cx);
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    close(&(), window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::{AMBER, CYAN, MINT, SURFACE, ink, rgb, themes};
    use crate::ui::{
        Act, Cmd,
        tests::{act, fixture},
    };
    use gpui::{
        Modifiers, MouseButton, Rgba, ScrollDelta, ScrollWheelEvent, TestAppContext, point, px,
        size,
    };

    #[test]
    fn peek_status_contrast_across_themes() {
        for (name, palette) in themes::THEMES {
            themes::activate(palette);
            for accent in [CYAN, AMBER, MINT, themes::color(super::RED)] {
                let fg = u32::from(Rgba::from(ink(accent))) >> 8;
                for bg in [
                    themes::color(SURFACE),
                    themes::navigation().pressed,
                    u32::from(rgb(SURFACE).blend(ink(CYAN).opacity(0.18).into())) >> 8,
                ] {
                    assert!(themes::contrast(fg, bg) >= 4.5, "{name} {fg:x} on {bg:x}");
                }
            }
        }
        themes::activate(themes::THEMES[0].1);
    }

    #[gpui::test]
    fn narrow_peek_scrolls_only_the_live_list_and_preserves_focus(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        cx.simulate_resize(size(px(720.), px(480.)));
        act(&view, cx, Act::ToggleSide);
        view.update(cx, |w, cx| {
            let current = w.library.items[0].clone();
            w.library.items.extend((8..=77).map(|id| {
                let mut s = current.clone();
                s.id = id;
                s
            }));
            // Place the selected session well below the first viewport.
            w.library.items.rotate_left(1);
            cx.notify();
        });
        cx.run_until_parked();
        let focus = cx.update(|window, app| window.focused(app)).unwrap();
        let edge = cx.debug_bounds("session-edge").unwrap();
        rx.try_iter().for_each(drop);
        cx.simulate_mouse_move(edge.center(), MouseButton::Left, Modifiers::none());
        assert!(cx.debug_bounds("session-peek").is_none());
        cx.simulate_mouse_move(edge.center(), None, Modifiers::none());
        cx.run_until_parked();
        let panel = cx.debug_bounds("session-peek").unwrap();
        assert!(panel.bottom() <= px(480.) && panel.right() <= px(720.));
        assert!(panel.contains(&cx.debug_bounds("peek-session-7").unwrap().center()));
        assert!(cx.debug_bounds("peek-session-20").is_none());
        let scroll = view.read_with(cx, |w, _| w.layout.peek.scroll.clone().unwrap());
        assert!(scroll.0.borrow().base_handle.offset().y < px(0.));
        let gap = point((edge.right() + panel.left()) * 0.5, edge.center().y);
        cx.simulate_mouse_move(gap, None, Modifiers::none());
        cx.simulate_mouse_move(panel.center(), None, Modifiers::none());
        cx.simulate_event(ScrollWheelEvent {
            position: panel.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(4800.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(panel.contains(&cx.debug_bounds("peek-session-8").unwrap().center()));
        assert_eq!(scroll.0.borrow().base_handle.offset().y, px(0.));
        assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
        assert_eq!(cx.update(|window, app| window.focused(app)), Some(focus));
        assert!(
            !rx.try_iter()
                .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Size(..)))
        );
        cx.simulate_click(point(px(680.), px(300.)), Modifiers::none());
        assert!(!view.read_with(cx, |w, _| w.layout.peek.is_open()));
    }
}
