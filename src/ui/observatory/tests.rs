use super::{Action, Bucket, Metric, NaiveDate, Period, Report, State, TimeDelta};
use crate::ui::{
    Act,
    tests::{act, fixture},
};
use gpui::TestAppContext;

#[gpui::test]
fn periods_stay_reachable_while_the_dashboard_scrolls(cx: &mut TestAppContext) {
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, point, px, size};

    let (view, cx, _recv) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(650.)));
    act(&view, cx, Act::Dashboard);
    let header = cx.debug_bounds("tool-header").unwrap();
    let period = cx.debug_bounds("obs-period-1").unwrap();
    let first = cx.debug_bounds("obs-filter-0").unwrap();
    let last = cx.debug_bounds("obs-filter-4").unwrap();
    let monitor = cx.debug_bounds("observatory-monitor").unwrap();
    assert!(header.bottom() <= period.top() && period.bottom() <= first.top());
    assert!(first.bottom() < last.top() && last.bottom() < monitor.top());
    assert_eq!(first.left(), monitor.left());
    assert_eq!(last.right(), monitor.right());
    assert!(monitor.top() > cx.debug_bounds("observatory-ticket").unwrap().bottom());
    cx.simulate_click(last.center(), Modifiers::none());
    assert!(view.read_with(cx, |w, _| {
        w.dropdown_open(crate::ui::dropdown::Kind::Usage(4))
    }));
    cx.simulate_keystrokes("escape");
    cx.simulate_event(ScrollWheelEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("observatory-monitor").unwrap().top() < monitor.top());
    assert_eq!(cx.debug_bounds("tool-header").unwrap(), header);
    assert_eq!(cx.debug_bounds("obs-period-1").unwrap(), period);
    cx.simulate_click(period.center(), Modifiers::none());
    assert_eq!(view.read_with(cx, |w, _| w.obs.period), Period::Today);
}

#[gpui::test]
fn dashboard_scrollbar_stays_at_the_visible_edge_and_disappears_when_content_fits(
    cx: &mut TestAppContext,
) {
    use crate::ui::layout::SidebarMode;
    use gpui::{Modifiers, MouseButton, point, px, size};

    let (view, cx, _) = fixture(cx);
    view.update(cx, |w, _| w.layout.sidebar_mode = Some(SidebarMode::Full));
    act(&view, cx, Act::Dashboard);
    for width in [720., 1440.] {
        cx.simulate_resize(size(px(width), px(670.)));
        cx.run_until_parked();
        let track = cx.debug_bounds("page-scrollbar").unwrap();
        let body = cx.debug_bounds("tool-body").unwrap();
        let header = cx.debug_bounds("tool-header").unwrap();
        let period = cx.debug_bounds("obs-period-1").unwrap();
        assert_eq!(track.right(), px(width));
        assert_eq!(track.top(), body.top());
        assert_eq!(track.bottom(), body.bottom());
        if width == 720. {
            assert!(body.right() > track.right());
        }
        let top = point(track.center().x, track.top() + px(2.));
        let end = point(track.center().x, track.bottom() - px(1.));
        cx.simulate_mouse_down(top, MouseButton::Left, Modifiers::none());
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_some()));
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
        let monitor = cx.debug_bounds("observatory-monitor").unwrap();
        assert!(monitor.bottom() <= track.bottom() && monitor.bottom() > track.top());
        assert_eq!(header, cx.debug_bounds("tool-header").unwrap());
        assert_eq!(period, cx.debug_bounds("obs-period-1").unwrap());
        cx.simulate_click(top, Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("obs-filter-0")
                .unwrap()
                .is_contained_within(&body)
        );
    }
    cx.simulate_resize(size(px(1440.), px(3200.)));
    cx.run_until_parked();
    let body = cx.debug_bounds("tool-body").unwrap();
    assert!(cx.debug_bounds("observatory-monitor").unwrap().bottom() < body.bottom());
    let edge = point(body.right() - px(5.), body.center().y);
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
fn filter_popups_leave_charts_in_place_and_scroll_independently(cx: &mut TestAppContext) {
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, point, px, size};
    let (view, cx, _commands) = fixture(cx);
    cx.simulate_resize(size(px(1270.), px(680.)));
    view.update(cx, |w, _| {
        w.replace_buckets(
            (0..75)
                .map(|i| Bucket {
                    day: chrono::Local::now().date_naive().to_string(),
                    run: i,
                    agent: "codex".into(),
                    root: format!("/work/{i:02}"),
                    model: format!("model-{i:02}"),
                    ..Default::default()
                })
                .collect(),
        );
    });
    act(&view, cx, Act::Dashboard);
    let chart = cx.debug_bounds("observatory-usage").unwrap();
    for name in [
        "obs-filter-0",
        "obs-filter-1",
        "obs-filter-2",
        "obs-filter-4",
        "obs-filter-3",
    ] {
        let field = cx.debug_bounds(name).unwrap();
        cx.simulate_click(field.center(), Modifiers::none());
        let list = cx.debug_bounds("dropdown-panel").unwrap();
        assert!(
            list.top() >= field.bottom() && list.left() <= field.left() + px(1.),
            "{name}: trigger {field:?}, popup {list:?}"
        );
        assert!(list.right() <= px(1270.) && list.bottom() < px(680.));
        assert_eq!(chart, cx.debug_bounds("observatory-usage").unwrap());
        assert!(
            cx.debug_bounds("obs-pick-0")
                .unwrap()
                .is_contained_within(&list)
        );
    }
    let list = cx.debug_bounds("dropdown-panel").unwrap();
    cx.simulate_event(ScrollWheelEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-600.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("obs-pick-20")
            .unwrap()
            .is_contained_within(&list)
    );
    assert_eq!(chart, cx.debug_bounds("observatory-usage").unwrap());
    cx.simulate_keystrokes("end");
    assert!(
        cx.debug_bounds("obs-pick-75")
            .unwrap()
            .is_contained_within(&list)
    );
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |w, _| {
        assert!(w.dropdown.is_none());
        assert_eq!(
            w.obs.filters,
            [None, None, None, Some("model-74".into()), None]
        );
    });
    let field = cx.debug_bounds("obs-filter-3").unwrap();
    cx.simulate_click(field.center(), Modifiers::none());
    cx.simulate_keystrokes("home");
    let clear = cx.debug_bounds("obs-pick-0").unwrap();
    cx.simulate_click(clear.center(), Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.obs.filters[3].is_none()));
    let agent = cx.debug_bounds("obs-filter-0").unwrap();
    cx.simulate_click(agent.center(), Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.dropdown.is_some()));
    cx.simulate_click(agent.center(), Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.dropdown.is_none()));
    cx.simulate_click(agent.center(), Modifiers::none());
    let header = cx.debug_bounds("tool-header").unwrap();
    cx.simulate_click(header.center(), Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.dropdown.is_none()));
    cx.simulate_click(agent.center(), Modifiers::none());
    cx.simulate_event(ScrollWheelEvent {
        position: agent.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.dropdown.is_none()));
    assert!(cx.debug_bounds("observatory-usage").unwrap().top() < chart.top());
}

