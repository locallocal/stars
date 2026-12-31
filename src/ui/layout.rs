//! Responsive layout. GPUI applies user overrides before choosing a drawer overlay.
mod header;
mod sidebar;
mod viewport;
use super::*;
#[derive(Default)]
pub(super) struct State {
    pub(super) sidebar: Option<bool>,
    pub(super) drawer: Option<bool>,
    pub(super) compact: bool,
    pub(super) drawer_width: f32,
    pub(super) dragging: bool,
    pub(super) host_bounds: Option<[f64; 4]>,
}

#[derive(Debug)]
struct Columns {
    expanded: bool,
    sidebar: f32,
    drawer: f32,
    overlay: bool,
    center: f32,
}

impl State {
    fn measure(&mut self, width: f32) -> Columns {
        self.compact = width < 1100.;
        let expanded = self.sidebar.unwrap_or(!self.compact);
        let sidebar = if !expanded {
            56.
        } else if width >= 1440. {
            260.
        } else {
            240.
        };
        let drawer = if !self.drawer.unwrap_or(!self.compact) {
            0.
        } else if self.drawer_width > 0. {
            self.drawer_width
                .clamp(260., (width - sidebar - 360.).clamp(260., 480.))
        } else if width >= 1440. {
            340.
        } else {
            300.
        };
        let overlay = drawer > 0. && width - sidebar - drawer < 338.;
        let center = width - sidebar - if overlay { 0. } else { drawer };
        Columns {
            expanded,
            sidebar,
            drawer,
            overlay,
            center,
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let b = window.bounds();
        let bounds =
            [b.origin.x, b.origin.y, b.size.width, b.size.height].map(|n| f32::from(n) as f64);
        let satellite = self.panes.parent.is_some();
        self.subscribe();
        if !satellite && self.layout.host_bounds != Some(bounds) {
            self.layout.host_bounds = Some(bounds);
            self.send(Cmd::Position(bounds));
        }
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let columns = self.layout.measure(width);
        if self.run_preview.is_some()
            && (self.deck != Some(Deck::Runs) || self.layout.compact || !self.runs.show_surface())
        {
            self.close_run_preview();
        }
        if !satellite
            && let Some(id) = self.library.current
            && let Some(handle) = self.panes.windows.remove(&id)
        {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, win, _| win.remove_window());
            });
        }
        if width - columns.sidebar - columns.drawer < 620. {
            self.chat_focus = true;
        }
        let body = if satellite {
            div()
                .min_h_0()
                .w_full()
                .flex_1()
                .bg(rgb(CODE))
                .p(px(11.))
                .child(self.terminal(cx))
        } else if let Some(deck) = self.deck {
            self.deck_page(deck, width, height, cx)
        } else if self.obs.visible {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.observatory(width, height - 44., cx))
        } else {
            let mut body = row()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.sidebar_panel(columns.expanded, columns.sidebar, cx))
                .child(div().flex_1().min_w_0().h_full().child(self.tiling(
                    columns.center,
                    height - 44.,
                    cx,
                )));
            if columns.drawer > 0. {
                let right = self.inspector(columns.drawer, cx);
                body = if columns.overlay {
                    body.child(
                        div()
                            .id("overlay")
                            .absolute()
                            .right_0()
                            .top_0()
                            .h_full()
                            .occlude()
                            .child(right),
                    )
                } else {
                    body.child(right)
                };
            }
            body
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        col()
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(MAIN))
            .text_size(ui_px(13.))
            .line_height(ui_px(18.))
            .when(!self.settings.prefs.ui_font.is_empty(), |root| {
                root.font_family(self.settings.prefs.ui_font.clone())
            })
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(
                cx.listener(|w, e: &DragMoveEvent<panes::Tab>, _, cx| w.handle_drag(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|w, _, win, cx| w.drag_out(win, cx)),
            )
            .on_mouse_move(cx.listener(move |w, e: &MouseMoveEvent, _, cx| {
                w.adjust_divider(e, cx);
                if w.layout.dragging && e.dragging() {
                    w.layout.drawer_width = (width - f32::from(e.position.x)).clamp(260., 480.);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    w.end_drag(cx);
                    w.layout.dragging = false;
                    w.terminal.selecting = false;
                }),
            )
            .when(self.deck != Some(Deck::Settings), |root| {
                root.child(if satellite {
                    self.child_bar(cx).into_any_element()
                } else {
                    self.header(width, cx).into_any_element()
                })
            })
            .child(body)
            .children(self.notification_overlay(cx))
            .children(self.dialog.active.as_ref().map(|d| self.modal(d, cx)))
            .children(self.error.as_ref().map(|err| {
                self.button("error", Act::Acknowledge, cx)
                    .absolute()
                    .bottom(px(43.))
                    .left(px(24.))
                    .h_auto()
                    .py(px(10.))
                    .max_w(px(width - 48.))
                    .bg(rgb(0x3a2129))
                    .border_1()
                    .border_color(rgb(0x7b3b42))
                    .child(icon("info", RED, 16.))
                    .child(div().text_color(rgb(0xffc7c7)).child(cut(err, 180)))
                    .child(icon("x", RED, 14.))
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(b, entity), cx)
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn columns_respect_breakpoints_and_user_overrides() {
        let mut state = State::default();
        let narrow = state.measure(720.);
        assert!(state.compact && !narrow.expanded);
        assert_eq!((narrow.drawer, narrow.center), (0., 664.));
        let normal = state.measure(1100.);
        assert!(!state.compact && normal.expanded);
        assert_eq!(
            (normal.sidebar, normal.drawer, normal.center),
            (240., 300., 560.)
        );
        let large = state.measure(1440.);
        assert_eq!((large.sidebar, large.drawer), (260., 340.));

        state.sidebar = Some(true);
        state.drawer = Some(true);
        state.drawer_width = 550.;
        let small = state.measure(720.);
        assert!(small.overlay && small.expanded);
        assert_eq!((small.drawer, small.center), (260., 480.));
        let large = state.measure(1440.);
        assert!(!large.overlay);
        assert_eq!((large.drawer, large.center), (480., 700.));
    }
}
