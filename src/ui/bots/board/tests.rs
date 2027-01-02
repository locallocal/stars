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
    let delta = px(if after { 16. } else { -16. });
    let end = if start.x == target.x {
        point(target.x, target.y + delta)
    } else {
        point(target.x + delta, target.y)
    };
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
    cx.simulate_resize(size(px(1440.), px(1300.)));
    view.update(cx, |w, cx| w.bots_event(sample(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    for (lane, id) in [
        ("task-row-0", "task-job-11"),
        ("task-row-1", "task-job-12"),
        ("task-row-2", "task-job-8"),
        ("task-row-3", "task-job-16"),
    ] {
        let job = cx.debug_bounds(id).unwrap();
        let row = cx.debug_bounds(lane).unwrap();
        assert!(job.is_contained_within(&row), "{job:?} {row:?}");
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
fn a_single_card_per_line_uses_vertical_drop_edges(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1340.), px(1380.)));
    view.update(cx, |w, cx| {
        w.layout.drawer = Some(true);
        w.layout.drawer_width = 400.;
        w.change_prefs(cx, |p| p.ui_size = 19);
        w.bots_event(sample(), cx);
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    let first = cx.debug_bounds("task-job-12").unwrap();
    let second = cx.debug_bounds("task-job-14").unwrap();
    assert_eq!(first.left(), second.left());
    assert!(first.bottom() < second.top());
    drag(cx, "task-job-12", "task-job-14", true);
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Reorder {
            job: 12,
            anchor: 14,
            after: true
        }]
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
fn narrow_board_wraps_cards_in_four_rows_with_the_drawer_open(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1340.), px(820.)));
    view.update(cx, |w, cx| {
        w.layout.drawer = Some(true);
        w.layout.drawer_width = 400.;
        w.bots_event(sample(), cx);
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    let input = cx.debug_bounds("project-input").unwrap();
    let page = cx.debug_bounds("project-home").unwrap();
    let board = cx.debug_bounds("task-board").unwrap();
    let drawer = cx.debug_bounds("resize-drawer").unwrap();
    assert!(board.right() < drawer.left());
    let mut previous = cx.debug_bounds("add-task").unwrap();
    for key in ["task-row-0", "task-row-1", "task-row-2", "task-row-3"] {
        let lane = cx.debug_bounds(key).unwrap();
        assert!(
            lane.top() > previous.bottom(),
            "{key} {lane:?} {previous:?}"
        );
        assert_eq!(lane.left(), board.left());
        assert_eq!(lane.right(), board.right());
        previous = lane;
    }
    let queued = cx.debug_bounds("task-row-1").unwrap();
    for key in ["task-job-12", "task-job-14", "task-job-15"] {
        let tile = cx.debug_bounds(key).unwrap();
        assert!(
            tile.is_contained_within(&queued),
            "{key} {tile:?} {queued:?}"
        );
    }
    assert!(
        cx.debug_bounds("task-job-15").unwrap().top()
            > cx.debug_bounds("task-job-12").unwrap().bottom()
    );
    let position = cx.debug_bounds("task-job-11").unwrap().center();
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(-300.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(queued.left(), cx.debug_bounds("task-row-1").unwrap().left());
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-1200.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("task-job-16").unwrap();
    assert!(last.is_contained_within(&page), "{last:?} {page:?}");
    assert_eq!(input, cx.debug_bounds("project-input").unwrap());
}

#[gpui::test]
fn search_opens_one_focused_field_and_keeps_other_filters_and_the_project_draft(
    cx: &mut TestAppContext,
) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| w.bots_event(sample(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "task-bot");
    click(cx, "bot-option-1");
    click(cx, "project-input");
    cx.simulate_input("待发送");
    let bounds = cx.debug_bounds("task-row-0").unwrap();
    click(cx, "task-search");
    assert!(cx.debug_bounds("dialog-input").is_some());
    assert_eq!(bounds, cx.debug_bounds("task-row-0").unwrap());
    cx.simulate_input(" #12 ");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |w, _| {
        assert!(w.dialog.active.is_none());
        let f = &w.bots.board;
        assert!(!f.extended);
        assert_eq!(f.query, "#12");
        assert_eq!(f.bot, Some(1));
        let ids: Vec<_> = w
            .bots
            .project_tasks(std::path::Path::new("/test"))
            .filter(|j| f.matches(j))
            .map(|j| j.id)
            .collect();
        assert_eq!(ids, vec![12]);
    });
    click(cx, "task-search");
    cx.simulate_input("#14");
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |w, _| w.bots.board.query.clone()), "#12");
    click(cx, "task-search");
    cx.simulate_input("#14");
    click(cx, "submit-task-search");
    assert_eq!(view.read_with(cx, |w, _| w.bots.board.query.clone()), "#14");
    click(cx, "clear-task-search");
    view.read_with(cx, |w, _| {
        assert!(w.bots.board.query.is_empty());
        assert_eq!(w.bots.board.bot, Some(1));
    });
    click(cx, "project-input");
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.form.text.clone()),
        "待发送"
    );
    assert!(changes(&commands).is_empty());
}
