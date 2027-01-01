use super::{CODE, Clock, Desktop, Kind, Options, SIDE, settings};
use crate::ui::tests::{act, fixture};
use gpui::{Modifiers, TestAppContext, px, size};

#[test]
fn static_and_hidden_scenes_never_animate() {
    let default = Options::default();
    assert!(default.animate(true));
    assert!(!default.animate(false));
    let still = Options {
        reduced_motion: true,
        ..default
    };
    assert!(still.visible());
    assert!(!still.animate(true));
    assert!(still.surface(SIDE).a < 1.);
    assert_eq!(still.surface(CODE).a, 1.);
    for hidden in [
        Options {
            enabled: false,
            ..default
        },
        Options {
            intensity: 0,
            ..default
        },
    ] {
        assert!(!hidden.visible());
        assert!(!hidden.animate(true));
        assert_eq!(hidden.surface(SIDE).a, 1.);
    }
}

#[test]
fn only_noise_shows_through_chat_and_never_through_code() {
    for kind in Kind::ALL {
        let options = Options {
            kind,
            ..Options::default()
        };
        assert_eq!(options.chat_surface().a < 1., kind == Kind::Noise);
        assert_eq!(options.surface(CODE).a, 1.);
        for hidden in [
            Options {
                enabled: false,
                ..options
            },
            Options {
                intensity: 0,
                ..options
            },
        ] {
            assert_eq!(hidden.chat_surface().a, 1.);
            assert!(!hidden.animate(true));
        }
    }
}

#[gpui::test]
fn repeated_redraws_share_one_tick_and_disabling_retires_it(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.update(|window, _| {
        let mut clock = Clock::default();
        let id = view.entity_id();
        let interval = Kind::Stars.interval();
        clock.sample(true, interval, window, id);
        let pending = clock.due.clone();
        let deadline = pending.get().unwrap();
        clock.sample(true, interval, window, id);
        assert_eq!(clock.due.get(), Some(deadline));
        let paused = clock.sample(false, interval, window, id);
        assert!(pending.get().is_none());
        assert_eq!(paused, clock.sample(true, interval, window, id));
        assert!(pending.get().is_none() && clock.due.get().is_some());
        clock.sample(false, interval, window, id);
    });
}

#[gpui::test]
fn backdrop_frames_reuse_foreground_and_preserve_clicks(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    let desktop = cx.update(|window, _| window.root::<Desktop>().flatten().unwrap());
    let backdrop = desktop.read_with(cx, |desktop, _| desktop.backdrop.clone());
    cx.simulate_resize(size(px(1360.), px(1040.)));
    act(&view, cx, settings::open());
    let noise = cx.debug_bounds("background-noise").unwrap().center();
    cx.simulate_click(noise, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        backdrop.read_with(cx, |b, _| b.last_options.kind),
        Kind::Noise
    );
    let button = cx.debug_bounds("background-meteors").unwrap().center();
    let before = backdrop.read_with(cx, |b, _| b.renders);
    for _ in 0..3 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    assert_eq!(backdrop.read_with(cx, |b, _| b.renders), before);
    // Workspace::render records the window bounds. Clearing them without
    // notifying lets us observe whether GPUI actually reused its cached view.
    assert!(
        view.update(cx, |w, _| w.layout.host_bounds.take())
            .is_some()
    );
    for _ in 0..3 {
        backdrop.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    assert!(backdrop.read_with(cx, |b, _| b.renders) > before);
    assert!(view.read_with(cx, |w, _| w.layout.host_bounds.is_none()));
    backdrop.update(cx, |b, _| b.clock.seconds = 5.);
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    backdrop.read_with(cx, |b, _| {
        assert_eq!(b.last_options.kind, Kind::Meteors);
        assert!(b.clock.seconds < 1.);
    });
    view.read_with(cx, |w, _| {
        assert_eq!(w.background_options().kind, Kind::Meteors);
        assert!(w.layout.host_bounds.is_some());
    });
}
