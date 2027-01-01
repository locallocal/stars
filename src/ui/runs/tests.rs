use super::{Action, Control, Decision, Dispatch, Event, Request, Review, Run, Stage, State};
use crate::ui::{
    Act, Cmd, Deck, Update,
    tests::{act, fixture},
};
use gpui::{TestAppContext, px, size};
use std::path::Path;

#[gpui::test]
fn editor_submits_only_to_scheduler_and_uses_selected_project(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    act(&view, cx, Act::Deck(Some(Deck::Runs)));
    act(&view, cx, Act::Runs(Action::EditGoal));
    cx.simulate_input("对照接口和测试");
    cx.simulate_keystrokes("enter");
    act(&view, cx, Act::Runs(Action::Agent(1)));
    act(&view, cx, Act::Runs(Action::Slots(2)));
    act(&view, cx, Act::Runs(Action::Template));
    act(&view, cx, Act::Runs(Action::Start));
    let commands = recv.try_iter().collect::<Vec<_>>();
    assert!(
        commands
            .iter()
            .any(|c| matches!(c,Cmd::Runs(Request::Dispatch(d))
        if d.goal=="对照接口和测试" && d.parallel==2 && d.root==Path::new("/test")
        && d.agent=="codex" && d.plan.as_ref().is_some_and(|p|p.contains("after"))))
    );
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

fn checkout_run(id: i64) -> Run {
    let dispatch = Dispatch {
        root: "/test".into(),
        goal: "Checkout · 税费检查".into(),
        profile: 0,
        agent: "codex".into(),
        parallel: 2,
        plan: Some(
            r#"[
            {"id":"api","prompt":"接口"},
            {"id":"ui","agent":"claude","prompt":"界面"},
            {"id":"qa","after":["api","ui"],"prompt":"回归"}
        ]"#
            .into(),
        ),
    };
    let mut run = Run::new(id, dispatch, "head".into()).unwrap();
    for (i, t) in run.tasks[..2].iter_mut().enumerate() {
        t.session = Some(7 + i as i64);
        t.stage = Stage::Running;
        t.branch = format!("wt/{}", t.spec.id);
        t.tree = Some("/test".into());
        t.percent = 45;
    }
    run.tasks[0].stage = Stage::Question;
    run.tasks[0].note = "是否保留旧接口？".into();
    run
}

#[test]
fn changing_runs_clears_the_previous_workers_selection_and_review() {
    let mut state = State::default();
    state.replace_runs(vec![checkout_run(14)]);
    state.select(14);
    state.focus_task("api".into());
    state.target = Some(7);
    state.full = Some(7);
    state.cancel = true;
    state.review = Some(Review {
        run: 14,
        task: "api".into(),
        summary: "接口".into(),
        lines: vec![],
        marks: vec![],
    });
    state.replace_runs(vec![checkout_run(15), checkout_run(14)]);
    assert_eq!(state.current().unwrap().id, 14);
    assert_eq!(state.visible(), vec![7]);
    assert!(state.review.is_some());

    state.replace_runs(vec![checkout_run(15)]);
    assert_eq!(state.current().unwrap().id, 15);
    assert_eq!(state.visible(), vec![7, 8]);
    assert!(state.focus.is_none() && state.target.is_none());
    assert!(state.review.is_none() && !state.cancel);
}

#[gpui::test]
fn history_floats_above_the_run_and_escape_only_closes_the_list(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1250.), px(780.)));
    view.update(cx, |w, _| {
        w.runs.replace_runs(vec![checkout_run(8), checkout_run(7)])
    });
    act(&view, cx, Act::Deck(Some(Deck::Runs)));
    let summary = cx.debug_bounds("run-summary").unwrap();
    let trigger = cx.debug_bounds("run-list").unwrap();
    view.update(cx, |w, _| w.runs.cancel = true);
    cx.simulate_click(trigger.center(), gpui::Modifiers::none());
    assert_eq!(summary, cx.debug_bounds("run-summary").unwrap());
    assert!(cx.debug_bounds("dropdown-panel").unwrap().top() >= trigger.bottom());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.dropdown.is_none()
        && !w.runs.cancel
        && w.deck == Some(Deck::Runs)));
    cx.simulate_click(trigger.center(), gpui::Modifiers::none());
    cx.simulate_keystrokes("down enter");
    assert!(view.read_with(cx, |w, _| w.runs.current().unwrap().id == 7));
}