#[gpui::test]
fn dashboard_shortcuts_preserve_drill_down_until_the_user_steps_back(cx: &mut TestAppContext) {
    let (view, cx, _recv) = fixture(cx);
    act(&view, cx, Act::Dashboard);
    cx.simulate_keystrokes("3 c");
    view.read_with(cx, |w, _| {
        assert_eq!(w.obs.period, Period::Yesterday);
        assert_eq!(w.obs.metric, Metric::Cost);
    });
    let day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    act(&view, cx, Act::Obs(Action::Day(day)));
    let filter = cx.debug_bounds("obs-filter-2").unwrap();
    cx.simulate_click(filter.center(), gpui::Modifiers::none());
    assert!(cx.debug_bounds("dropdown-panel").is_some());
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |w, _| {
        assert_eq!(w.obs.day, Some(day));
        assert!(w.dropdown.is_none());
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |w, _| {
        assert!(w.obs.visible && w.obs.day.is_none());
    });
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |w, _| w.obs.visible));
}

#[test]
fn filters_and_intervals_are_per_run() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let a = Bucket {
        day: day.to_string(),
        run: 1,
        input: 8,
        read: 2,
        agent: "codex".into(),
        exit: Some(0),
        start: 1,
        stop: 10,
        response: Some(300),
        ..Default::default()
    };
    let b = Bucket {
        model: "other".into(),
        ..a.clone()
    };
    let c = Bucket {
        run: 2,
        agent: "pi".into(),
        exit: Some(1),
        start: 2,
        ..a.clone()
    };
    let data = [a, b, c];
    let mut state = State::default();
    let report = Report::new(&data, &state, day);
    assert_eq!(report.period.kpis(), ["300 ms", "50.0%", "2"]);
    assert_eq!(report.period.hit(), "20.0%");
    assert_eq!(report.period.tokens(), 30);
    state.filters[0] = Some("codex".into());
    assert_eq!(Report::new(&data, &state, day).period.tokens(), 20);
    state.period = Period::Yesterday;
    assert_eq!(Report::new(&data, &state, day).period.tokens(), 0);
}

#[test]
fn calendar_periods_and_annual_ticket_use_inclusive_days() {
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let buckets = [365, 364, 29, 6, 1, 0].map(|days| Bucket {
        day: (today - TimeDelta::days(days)).to_string(),
        run: days + 1,
        agent: "codex".into(),
        input: 4,
        ..Default::default()
    });
    for (period, ago, sessions) in [
        (Period::Overview, 365, 6),
        (Period::Today, 0, 1),
        (Period::Yesterday, 1, 1),
        (Period::Week, 6, 3),
        (Period::Month, 29, 4),
        (Period::Year, 364, 5),
    ] {
        let state = State {
            period,
            ..Default::default()
        };
        let report = Report::new(&buckets, &state, today);
        assert_eq!(report.start, today - TimeDelta::days(ago));
        assert_eq!(report.period.sessions(), sessions);
        assert_eq!(report.year.sessions(), 5);
        assert_eq!(report.active_days, 5);
        assert_eq!(report.year.tokens(), 20);
    }
}

