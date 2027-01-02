use super::{Act, Action, Change, Cmd, Deck, Event, Request};
use crate::ui::{
    bots::tests::{click, project_data},
    tests::{act, fixture},
};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

fn sample() -> Event {
    let Event::Snapshot(mut data) = project_data() else {
        unreachable!()
    };
    let source = data.jobs.iter().find(|j| j.id == 12).unwrap().clone();
    for (id, bot, state) in [
        (14, 1, "queued"),
        (15, 2, "queued"),
        (16, 2, "done"),
        (17, 2, "failed"),
        (18, 2, "cancelled"),
    ] {
        let mut next = source.clone();
        next.id = id;
        next.bot = bot;
        next.state = state.to_string();
        next.position = if id == 14 { 3 } else { 1 };
        data.jobs.push(next);
    }
    Event::Snapshot(data)
}

fn drag(cx: &mut VisualTestContext, src: &'static str, dst: &'static str, after: bool) {
    let start = cx.debug_bounds(src).unwrap().center();
    let target = cx.debug_bounds(dst).unwrap().center();
    let end = point(target.x, target.y + px(if after { 16. } else { -16. }));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(start.x + px(12.), start.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn changes(recv: &std::sync::mpsc::Receiver<Cmd>) -> Vec<Change> {
    recv.try_iter()
        .filter_map(|c| match c {
            Cmd::Bots(Request::Change(c)) => Some(c),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn drag_reorders_only_ready_tickets_and_confirms_reassignments(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(1000.)));
    view.update(cx, |w, cx| w.bots_event(sample(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    for (lane, id) in [
        ("task-column-0", "task-job-11"),
        ("task-column-1", "task-job-12"),
        ("task-column-2", "task-job-8"),
        ("task-column-3", "task-job-16"),
    ] {
        let job = cx.debug_bounds(id).unwrap();
        let col = cx.debug_bounds(lane).unwrap();
        assert!(job.is_contained_within(&col), "{job:?} {col:?}");
    }
    drag(cx, "task-job-11", "task-job-16", false);
    assert!(changes(&commands).is_empty());
    assert!(view.read_with(cx, |w, _| w.bots.pending.is_none()));
    drag(cx, "task-job-14", "task-job-12", false);
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Reorder {
            job: 14,
            anchor: 12,
            after: false
        }]
    ));
    drag(cx, "task-job-12", "task-job-14", true);
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Reorder {
            job: 12,
            anchor: 14,
            after: true
        }]
    ));
    drag(cx, "task-job-12", "task-job-15", false);
    assert!(changes(&commands).is_empty());
    assert!(view.read_with(cx, |w, _| matches!(
        w.bots.pending,
        Some(Change::Assign(12, 2))
    )));
    click(cx, "bot-confirm");
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Assign(12, 2)]
    ));
    drag(cx, "task-job-11", "task-job-12", true);
    assert!(changes(&commands).is_empty());
    click(cx, "bot-confirm");
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Assign(11, 1)]
    ));
}

#[gpui::test]
fn drop_into_empty_queue_asks_for_an_assistant_and_keeps_drafts(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(850.)));
    let Event::Snapshot(mut data) = sample() else {
        unreachable!()
    };
    data.jobs.retain(|j| j.state != "queued");
    view.update(cx, |w, cx| w.bots_event(Event::Snapshot(data), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "project-input");
    cx.simulate_input("draft");
    drag(cx, "task-job-11", "task-drop-assign", false);
    click(cx, "bot-option-1");
    assert!(changes(&commands).is_empty());
    click(cx, "bot-confirm");
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Assign(11, 2)]
    ));
    click(cx, "project-input");
    assert!(view.read_with(cx, |w, _| w.dialog.form.text == "draft"));
}

#[gpui::test]
fn attention_view_and_task_menu_open_scoped_details(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| w.bots_event(sample(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    assert!(cx.debug_bounds("task-job-17").is_none());
    click(cx, "task-filter-3");
    click(cx, "task-options-17");
    click(cx, "bot-option-0");
    assert!(cx.debug_bounds("job-detail-17").is_some());
    click(cx, "task-detail-back");
    click(cx, "task-filters");
    click(cx, "task-filter-6");
    click(cx, "task-job-18");
    assert!(cx.debug_bounds("job-detail-18").is_some());
    act(&view, cx, Act::Bots(Action::SelectTask(12)));
    assert!(view.read_with(cx, |w, _| w.bots.board.tab == super::View::Board));
    assert!(cx.debug_bounds("job-detail-12").is_some());
}

#[gpui::test]
fn a_narrow_board_scrolls_to_the_last_column_without_moving_the_composer(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(740.), px(1000.)));
    view.update(cx, |w, cx| w.bots_event(sample(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    let input = cx.debug_bounds("project-input").unwrap();
    let scroll = view.read_with(cx, |w, _| w.bots.board.scroll.clone());
    assert!(scroll.max_offset().width > px(0.));
    let position = cx.debug_bounds("task-job-12").unwrap().center();
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(-scroll.max_offset().width, px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("task-job-16").unwrap();
    assert!(
        last.right() <= scroll.bounds().right() + px(1.),
        "{last:?} {:?}",
        scroll.bounds()
    );
    assert_eq!(input, cx.debug_bounds("project-input").unwrap());
}
