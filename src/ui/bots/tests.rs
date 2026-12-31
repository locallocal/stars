use super::{Act, Action, Bot, Change, Cmd, Data, Document, Event, Page, Plan, Record, Request};
use crate::{
    bots::{Batch, Crew},
    ui::tests::{act, fixture},
};
use gpui::{TestAppContext, px, size};

fn demo() -> Event {
    let bots = ["Scout", "Atlas"]
        .iter()
        .enumerate()
        .map(|(i, &name)| Bot {
            id: i as i64 + 1,
            name: name.into(),
            root: "/test".into(),
            agent: if i == 0 { "codex" } else { "claude" }.into(),
            profile: 0,
            enabled: true,
            home: format!("/test/bot-{i}").into(),
        })
        .collect();
    Event::Snapshot(Box::new(Data {
        bots,
        jobs: vec![Record {
            id: 8,
            bot: 1,
            name: "Scout".into(),
            session: Some(7),
            state: "waiting".into(),
            source: "手动".into(),
            goal: "验证版本".into(),
            detail: "需要哪个版本？".into(),
            started: 100,
            batch: None,
        }],
        crews: vec![Crew {
            id: 2,
            name: "Ship".into(),
            members: vec![1, 2],
        }],
        plans: vec![Plan {
            id: 3,
            bot: 2,
            rule: "event:github.ci".into(),
            goal: "分析异常".into(),
            enabled: true,
            next: None,
            last: Some(99),
            note: "已派发".into(),
            filter: "stars".into(),
            anchor: 0,
        }],
        batches: vec![Batch {
            id: 4,
            crew: 2,
            goal: "准备发布".into(),
            started: 100,
            summary: "已完成".into(),
            pending: false,
        }],
    }))
}

#[gpui::test]
fn cards_and_replies_stay_bound_to_the_job(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
    assert_eq!(
        view.read_with(cx, |w, _| (w.bots.needs(), w.bots.count())),
        (1, 2)
    );
    for (width, height) in [(1440., 900.), (800., 600.)] {
        cx.simulate_resize(size(px(width), px(height)));
        for tab in [
            Action::Home,
            Action::Schedule,
            Action::Crew,
            Action::History,
            Action::Inbox,
        ] {
            act(&view, cx, Act::Bots(tab));
        }
    }
    assert_eq!(view.read_with(cx, |w, _| w.bots.page), Page::Inbox);
    act(&view, cx, Act::Bots(Action::Reply(8)));
    cx.simulate_input("v0.6");
    cx.simulate_keystrokes("enter");
    assert!(
        !recv
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Bots(Request::Change(_))))
    );
    act(&view, cx, Act::Bots(Action::Confirm));
    assert!(
        recv.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Bots(Request::Change(Change::Reply(8,v))) if v=="v0.6"))
    );
}

#[gpui::test]
fn cancellation_and_invalid_mentions_never_dispatch(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
    act(&view, cx, Act::Bots(Action::Schedule));
    act(&view, cx, Act::Bots(Action::Ask(Change::Fire(3))));
    act(&view, cx, Act::Bots(Action::Cancel));
    act(&view, cx, Act::Bots(Action::Crew));
    act(&view, cx, Act::Bots(Action::SendGroup(2, "Ghost".into())));
    cx.simulate_input("验证版本");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_some()
        && w.dialog.form.text == "@Ghost 验证版本"
        && w.bots.pending.is_none()));
    cx.simulate_keystrokes("escape");
    assert!(
        !recv
            .try_iter()
            .any(|c| matches!(c, Cmd::Bots(Request::Change(_))))
    );
}

#[gpui::test]
fn edit_original_schedule_and_crew_selection_use_real_fields(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
    act(&view, cx, Act::Bots(Action::Home));
    cx.update(|_, app| {
        view.update(app, |w, cx| {
            w.bots_event(Event::Document(2, Document::Memory, "初稿".into()), cx)
        })
    });
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("补充测试");
    cx.simulate_keystrokes("enter");
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Save{bot:2,original,text,..})) if original=="初稿" && text=="初稿\n补充测试")));
    act(&view, cx, Act::Bots(Action::Target(2)));
    act(
        &view,
        cx,
        Act::Bots(Action::Goal(2, "event:github.ci".into(), "stars".into())),
    );
    cx.simulate_input("检查失败项");
    cx.simulate_keystrokes("enter");
    act(&view, cx, Act::Bots(Action::Confirm));
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Schedule{bot:2,filter,goal,..})) if filter=="stars" && goal=="检查失败项")));
    act(&view, cx, Act::Bots(Action::Crew));
    act(
        &view,
        cx,
        Act::Bots(Action::SendGroup(2, "everyone".into())),
    );
    cx.simulate_input("准备发布");
    cx.simulate_keystrokes("enter");
    act(&view, cx, Act::Bots(Action::Confirm));
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Group(2,goal))) if goal=="@everyone 准备发布")));
}
