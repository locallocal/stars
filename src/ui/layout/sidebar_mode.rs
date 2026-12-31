//! The title-bar button controls visibility. The footer controls density.
//! A missing preference lets the window choose between full and rail.
use super::*;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum SidebarMode {
    Full,
    Rail,
    Immersive,
}

const DURATION: Duration = Duration::from_millis(220);

#[derive(Clone, Copy)]
pub(super) struct Slide {
    start: Instant,
    from: f32,
    origin: SidebarMode,
}

impl State {
    pub(super) fn mode(&self) -> SidebarMode {
        self.sidebar_mode.unwrap_or(if self.compact {
            SidebarMode::Rail
        } else {
            SidebarMode::Full
        })
    }

    pub(in crate::ui) fn immersive(&self) -> bool {
        self.mode() == SidebarMode::Immersive
    }

    pub(in crate::ui) fn sliding(&self) -> bool {
        self.slide.is_some()
    }

    pub(super) fn sidebar_size(&self, width: f32) -> f32 {
        match self.mode() {
            SidebarMode::Full => self.expanded_width(width),
            SidebarMode::Rail => RAIL,
            SidebarMode::Immersive => 0.,
        }
    }

    pub(super) fn current_width(&mut self, width: f32, now: Instant) -> f32 {
        let target = self.sidebar_size(width);
        let Some(slide) = self.slide else {
            return target;
        };
        let elapsed = now.saturating_duration_since(slide.start);
        if elapsed >= DURATION {
            self.slide = None;
            return target;
        }
        let t = elapsed.as_secs_f32() / DURATION.as_secs_f32();
        let eased = t * t * (3. - 2. * t);
        slide.from + (target - slide.from) * eased
    }

    fn change_mode(&mut self, mode: SidebarMode, width: f32, now: Instant) {
        let from = self.current_width(width, now);
        let origin = self.mode();
        self.sidebar_mode = Some(mode);
        self.peek.close();
        let target = self.sidebar_size(width);
        self.slide = (from != target).then_some(Slide {
            start: now,
            from,
            origin,
        });
    }

    // Splits make room for the new pane without leaving immersive mode.
    pub(in crate::ui) fn make_room_for_split(&mut self) {
        if !self.immersive() {
            self.sidebar_mode = Some(SidebarMode::Rail);
        }
        self.slide = None;
        self.drawer = Some(false);
    }
}

impl Workspace {
    pub(in crate::ui) fn toggle_sidebar(&mut self, target: SidebarMode, window: &Window) {
        let mode = if self.layout.mode() == target {
            SidebarMode::Full
        } else {
            target
        };
        self.layout
            .change_mode(mode, window.viewport_size().width.into(), Instant::now());
        self.remember_layout();
    }

    pub(super) fn visible_sidebar(
        &mut self,
        columns: &Columns,
        width: f32,
        height: f32,
        cx: &Cx,
    ) -> AnyElement {
        use SidebarMode::*;
        let Some(slide) = self.layout.slide else {
            return self
                .sidebar_panel(columns.mode == Full, columns.sidebar, height, cx)
                .into_any_element();
        };
        // Clip a fixed-width panel so text never reflows into a sliver while
        // the window is transitioning. Fade between densities at the same
        // width in either direction, with only one navigation tree mounted.
        let expanded = self.layout.expanded_width(width);
        let density = matches!((slide.origin, columns.mode), (Full, Rail) | (Rail, Full));
        let (full, opacity) = if density {
            let fraction = (columns.sidebar - RAIL) / (expanded - RAIL);
            (fraction >= 0.4, ((fraction - 0.4) / 0.3).abs().min(1.))
        } else {
            (slide.origin == Full || columns.mode == Full, 1.)
        };
        let natural = if full { expanded } else { RAIL };
        div()
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .h_full()
            .w(px(columns.sidebar))
            .when(density, |d| d.bg(self.background_options().surface(SIDE)))
            .child(
                div()
                    .absolute()
                    .right_0()
                    .opacity(opacity)
                    .w(px(natural))
                    .h_full()
                    .child(self.sidebar_panel(full, natural, height, cx)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{DURATION, Instant, RAIL, SidebarMode, State};

    #[test]
    fn interrupted_slide_reverses_without_jumping_or_forgetting_width() {
        let now = Instant::now();
        let mut layout = State {
            sidebar_width: 332.,
            ..State::default()
        };
        layout.change_mode(SidebarMode::Immersive, 1280., now);
        assert_eq!(layout.current_width(1280., now), 332.);
        let halfway = now + DURATION / 2;
        assert_eq!(layout.current_width(1280., halfway), 166.);
        layout.change_mode(SidebarMode::Full, 1280., halfway);
        assert_eq!(layout.current_width(1280., halfway), 166.);
        assert_eq!(layout.current_width(1280., halfway + DURATION), 332.);
        assert!(!layout.sliding());
        layout.change_mode(SidebarMode::Rail, 1280., halfway + DURATION);
        assert_eq!(layout.current_width(1280., halfway + DURATION * 2), RAIL);
        assert_eq!(layout.sidebar_width, 332.);
    }
}
