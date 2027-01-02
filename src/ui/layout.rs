//! Responsive layout. GPUI applies user overrides before choosing a drawer overlay.
mod activity;
mod connections;
mod header;
mod logo;
mod motion_preference;
mod navigation;
mod peek;
mod resize;
mod sidebar;
mod sidebar_mode;
#[cfg(test)]
mod tests;
mod viewport;

use super::*;
pub(super) use navigation::{Sidebar, action_hint, hint};
pub(super) use resize::Panel;
pub(super) use sidebar_mode::SidebarMode;

const RAIL: f32 = 56.;
const HEADER: f32 = 44.;
pub(super) const MIN_WINDOW_WIDTH: f32 = 720.;
const MIN_TOOL_WIDTH: f32 = MIN_WINDOW_WIDTH - RAIL;

fn suggest_handoff(session: &Session) -> bool {
    session
        .metrics
        .context_pct
        .is_some_and(|value| value >= 80.)
}

#[derive(Default)]
pub(super) struct State {
    pub(super) sidebar_mode: Option<SidebarMode>,
    pub(super) peek: peek::State,
    pub(super) collapsed_projects: HashSet<PathBuf>,
    project_scroll: ScrollHandle,
    navigation_scroll: ScrollHandle,
    slide: Option<sidebar_mode::Slide>,
    pub(super) drawer: Option<bool>,
    pub(super) drawer_open: bool,
    pub(super) compact: bool,
    pub(super) drawer_width: f32,
    pub(super) sidebar_width: f32,
    resize: Option<resize::Resize>,
    pub(super) scrollbar: Option<scrollbars::Drag>,
    motion: activity::Motion,
    pub(super) logo: logo::Logo,
    pub(super) host_bounds: Option<[f64; 4]>,
}

