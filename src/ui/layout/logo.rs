//! Both brand illustrations use a single display clock outside the cached workspace.
mod orbit;

use super::*;
use crate::extensions::themes::{self, NAV_ACCENT};
use std::{cell::RefCell, time::Duration};

const PERIOD: f32 = 3.2;
const INTERVAL: Duration = Duration::from_millis(40);

#[derive(Clone, Copy)]
struct Placement {
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

impl Placement {
    fn draw(self, window: &mut Window, paint: impl FnOnce(&mut Window, Bounds<Pixels>)) {
        window.with_content_mask(Some(ContentMask { bounds: self.clip }), |window| {
            paint(window, self.bounds);
        });
    }
}

type Slot = Rc<Cell<Option<Placement>>>;

// Prepaint runs before either desktop layer paints, even when the illustration
// belongs behind the workspace. The scroll viewport is part of the placement.
fn reserve(slot: &Slot, dimensions: Size<Pixels>, drawer_left: Option<Pixels>) -> AnyElement {
    let slot = slot.clone();
    canvas(
        move |bounds, window, _| {
            let mut clip = window.content_mask().bounds;
            // Floating inspectors are siblings, outside the scroll mask.
            if let Some(left) = drawer_left {
                clip.size.width = clip.size.width.min(left - clip.left());
            }
            slot.set((!clip.intersect(&bounds).is_empty()).then_some(Placement { bounds, clip }));
        },
        |_, _, _, _| (),
    )
    .w(dimensions.width)
    .h(dimensions.height)
    .flex_none()
    .into_any_element()
}

#[derive(Default)]
pub(in crate::ui) struct Logo {
    animate: Cell<bool>,
    drawer_left: Option<Pixels>,
    placement: Slot,
    orbit: Slot,
    clock: Rc<RefCell<background::Clock>>,
}

impl Logo {
    // Only clear when rebuilding the workspace. Cached frames reuse the last
    // actual layout, including the scroll position of the rail's first row.
    pub(super) fn begin_frame(&mut self, animate: bool, drawer_left: Option<Pixels>) {
        self.animate.set(animate);
        self.drawer_left = drawer_left;
        self.placement.set(None);
        self.orbit.set(None);
    }

    pub(in crate::ui) fn suspend(&self) {
        self.animate.set(false);
    }

    pub(super) fn mark(&self, side: f32) -> AnyElement {
        if !self.animate.get() {
            // Paint inline under sheets and during sidebar fades.
            return icon("logo", NAV_ACCENT, side).into_any_element();
        }
        reserve(&self.placement, size(px(side), px(side)), None)
    }

    pub(in crate::ui) fn orbit(&self, roomy: bool) -> AnyElement {
        let dimensions = if roomy {
            size(px(330.), px(119.))
        } else {
            size(px(230.), px(83.))
        };
        if self.animate.get() {
            return reserve(&self.orbit, dimensions, self.drawer_left);
        }
        let time = self.clock.borrow().seconds();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| orbit::paint(window, cx, bounds, time),
        )
        .w(dimensions.width)
        .h(dimensions.height)
        .flex_none()
        .into_any_element()
    }

    pub(in crate::ui) fn layers(
        &self,
        desktop: EntityId,
    ) -> (impl IntoElement + use<>, impl IntoElement + use<>) {
        // The launchpad is transparent. Draw below it so drawers, session
        // previews and notifications always occlude the orbit naturally.
        let orbit = self.orbit.clone();
        let placement = self.placement.clone();
        let clock = self.clock.clone();
        let underlay = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let active = (orbit.get().is_some() || placement.get().is_some())
                    && window.is_window_active();
                let time = clock.borrow_mut().sample(active, INTERVAL, window, desktop);
                if let Some(slot) = orbit.get() {
                    slot.draw(window, |win, b| orbit::paint(win, cx, b, time));
                }
            },
        )
        .absolute()
        .inset_0();
        let placement = self.placement.clone();
        let clock = self.clock.clone();
        let sidebar = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if let Some(slot) = placement.get() {
                    slot.draw(window, |win, b| paint(win, cx, b, clock.borrow().seconds()));
                }
            },
        )
        .absolute()
        .inset_0();
        (underlay, sidebar)
    }
}

