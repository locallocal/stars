//! Preferred widths are only changed by a gesture. A temporary window constraint
//! must never replace a preference when the user switches pages or resizes.
use super::*;

const COMPACT_WINDOW: f32 = 1100.;
const MIN_CENTER: f32 = 360.;
const MIN_SETTINGS: f32 = 460.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Panel {
    Sidebar,
    Drawer,
}

struct Widths {
    min: f32,
    default: f32,
    max: f32,
}

impl Panel {
    fn widths(self) -> Widths {
        match self {
            Self::Sidebar => Widths {
                min: 200.,
                default: 260.,
                max: 400.,
            },
            Self::Drawer => Widths {
                min: 260.,
                default: 340.,
                max: 600.,
            },
        }
    }

    pub(in crate::ui) fn normalize(self, saved: f32) -> f32 {
        let Widths { min, max, .. } = self.widths();
        if saved > 0. {
            saved.clamp(min, max)
        } else {
            0.
        }
    }

    fn preferred(self, saved: f32) -> f32 {
        let width = self.normalize(saved);
        if width == 0. {
            self.widths().default
        } else {
            width
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Resize {
    panel: Panel,
    down_x: f32,
    initial: f32,
    preferred: f32,
    reset: bool,
}

impl State {
    pub(in crate::ui) fn expanded_width(&self, width: f32) -> f32 {
        let panel = Panel::Sidebar;
        panel
            .preferred(self.sidebar_width)
            .min((width - MIN_SETTINGS).max(panel.widths().min))
    }

    fn available_drawer(available: f32, project: bool) -> (bool, f32) {
        let min = Panel::Drawer.widths().min;
        let center = if project { MIN_TOOL_WIDTH } else { MIN_CENTER };
        let overlay = available < center + min;
        // Leave room to reach the sidebar even when the inspector floats.
        let maximum = available - if overlay { RAIL } else { center };
        (overlay, maximum.max(min))
    }

    pub(super) fn measure(&mut self, width: f32, project: bool) -> Columns {
        self.compact = width < COMPACT_WINDOW;
        let mode = self.mode();
        let sidebar = self.current_width(width, std::time::Instant::now());
        let (overlay, maximum) = Self::available_drawer(width - sidebar, project);
        self.drawer_open = self.drawer.unwrap_or(!self.compact && !overlay);
        let drawer = if self.drawer_open {
            Panel::Drawer.preferred(self.drawer_width).min(maximum)
        } else {
            0.
        };
        Columns {
            mode,
            sidebar,
            drawer,
            overlay: overlay && drawer > 0.,
            center: width - sidebar - if overlay { 0. } else { drawer },
        }
    }

    fn preferred_mut(&mut self, panel: Panel) -> &mut f32 {
        match panel {
            Panel::Sidebar => &mut self.sidebar_width,
            Panel::Drawer => &mut self.drawer_width,
        }
    }
}

impl Workspace {
    pub(in crate::ui) fn resize_handle(&self, panel: Panel, shown: f32, cx: &Cx) -> Stateful<Div> {
        let id = match panel {
            Panel::Sidebar => "resize-sidebar",
            Panel::Drawer => "resize-drawer",
        };
        let active = self.layout.resize.is_some_and(|r| r.panel == panel);
        let hit = px(8.);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .top_0()
            .h_full()
            .w(hit)
            .when(panel == Panel::Sidebar, |d| d.left(px(shown) - hit / 2.))
            .when(panel == Panel::Drawer, |d| d.right(px(shown) - hit / 2.))
            .cursor(CursorStyle::ResizeLeftRight)
            .occlude()
            .group(id)
            .flex()
            .justify_center()
            .child(
                div()
                    .h_full()
                    .w(px(2.))
                    .group_hover(id, |s| s.bg(rgb(BLUE)))
                    .when(active, |s| s.bg(rgb(BLUE))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    w.layout.slide = None;
                    w.layout.peek.close();
                    w.layout.resize = Some(Resize {
                        panel,
                        down_x: e.position.x.into(),
                        initial: shown,
                        preferred: *w.layout.preferred_mut(panel),
                        reset: e.click_count == 2,
                    });
                    cx.notify();
                }),
            )
    }

    // Capture the entire window while dragging, including terminal cells with
    // mouse reporting enabled, pane dividers and the floating inspector.
    pub(super) fn resize_capture(&self, width: f32, cx: &Cx) -> Div {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_move(cx.listener(move |w, e: &MouseMoveEvent, _, cx| {
                let Some(drag) = w.layout.resize else { return };
                if !e.dragging() {
                    w.finish_resize(cx);
                    return;
                }
                let dx = f32::from(e.position.x) - drag.down_x;
                if drag.reset {
                    return;
                }
                let (target, max) = match drag.panel {
                    Panel::Sidebar => (drag.initial + dx, width - MIN_SETTINGS),
                    Panel::Drawer => (
                        drag.initial - dx,
                        State::available_drawer(
                            width - w.layout.sidebar_size(width),
                            w.deck == Some(Deck::ProjectHome),
                        )
                        .1,
                    ),
                };
                let limits = drag.panel.widths();
                let visible = target.clamp(limits.min, max.clamp(limits.min, limits.max));
                // A vertical drag or a drag against a window limit must not
                // discard an existing preference for a larger window.
                let next = if visible == drag.initial {
                    drag.preferred
                } else {
                    visible
                };
                let preferred = w.layout.preferred_mut(drag.panel);
                if *preferred != next {
                    *preferred = next;
                    cx.notify();
                }
            }))
    }

    pub(in crate::ui) fn finish_resize(&mut self, cx: &mut Cx) {
        if let Some(drag) = self.layout.resize.take() {
            // Keep the capture until mouse-up so resetting a wide panel cannot
            // send an unmatched release to the newly exposed terminal.
            if drag.reset {
                *self.layout.preferred_mut(drag.panel) = 0.;
            }
            self.remember_layout();
            cx.notify();
        }
    }
}
