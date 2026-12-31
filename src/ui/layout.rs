//! Responsive layout. GPUI applies user overrides before choosing a drawer overlay.
mod header;
mod navigation;
mod resize;
mod sidebar;
#[cfg(test)]
mod tests;
mod viewport;

use super::*;
pub(super) use navigation::Sidebar;
pub(super) use resize::Panel;

const RAIL: f32 = 56.;
const HEADER: f32 = 44.;

#[derive(Default)]
pub(super) struct State {
    pub(super) sidebar: Option<bool>,
    pub(super) drawer: Option<bool>,
    pub(super) compact: bool,
    pub(super) drawer_width: f32,
    pub(super) sidebar_width: f32,
    resize: Option<resize::Resize>,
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
                .child(self.observatory(width, height - HEADER, cx))
        } else {
            let mut body = row()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.sidebar_panel(columns.expanded, columns.sidebar, height, cx))
                .child(div().flex_1().min_w_0().h_full().child(self.tiling(
                    columns.center,
                    height - HEADER,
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
            body.when(columns.expanded, |row| {
                row.child(self.resize_handle(Panel::Sidebar, columns.sidebar, cx))
            })
            .when(columns.drawer > 0., |row| {
                row.child(self.resize_handle(Panel::Drawer, columns.drawer, cx))
            })
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        col()
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(MAIN))
            .typography(Role::Body)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(
                cx.listener(|w, e: &DragMoveEvent<panes::Tab>, _, cx| w.handle_drag(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|w, _, win, cx| {
                    if w.layout.resize.is_some() {
                        w.finish_resize(cx);
                    } else {
                        w.drag_out(win, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, _, cx| w.adjust_divider(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    w.end_drag(cx);
                    w.finish_resize(cx);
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
            .when(self.layout.resize.is_some(), |d| {
                d.child(self.resize_capture(width, cx))
            })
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
