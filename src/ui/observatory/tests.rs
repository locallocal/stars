use super::{Action, Bucket, Metric, NaiveDate, Period, Report, State, TimeDelta};
use crate::ui::{
    Act,
    tests::{act, fixture},
};
use gpui::TestAppContext;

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
    act(&view, cx, Act::Obs(Action::Menu(2)));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |w, _| {
        assert_eq!(w.obs.day, Some(day));
        assert!(w.obs.menu.is_none());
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
