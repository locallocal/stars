use super::{
    Act, Action, Duration, HealthSample, History, Instant, Period, Rc, State, Timeline, Update,
    WindowSize, capacity, memory_pct, rate, record_sample,
};
use crate::ui::tests::{act, fixture};
use gpui::{
    Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext, point, px, size,
};

fn sample(at: Instant, n: u64) -> HealthSample {
    HealthSample {
        at: Some(at),
        cpu: (n % 100) as f32,
        memory_gb: 12.,
        total_memory_gb: 24.,
        network: Some((n as f64 * 1500., 75.)),
        disk_space: Some((400 << 30, 512 << 30)),
        disk_io: Some((30., 8_677_233.)),
    }
}

#[test]
fn history_prunes_old_samples_and_ignores_out_of_order_delivery() {
    let start = Instant::now();
    let mut history = History::new();
    for i in 0..=260 {
        record_sample(
            &mut history,
            sample(start + Duration::from_millis(i * 1500), i),
        );
    }
    record_sample(&mut history, sample(start, 0));
    assert_eq!(history.len(), 201);
    assert_eq!(history[0].cpu, 60.);
    let history = Rc::new(history);
    let minute = Timeline::new(&history, &State::default());
    assert_eq!(minute.samples().count(), 41);
    assert_eq!(minute.nearest(0.), history[160].at);
    assert_eq!(minute.nearest(1.), history[200].at);
    let five = Timeline::new(
        &history,
        &State {
            window: WindowSize::FiveMinutes,
            cursor: five_minute_midpoint(&history),
            ..Default::default()
        },
    );
    assert_eq!(five.samples().count(), 201);
    assert_eq!(five.sample().unwrap().at, history[100].at);
    assert_eq!(five.nearest(0.5), five.sample().unwrap().at);
}

fn five_minute_midpoint(history: &History) -> Option<Instant> {
    Some(history.back()?.at? - Duration::from_secs(150))
}

#[test]
fn gaps_do_not_extrapolate_or_retain_stale_cursors() {
    let now = Instant::now();
    let later = now + Duration::from_secs(40);
    let history = Rc::new(History::from([sample(now, 1), sample(later, 2)]));
    let timeline = Timeline::new(
        &history,
        &State {
            cursor: Some(now + Duration::from_secs(10)),
            ..Default::default()
        },
    );
    assert!(timeline.selected.is_none());
    assert!(timeline.nearest(0.65).is_none());
    assert!(timeline.nearest(0.).is_none());
    assert_eq!(timeline.nearest(1.), Some(later));
    assert_eq!(timeline.sample().unwrap().cpu, 2.);
}

#[test]
fn formatters_keep_transfer_rates_distinct_from_capacity() {
    assert_eq!(rate(0.), "0 B/s");
    assert_eq!(rate(999.6), "1.0 kB/s");
    assert_eq!(rate(9_750_000.), "9.8 MB/s");
    assert_eq!(rate(2_100_000_000.), "2.1 GB/s");
    assert_eq!(rate(f64::NAN), "—");
    assert_eq!(capacity((60 << 30, 512 << 30)), "60.0 / 512.0 GiB");
    assert_eq!(capacity((512 << 30, 2 << 40)), "0.5 / 2.0 TiB");
    assert!(memory_pct(&HealthSample::default()).is_none());
    assert_eq!(memory_pct(&sample(Instant::now(), 0)), Some(50.));
}