impl State {
    pub(super) fn reset_navigation(&mut self) {
        self.project_scroll = Default::default();
        self.navigation_scroll = Default::default();
    }
}
#[derive(Debug)]
struct Columns {
    mode: SidebarMode,
    sidebar: f32,
    drawer: f32,
    overlay: bool,
    center: f32,
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        self.caret.begin_frame();
        self.layout.motion.begin_frame();
        self.dismiss_stale_dropdown();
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
        let allow_motion = !satellite
            && window.is_window_active()
            && !self.system_reduced_motion()
            && !self.background_options().reduced_motion;
        if !allow_motion || self.deck == Some(Deck::Settings) {
            self.layout.slide = None;
        }
        let columns = self.layout.measure(width, self.on_project());
        self.layout.logo.begin_frame(
            allow_motion && !self.layout.sliding() && self.dialog.active.is_none(),
            columns.overlay.then(|| viewport.width - px(columns.drawer)),
        );
        if self.layout.sliding() {
            window.request_animation_frame();
        }
        if satellite || !self.can_peek() {
            self.layout.peek.close();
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
        } else {
            self.main_body(columns, width, height, window, cx)
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        col()
            .relative()
            .size_full()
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
                    if w.finish_background_intensity(cx) || w.finish_scrollbar(cx) {
                        return;
                    }
                    w.end_preview_drag(cx);
                    if w.layout.resize.is_some() {
                        w.finish_resize(cx);
                    } else {
                        w.drag_out(win, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, window, cx| {
                if w.move_scrollbar(e, cx) {
                    return;
                }
                w.drag_background_intensity(e, cx);
                w.adjust_divider(e, cx);
                w.drag_preview(e, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    if w.finish_background_intensity(cx) || w.finish_scrollbar(cx) {
                        return;
                    }
                    w.end_drag(cx);
                    w.end_preview_drag(cx);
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
            .children(
                self.dialog
                    .active
                    .as_ref()
                    .map(|d| self.modal(d, viewport, cx)),
            )
            .children(self.dropdown_layer(viewport, cx))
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
                    .child(self.caret.cover())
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

impl Workspace {
    fn can_peek(&self) -> bool {
        self.layout.immersive()
            && self.dropdown.is_none()
            && !self.layout.sliding()
            && self.deck != Some(Deck::Settings)
            && self.dialog.active.is_none()
            && self.layout.resize.is_none()
            && !self.bot_confirming()
            && !(self.deck == Some(Deck::Hosts) && self.hosts.overlay_open())
            && !self.host_editor_active()
    }

    pub(super) fn on_workspace(&self) -> bool {
        self.deck.is_none() && !self.obs.visible
    }

    pub(super) fn has_inspector(&self) -> bool {
        self.on_workspace() || self.on_project()
    }

    fn main_body(
        &mut self,
        columns: Columns,
        width: f32,
        height: f32,
        window: &Window,
        cx: &mut Cx,
    ) -> Div {
        // Keep the sidebar and its scroll handles mounted across page changes.
        // On small windows, scroll the tool alone rather than hiding navigation.
        let inspect = self.has_inspector();
        let page_width = if inspect {
            columns.center
        } else {
            width - columns.sidebar
        }
        .max(MIN_TOOL_WIDTH);
        let page = deck::PageLayout::new(width, page_width);
        let content = match self.deck {
            Some(Deck::Settings) => return self.settings_view(width, height, cx),
            Some(Deck::Hosts) => self.hosts_view(page, cx),
            Some(Deck::ProjectAgent) => match &self.inspector.preview {
                Some(preview) => self.preview_panel(preview, cx).into_any_element(),
                None => self.project_agent(
                    deck::PageLayout::new(width, columns.center),
                    height - HEADER,
                    cx,
                ),
            },
            Some(Deck::ProjectHome) => match &self.inspector.preview {
                Some(preview) => self.preview_panel(preview, cx).into_any_element(),
                None => self.project_home(page, height - HEADER, cx),
            },
            Some(Deck::Bots) => self.bots_view(page, cx),
            None if self.obs.visible => self.observatory(page, cx),
            None => self.tiling(columns.center, height - HEADER, cx),
        };
        let center = div().flex_1().min_w_0().h_full();
        let center = if self.on_workspace()
            || self.deck == Some(Deck::ProjectAgent)
            || (inspect && self.inspector.preview.is_some())
        {
            center.child(content).into_any_element()
        } else {
            let mut viewport = center
                .id(("tool-viewport", self.deck.map_or(0, |d| d as usize + 1)))
                .overflow_x_scroll();
            // A vertical wheel gesture belongs to the inner page.
            viewport.style().restrict_scroll_to_axis = Some(true);
            viewport
                .child(
                    div()
                        .debug_selector(|| "tool-content".into())
                        .relative()
                        .w(px(page_width))
                        .h_full()
                        .overflow_hidden()
                        .child(content),
                )
                .into_any_element()
        };
        let show_drawer = inspect && columns.drawer > 0.;
        let mut body = row()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(columns.sidebar > 0., |row| {
                row.child(self.visible_sidebar(&columns, width, height, cx))
            })
            .child(center);
        if show_drawer {
            let right = self.inspector(columns.drawer, window, cx);
            body = if columns.overlay {
                body.child(
                    div()
                        .id("overlay")
                        .absolute()
                        .right_0()
                        .top_0()
                        .h_full()
                        .occlude()
                        .bg(rgb(SURFACE))
                        .child(self.caret.cover())
                        .child(right),
                )
            } else {
                body.child(right)
            };
        }
        body.when(
            columns.mode == SidebarMode::Full && !self.layout.sliding(),
            |row| row.child(self.resize_handle(Panel::Sidebar, columns.sidebar, cx)),
        )
        .when(show_drawer, |row| {
            row.child(self.resize_handle(Panel::Drawer, columns.drawer, cx))
        })
        .when(self.can_peek(), |row| {
            row.child(self.session_peek(height - HEADER, cx))
        })
    }
}