fn pulse(time: f32, peak: f32, rise: f32, fall: f32) -> f32 {
    let distance = time - peak;
    let t = (1. - distance.abs() / if distance < 0. { rise } else { fall }).max(0.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
struct Star {
    mask: &'static str,
    pivot: (f32, f32),
    radius: f32,
    scale: f32,
    light: f32,
    opacity: f32,
}

fn twinkle(seconds: f32) -> (f32, f32, f32) {
    let t = seconds.rem_euclid(PERIOD);
    let breath = 0.5 - 0.5 * (std::f32::consts::TAU * (t + 0.29) / PERIOD).cos();
    let main = pulse(t, 0.81, 0.45, 0.67) + 0.35 * pulse(t, 2.08, 0.4, 0.55);
    let spark = pulse(t, 1.11, 0.27, 0.54) + 0.83 * pulse(t, 2.38, 0.24, 0.41);
    (breath, main, spark)
}

fn stars(seconds: f32) -> [Star; 2] {
    let (breath, main, spark) = twinkle(seconds);
    [
        Star {
            mask: "logo-primary",
            pivot: (10., 12.),
            radius: 11.,
            scale: 0.936 + 0.046 * breath + 0.065 * main,
            light: 0.88 * main + 0.12 * breath,
            opacity: 0.90 + 0.10 * main,
        },
        Star {
            mask: "logo-companion",
            pivot: (19., 5.),
            radius: 5.,
            scale: 0.71 + 0.08 * breath + 0.365 * spark,
            light: 0.94 * spark + 0.06 * breath,
            opacity: 0.59 + 0.41 * spark,
        },
    ]
}

fn paint(window: &mut Window, cx: &App, bounds: Bounds<Pixels>, seconds: f32) {
    let day = themes::is_light();
    let ink = Hsla::from(rgb(NAV_ACCENT));
    let accent = Hsla::from(rgb(GOLD));
    let highlight = accent.blend(white().opacity(if day { 0.30 } else { 0.92 }));
    let unit = bounds.size.width / 24.;
    for star in stars(seconds) {
        // Both masks retain the original 24-unit view box. Scale each about
        // its own centre so the tips move but the centres never drift.
        let offset = point(unit * star.pivot.0, unit * star.pivot.1);
        let center = bounds.origin + offset;
        let mask = |window: &mut Window, factor: f32, color| {
            let scale = star.scale * factor;
            let side = bounds.size.width * scale;
            let target = Bounds::new(center - offset * scale, size(side, side));
            components::paint_mask(window, cx, star.mask, target, size(px(32.), px(32.)), color);
        };
        if star.light > 0.01 {
            let diameter = unit * (star.radius * star.scale * (2.6 + 0.72 * star.light));
            components::paint_mask(
                window,
                cx,
                "sky-glow",
                Bounds::centered_at(center, size(diameter, diameter)),
                size(px(48.), px(48.)),
                accent.opacity(star.light * if day { 0.26 } else { 0.50 }),
            );
        }
        let rim = ink.blend(accent.opacity(star.light * 0.8));
        mask(
            window,
            1.,
            rim.blend(highlight.opacity(star.light * 0.24))
                .opacity(star.opacity),
        );
        if star.light > 0.01 {
            mask(window, 0.72, highlight.opacity(star.light * 0.85));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Act, Dialog, INTERVAL, PERIOD, SidebarMode, Workspace, background, settings, stars,
    };
    use crate::ui::tests::{act, fixture};
    use gpui::{
        Entity, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext, point, px, size,
    };

    fn activate(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        // Make the motion tests independent of the host's accessibility settings.
        view.update(cx, |w, cx| {
            w.layout.motion = Default::default();
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[test]
    fn stars_trade_peaks_and_loop_without_disappearing() {
        assert!(stars(0.81)[0].light > 0.95 && stars(0.81)[1].light < 0.1);
        assert!(stars(1.11)[1].light > 0.95 && stars(1.11)[0].light < 0.7);
        for (a, b) in stars(0.).into_iter().zip(stars(PERIOD)) {
            assert_eq!((a.light, a.scale, a.opacity), (b.light, b.scale, b.opacity));
        }
        for frame in 0..80 {
            for s in stars(frame as f32 * INTERVAL.as_secs_f32()) {
                assert!((0.59..=1.).contains(&s.opacity));
                assert!((0.7..1.16).contains(&s.scale));
                assert!((0.0..=1.).contains(&s.light));
            }
        }
    }

    #[gpui::test]
    fn logo_follows_the_visible_sidebar_and_yields_to_overlays(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        activate(&view, cx);
        let slot = view.read_with(cx, |w, _| w.layout.logo.placement.clone());
        let full = slot.get().expect("expanded").bounds;
        assert_eq!(full.size, size(px(27.), px(27.)));
        act(&view, cx, settings::open());
        assert_eq!(slot.get().unwrap().bounds, full);
        act(&view, cx, Act::Settings(settings::Action::Reset));
        assert!(slot.get().is_none());
        cx.simulate_keystrokes("escape escape");
        assert_eq!(slot.get().unwrap().bounds, full);
        act(&view, cx, Act::Modal(Dialog::Jump));
        assert!(slot.get().is_none());
        act(&view, cx, Act::Dismiss);
        for (mode, width) in [
            (SidebarMode::Rail, Some(22.)),
            (SidebarMode::Immersive, None),
            (SidebarMode::Full, Some(27.)),
        ] {
            view.update(cx, |w, cx| {
                w.layout.sidebar_mode = Some(mode);
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(slot.get().map(|s| s.bounds.size.width), width.map(px));
        }
        cx.deactivate_window();
        cx.run_until_parked();
        assert!(slot.get().is_none());
        activate(&view, cx);
        assert_eq!(slot.get().unwrap().bounds, full);
        act(&view, cx, Act::Settings(settings::Action::ToggleBackground));
        assert_eq!(slot.get().unwrap().bounds, full);
        act(&view, cx, Act::Settings(settings::Action::ReduceMotion));
        assert!(slot.get().is_none());
    }

    #[gpui::test]
    fn rail_clips_the_mark_then_stops_animating_offscreen(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(960.), px(470.)));
        activate(&view, cx);
        let slot = view.update(cx, |w, cx| {
            w.layout.sidebar_mode = Some(SidebarMode::Rail);
            let mut session = w.library.items[0].clone();
            for id in 8..30 {
                session.id = id;
                w.library.items.push(session.clone());
            }
            cx.notify();
            w.layout.logo.placement.clone()
        });
        cx.run_until_parked();
        for offset in [18., 40., 0.] {
            view.update(cx, |w, cx| {
                w.layout.rail.as_ref().unwrap().scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(offset),
                });
                cx.notify();
            });
            cx.run_until_parked();
            match slot.get() {
                Some(s) => {
                    assert!(offset < 40.);
                    assert_eq!(s.bounds.top() < s.clip.top(), offset > 0.);
                }
                None => assert_eq!(offset, 40.),
            }
        }
    }

    #[gpui::test]
    fn desktop_ticks_reuse_the_cached_workspace(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        activate(&view, cx);
        let desktop = cx.update(|win, _| win.root::<background::Desktop>().flatten().unwrap());
        let slot = view.read_with(cx, |w, _| w.layout.logo.placement.clone());
        let full = slot.get().unwrap().bounds;
        act(&view, cx, Act::New);
        let orbit = view.read_with(cx, |w, _| w.layout.logo.orbit.clone());
        let art = orbit.get().unwrap().bounds;
        assert_eq!(art.size, size(px(330.), px(119.)));
        assert!(
            view.update(cx, |w, _| w.layout.host_bounds.take())
                .is_some()
        );
        for _ in 0..3 {
            desktop.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            assert_eq!(slot.get().unwrap().bounds, full);
            assert_eq!(orbit.get().unwrap().bounds, art);
            assert!(view.read_with(cx, |w, _| w.layout.host_bounds.is_none()));
        }
    }

    #[gpui::test]
    fn launch_art_only_animates_on_visible_unobstructed_launchpads(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1280.), px(850.)));
        activate(&view, cx);
        let slot = view.read_with(cx, |w, _| w.layout.logo.orbit.clone());
        assert!(slot.get().is_none());
        act(&view, cx, Act::New);
        let art = slot.get().unwrap().bounds;
        act(&view, cx, Act::Modal(Dialog::Quick));
        assert!(slot.get().is_none());
        act(&view, cx, Act::Dismiss);
        assert_eq!(slot.get().unwrap().bounds, art);
        act(&view, cx, settings::open());
        assert!(slot.get().is_none());
        cx.simulate_keystrokes("escape");
        assert_eq!(slot.get().unwrap().bounds, art);
        act(&view, cx, Act::Session(7));
        assert!(slot.get().is_none());
        act(&view, cx, Act::New);
        view.update(cx, |w, cx| {
            w.project = None;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(slot.get().unwrap().bounds.size, art.size);
        cx.deactivate_window();
        cx.run_until_parked();
        assert!(slot.get().is_none());
        activate(&view, cx);
        assert!(slot.get().is_some());
        act(&view, cx, Act::Settings(settings::Action::ReduceMotion));
        assert!(slot.get().is_none());
    }

    #[gpui::test]
    fn floating_inspector_clips_only_the_orbit(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(820.), px(810.)));
        activate(&view, cx);
        view.update(cx, |w, cx| {
            w.layout.sidebar_mode = Some(SidebarMode::Full);
            w.layout.drawer = Some(true);
            w.layout.drawer_width = 340.;
            cx.notify();
        });
        act(&view, cx, Act::New);
        let orbit = view.read_with(cx, |w, _| w.layout.logo.orbit.clone());
        let visible = orbit.get().unwrap();
        assert_eq!(visible.clip.right(), px(480.));
        assert!(visible.bounds.right() > visible.clip.right());
        view.update(cx, |w, cx| {
            w.layout.drawer_width = 600.;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(orbit.get().is_none());
        assert!(view.read_with(cx, |w, _| w.layout.logo.placement.get().is_some()));
    }

    #[gpui::test]
    fn compact_orbit_tracks_clipping_without_a_sidebar(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(820.), px(420.)));
        activate(&view, cx);
        view.update(cx, |w, cx| {
            w.layout.sidebar_mode = Some(SidebarMode::Immersive);
            cx.notify();
        });
        act(&view, cx, Act::New);
        let (orbit, mark) = view.read_with(cx, |w, _| {
            (w.layout.logo.orbit.clone(), w.layout.logo.placement.clone())
        });
        assert!(mark.get().is_none());
        let art = orbit.get().unwrap().bounds;
        assert_eq!(art.size, size(px(230.), px(83.)));
        for delta in [-44., -300., 400.] {
            cx.simulate_event(ScrollWheelEvent {
                position: art.center(),
                delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
                ..Default::default()
            });
            cx.run_until_parked();
            if delta == -44. {
                let visible = orbit.get().unwrap();
                assert!(visible.bounds.top() < visible.clip.top());
            } else if delta < 0. {
                assert!(orbit.get().is_none());
            } else {
                assert_eq!(orbit.get().unwrap().bounds, art);
            }
        }
    }
}
