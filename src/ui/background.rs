//! One backdrop per window. Cache the two sibling views independently so
//! neither terminal output nor an animation tick rebuilds the other layer.
use super::*;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

mod paint;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Dots,
    Meteors,
    Stars,
    Rain,
    Orbits,
    Fireflies,
    Bokeh,
    Aurora,
    Noise,
}

impl Kind {
    pub(super) const ALL: [Self; 9] = [
        Self::Dots,
        Self::Meteors,
        Self::Stars,
        Self::Rain,
        Self::Orbits,
        Self::Fireflies,
        Self::Bokeh,
        Self::Aurora,
        Self::Noise,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Dots => "点阵",
            Self::Meteors => "流星",
            Self::Stars => "满天闪星",
            Self::Rain => "雨夜",
            Self::Orbits => "星轨",
            Self::Fireflies => "萤火",
            Self::Bokeh => "光斑",
            Self::Aurora => "极光",
            Self::Noise => "电子噪声",
        }
    }

    fn interval(self) -> Duration {
        Duration::from_millis(match self {
            Self::Dots | Self::Bokeh | Self::Noise => 100,
            Self::Stars | Self::Aurora => 80,
            Self::Orbits | Self::Fireflies => 50,
            Self::Rain | Self::Meteors => 33,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub enabled: bool,
    pub kind: Kind,
    pub intensity: u8,
    pub reduced_motion: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            kind: Kind::Stars,
            intensity: 25,
            reduced_motion: false,
        }
    }
}

impl Options {
    fn visible(self) -> bool {
        self.enabled && self.intensity > 0
    }

    fn animate(self, active: bool) -> bool {
        self.visible() && active && !self.reduced_motion
    }

    // Fade back to opaque colors at the low end of the slider.
    pub(super) fn surface(self, token: u32) -> Hsla {
        let color = Hsla::from(rgb(token));
        if !self.visible() {
            return color;
        }
        let transparency = match token {
            SIDE => 0.54,
            SURFACE => 0.38,
            _ => 0.,
        };
        color.opacity(1. - transparency * (f32::from(self.intensity) / 25.).min(1.))
    }

    // Fine grain can show through chat surfaces. Keep brighter effects
    // outside the message cards, and keep terminal and diff fills opaque.
    pub(super) fn chat_surface(self) -> Hsla {
        if self.kind == Kind::Noise {
            self.surface(SURFACE)
        } else {
            rgb(SURFACE).into()
        }
    }
}

/// All swatches use the actual renderer at a fixed representative frame.
/// They never request their own animation frames.
pub(super) fn preview(kind: Kind) -> impl IntoElement {
    paint::layer(kind, 0., 1., true)
}

pub(super) struct Desktop {
    pub(super) workspace: Entity<Workspace>,
    backdrop: Entity<Backdrop>,
}

struct Backdrop {
    workspace: Entity<Workspace>,
    last_options: Options,
    clock: Clock,
    #[cfg(test)]
    renders: usize,
}

impl Desktop {
    pub(super) fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut App) -> Self {
        let backdrop = cx.new(|cx: &mut Context<Backdrop>| {
            cx.observe(&workspace, |layer, workspace, cx| {
                if layer.last_options != effective_options(workspace.read(cx)) {
                    cx.notify();
                }
            })
            .detach();
            cx.observe_window_activation(window, |_, _, cx| cx.notify())
                .detach();
            Backdrop {
                workspace: workspace.clone(),
                last_options: effective_options(workspace.read(cx)),
                clock: Clock::default(),
                #[cfg(test)]
                renders: 0,
            }
        });
        Self {
            workspace,
            backdrop,
        }
    }
}

fn effective_options(workspace: &Workspace) -> Options {
    let mut options = workspace.background_options();
    options.reduced_motion |= workspace.system_reduced_motion();
    options
}

/// Window commands and detached-session updates always target the workspace.
#[derive(Clone, Copy)]
pub(super) struct Handle(pub(super) WindowHandle<Desktop>);
impl Handle {
    pub(super) fn update<T>(
        self,
        cx: &mut App,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Cx) -> T,
    ) -> anyhow::Result<T> {
        self.0.update(cx, |desktop, window, cx| {
            desktop.workspace.update(cx, |w, cx| f(w, window, cx))
        })
    }
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.workspace.read(cx);
        let (orbit, sidebar) = workspace.layout.logo.layers(cx.entity_id());
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(CANVAS))
            .child(
                AnyView::from(self.backdrop.clone())
                    .cached(StyleRefinement::default().absolute().size_full()),
            )
            .child(orbit)
            .child(
                AnyView::from(self.workspace.clone())
                    .cached(StyleRefinement::default().size_full()),
            )
            .child(sidebar)
            .child(workspace.caret.layer(cx.entity_id()))
    }
}

impl Render for Backdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let options = effective_options(self.workspace.read(cx));
        // Start on the swatch's representative frame, never in a gap
        // between meteors. Changing strength keeps the animation continuous.
        if self.last_options.kind != options.kind {
            self.clock.restart();
        }
        self.last_options = options;
        let animate = options.animate(window.is_window_active());
        let time = self
            .clock
            .sample(animate, options.kind.interval(), window, cx.entity_id());
        let time = if options.reduced_motion { 0. } else { time };
        if !options.visible() {
            return Empty.into_any_element();
        }
        paint::layer(
            options.kind,
            time,
            f32::from(options.intensity) * 0.01,
            false,
        )
    }
}

// GPUI's display link pauses for occluded macOS windows. Each layer keeps
// at most one pending callback and stops when the window loses focus.
#[derive(Default)]
pub(super) struct Clock {
    seconds: f64,
    last: Option<Instant>,
    due: Rc<Cell<Option<Instant>>>,
}

impl Clock {
    pub(super) fn seconds(&self) -> f32 {
        self.seconds as f32
    }

    fn restart(&mut self) {
        self.due.set(None);
        *self = Self::default();
    }

    pub(super) fn sample(
        &mut self,
        animate: bool,
        interval: Duration,
        window: &Window,
        id: EntityId,
    ) -> f32 {
        if animate {
            let now = Instant::now();
            if let Some(last) = self.last.replace(now) {
                // Resume without jumping ahead after a hidden window or sleep.
                self.seconds += now.duration_since(last).as_secs_f64().min(0.15);
            }
            if self.due.get().is_none() {
                self.due.set(Some(now + interval));
                schedule(window, id, self.due.clone());
            }
        } else {
            self.last = None;
            // A queued callback can outlive a quick off/on transition.
            // Retire its slot so it cannot consume the next animation's tick.
            if self.due.take().is_some() {
                self.due = Rc::default();
            }
        }
        self.seconds()
    }
}

fn schedule(window: &Window, id: EntityId, due: Rc<Cell<Option<Instant>>>) {
    window.on_next_frame(move |window, cx| {
        let Some(deadline) = due.get() else { return };
        if !window.is_window_active() {
            due.set(None);
        } else if Instant::now() >= deadline {
            due.set(None);
            cx.notify(id);
        } else {
            schedule(window, id, due);
        }
    });
}