#[gpui::test]
fn two_monitors_pending_gate_and_human_takeover(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    let run = checkout_run(14);
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            let mut second = w.library.items[0].clone();
            second.id = 8;
            second.agent = "claude".into();
            w.update(Update::Started(second), win, cx);
            w.update(Update::Runs(Event::Snapshot(vec![run])), win, cx);
        })
    });
    act(&view, cx, Act::Deck(Some(Deck::Runs)));
    for (width, height) in [(1440., 900.), (1060., 720.), (800., 620.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        view.read_with(cx, |w, _| {
            assert_eq!(w.runs.visible(), vec![7, 8]);
            assert_eq!(w.runs.needs(), 1);
        });
    }
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    act(&view, cx, Act::Runs(Action::SurfaceTarget(8)));
    act(&view, cx, Act::Runs(Action::SurfaceAddress(8)));
    cx.simulate_input("localhost:5173/checkout");
    cx.simulate_keystrokes("enter");
    let commands = recv.try_iter().collect::<Vec<_>>();
    assert!(
        commands.iter().any(
            |c| matches!(c,Cmd::RunPreview(Some((8,path))) if path=="localhost:5173/checkout")
        )
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c,Cmd::RunBounds([_,_,w,h]) if *w>=300. && *h>=115.))
    );
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Cmd::Browser(..) | Cmd::Input(..) | Cmd::Deliver(..)))
    );
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(Update::Seed(8, "#submit · color: blue".into()), win, cx)
        })
    });
    view.read_with(cx, |w, _| {
        assert!(w.library.feeds[&8].editor.text.contains("#submit"));
        assert!(!w.library.feeds[&7].editor.text.contains("#submit"));
        assert_eq!(w.deck, Some(Deck::Runs));
    });
    act(&view, cx, Act::Runs(Action::SurfaceTarget(7)));
    assert!(recv.try_iter().any(|c| matches!(c, Cmd::RunPreview(None))));
    act(&view, cx, Act::Runs(Action::SurfaceAddress(7)));
    cx.simulate_input("index.html");
    cx.simulate_keystrokes("enter");
    assert!(
        recv.try_iter()
            .any(|c| matches!(c,Cmd::RunPreview(Some((7,path))) if path=="index.html"))
    );
    act(&view, cx, Act::Runs(Action::Enlarge(8)));
    assert!(recv.try_iter().any(|c| matches!(c, Cmd::RunPreview(None))));
    assert!(!view.read_with(cx, |w, _| w.runs.show_surface()));
    assert_eq!(view.read_with(cx, |w, _| w.runs.visible()), vec![8]);
    act(&view, cx, Act::Runs(Action::Inspect(14, "api".into())));
    assert!(
        recv.try_iter()
            .any(|c| matches!(c,Cmd::Runs(Request::Review(14,k)) if k=="api"))
    );
    act(
        &view,
        cx,
        Act::Runs(Action::Field(
            14,
            Control::Decision("api".into(), Decision::Revise, String::new()),
        )),
    );
    cx.simulate_input("保留兼容入口");
    cx.simulate_keystrokes("enter");
    let commands = recv.try_iter().collect::<Vec<_>>();
    assert!(commands.iter().any(|c|matches!(c,Cmd::Runs(Request::Control(14,Control::Decision(k,Decision::Revise,v))) if k=="api"&&v=="保留兼容入口")));
    assert!(!commands.iter().any(|c| matches!(
        c,
        Cmd::Input(..)
            | Cmd::Deliver(..)
            | Cmd::Runs(Request::Control(
                _,
                Control::Decision(_, Decision::Approve, _)
            ))
    )));
    act(&view, cx, Act::Runs(Action::SurfaceAddress(8)));
    cx.simulate_input("test.html");
    cx.simulate_keystrokes("enter");
    cx.simulate_resize(size(px(990.), px(700.)));
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.run_preview.is_none()));
    assert!(recv.try_iter().any(|c| matches!(c, Cmd::RunPreview(None))));
    act(&view, cx, Act::Runs(Action::Open(8, "browser")));
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(8));
        assert_eq!(w.inspector.tab, crate::ui::InspectorTab::Browser);
        assert_eq!(w.deck, None);
    });
    act(&view, cx, Act::Deck(Some(Deck::Runs)));
    act(&view, cx, Act::Runs(Action::Open(7, "terminal")));
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(7));
        assert_eq!(w.deck, None);
        assert!(!w.is_chat());
    });
}