fn scroll_to_monitor(cx: &mut VisualTestContext) {
    let body = cx.debug_bounds("tool-body").unwrap();
    // Scroll the page gutter so nested usage and account lists don't take the event.
    cx.simulate_event(ScrollWheelEvent {
        position: point(body.left() + px(6.), body.center().y),
        delta: ScrollDelta::Pixels(point(px(0.), px(-4_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("plot-disk")
            .unwrap()
            .is_contained_within(&body)
    );
}

#[gpui::test]
fn monitor_scrubs_all_series_and_stays_independent_of_ledger_filters(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1500.), px(970.)));
    act(&view, cx, Act::Dashboard);
    let start = Instant::now();
    let first = sample(start, 0);
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            for i in 0..=200 {
                w.update(
                    Update::Health(sample(start + Duration::from_millis(i * 1500), i)),
                    win,
                    cx,
                );
            }
            cx.notify();
        })
    });
    cx.run_until_parked();
    scroll_to_monitor(cx);
    let area = cx.debug_bounds("plot-network").unwrap();
    assert!(area.is_contained_within(&cx.debug_bounds("tool-body").unwrap()));
    assert!(area.size.height >= px(96.));
    cx.simulate_mouse_move(area.center(), None, Modifiers::none());
    view.read_with(cx, |w, _| {
        let timeline = Timeline::new(&w.health, &w.obs.monitor);
        assert_eq!(timeline.selected, Some(180));
        assert_eq!(timeline.sample().unwrap().network, Some((270_000., 75.)));
        assert_eq!(timeline.sample().unwrap().cpu, 80.);
    });
    let range = cx.debug_bounds("monitor-5m").unwrap();
    cx.simulate_mouse_move(range.center(), None, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.obs.monitor.cursor.is_none()));
    cx.simulate_click(range.center(), Modifiers::none());
    act(&view, cx, Act::Obs(Action::Pick(0, Some("kimi".into()))));
    act(&view, cx, Act::Obs(Action::Period(Period::Yesterday)));
    view.read_with(cx, |w, _| {
        assert_eq!(w.obs.monitor.window, WindowSize::FiveMinutes);
        assert_eq!(
            Timeline::new(&w.health, &w.obs.monitor).nearest(0.),
            first.at
        );
    });
    let expanded = cx.debug_bounds("observatory-monitor").unwrap().size.height;
    let toggle = cx.debug_bounds("monitor-toggle").unwrap().center();
    cx.simulate_mouse_move(toggle, None, Modifiers::none());
    cx.simulate_click(toggle, Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.obs.monitor.collapsed));
    assert!(cx.debug_bounds("observatory-monitor").unwrap().size.height < expanded / 2.);
    let toggle = cx.debug_bounds("monitor-toggle").unwrap().center();
    cx.simulate_mouse_move(toggle, None, Modifiers::none());
    cx.simulate_click(toggle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("observatory-monitor").unwrap().size.height,
        expanded
    );
}

#[gpui::test]
fn resource_plots_align_for_large_fonts_and_narrow_windows(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    act(&view, cx, Act::Dashboard);
    for (width, font, columns) in [
        (720., 19, 1),
        (720., 13, 2),
        (980., 13, 2),
        (1360., 13, 4),
        (1500., 11, 4),
    ] {
        cx.simulate_resize(size(px(width), px(1080.)));
        view.update(cx, |w, cx| {
            w.health = Rc::new(History::from([sample(Instant::now(), 44)]));
            w.change_prefs(cx, |p| p.ui_size = font);
            cx.notify();
        });
        cx.run_until_parked();
        scroll_to_monitor(cx);
        let section = cx.debug_bounds("observatory-monitor").unwrap();
        let cards = [
            "monitor-cpu",
            "monitor-memory",
            "monitor-network",
            "monitor-disk",
        ]
        .map(|name| cx.debug_bounds(name).unwrap());
        let plots = ["plot-cpu", "plot-memory", "plot-network", "plot-disk"]
            .map(|name| cx.debug_bounds(name).unwrap());
        for (i, card) in cards.iter().enumerate() {
            assert!(
                card.is_contained_within(&section),
                "{width}: {card:?} / {section:?}"
            );
            assert!(plots[i].is_contained_within(card));
            assert!(plots[i].size.height >= px(96.));
            if i % columns != 0 {
                assert!(cards[i - 1].right() < card.left(), "{width}: {cards:?}");
                assert_eq!(plots[i - 1].top(), plots[i].top());
            } else if i > 0 {
                assert!(
                    cards[i - columns].bottom() < card.top(),
                    "{width}: {cards:?}"
                );
                assert_eq!(cards[i - columns].left(), card.left());
            }
        }
    }
}