#[test]
fn launch_seeds_affect_coverage_but_never_duplicate_model_rows() {
    let day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let launch = Bucket {
        day: day.to_string(),
        run: 1,
        agent: "codex".into(),
        ..Default::default()
    };
    let state = State {
        day: Some(day),
        ..Default::default()
    };
    let empty = Report::new(std::slice::from_ref(&launch), &state, day);
    assert_eq!(empty.period.coverage_mark(), Some("/"));
    assert!(empty.models.is_empty());

    let data = [
        Bucket {
            run: 2,
            ..launch.clone()
        },
        Bucket {
            input: 50,
            cost: Some(0.25),
            model: "alpha".into(),
            ..launch.clone()
        },
        Bucket {
            output: 10,
            model: "alpha".into(),
            ..launch.clone()
        },
        launch,
    ];
    let report = Report::new(&data, &state, day);
    assert_eq!(report.period.coverage_mark(), Some("·"));
    assert_eq!(report.models.len(), 1);
    assert_eq!(report.models["alpha"].sessions(), 1);
    assert_eq!(report.peak(day, day, Metric::Sessions), 2.);
    assert_eq!(report.peak(day, day, Metric::Tokens), 60.);
    assert_eq!(report.peak(day, day, Metric::Cost), 0.25);
    assert_eq!(report.period.cost(), "$0.25*");
}

#[gpui::test]
fn telemetry_reserves_numbers_and_scales_cards_without_overlap(cx: &mut TestAppContext) {
    use crate::{ledger::Limits, session::Quota};
    use gpui::{px, size};

    let (view, cx, _rx) = fixture(cx);
    let today = chrono::Local::now().date_naive();
    act(&view, cx, Act::Dashboard);
    view.update(cx, |w, cx| {
        w.limits = vec![Limits {
            agent: "codex".into(),
            five: Some(Quota {
                used_pct: 99.9,
                resets_at: 0,
            }),
            week: Some(Quota {
                used_pct: 45.1,
                resets_at: 0,
            }),
            ..Default::default()
        }];
        w.replace_buckets(vec![
            Bucket {
                run: 42,
                day: today.to_string(),
                agent: "codex".into(),
                input: 1_234_567_890,
                read: 98_765_432,
                cost: Some(12_345.67),
                model: "large-model".into(),
                ..Default::default()
            },
            Bucket {
                day: today.to_string(),
                run: 43,
                agent: "kimi".into(),
                ..Default::default()
            },
        ]);
        w.obs.day = Some(today);
        cx.notify();
    });
    for (width, font) in [
        (720., 19),
        (960., 13),
        (1260., 13),
        (1400., 19),
        (1500., 11),
    ] {
        cx.simulate_resize(size(px(width), px(1300.)));
        view.update(cx, |w, cx| {
            w.library.items[0].metrics = Default::default();
            w.health = Default::default();
            w.change_prefs(cx, |p| p.ui_size = font);
        });
        cx.run_until_parked();
        let calendar = cx.debug_bounds("observatory-calendar").unwrap();
        assert!(calendar.size.width >= px(570.), "{calendar:?}");
        let chart = cx.debug_bounds("observatory-usage").unwrap();
        let quota = cx.debug_bounds("observatory-quotas").unwrap();
        assert!(
            chart.size.height >= px(240.) && quota.size.height >= px(240.),
            "{chart:?}, {quota:?}"
        );
        assert!(chart.bottom() <= quota.top() || chart.right() <= quota.left());
        assert!(quota.right() <= px(width));
        if width == 720. {
            let columns = cx.debug_bounds("obs-model-columns").unwrap();
            let viewport = cx.debug_bounds("obs-model-viewport").unwrap();
            assert!(columns.size.width > viewport.size.width && viewport.right() <= px(width));
        }
        let pill = cx.debug_bounds("telemetry-pill").unwrap();
        let tools = cx.debug_bounds("telemetry-tools").unwrap();
        assert!(
            pill.right() <= tools.left() && tools.right() <= px(width),
            "{pill:?}, {tools:?}"
        );
        view.update(cx, |w, cx| {
            let metrics = &mut w.library.items[0].metrics;
            metrics.tps = Some(1024.8);
            metrics.cost_usd = Some(12345.67);
            metrics.tokens = 998_750_000;
            w.health = std::rc::Rc::new(
                [crate::engine::HealthSample {
                    cpu: 99.,
                    memory_gb: 255.5,
                    total_memory_gb: 256.,
                    at: Some(std::time::Instant::now()),
                    ..Default::default()
                }]
                .into(),
            );
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("telemetry-pill"), Some(pill));
    }
}
