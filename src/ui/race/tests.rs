use super::{Action, Board, Card, Event, Method, Request, Summary};
use crate::{
    race::{Entry, Review, Score},
    ui::{
        Act, Cmd, Deck, Update,
        tests::{act, fixture},
    },
};
use gpui::{ScrollDelta, ScrollWheelEvent, TestAppContext, point, px, size};

fn comparison(revision: &str, checking: bool) -> Event {
    let summary = Summary {
        id: 12,
        base: "a".repeat(40),
        branch: "main".into(),
        root: "/test".into(),
        winner: None,
        outcome: String::new(),
    };
    let cards = ["codex", "claude", "opencode"]
        .iter()
        .enumerate()
        .map(|(i, &agent)| Card {
            entry: Entry {
                id: i as i64 + 1,
                agent: agent.into(),
                path: format!("/test-wt-race-12-{agent}").into(),
                branch: format!("wt/race-12-{agent}"),
                session: Some(i as i64 + 7),
                state: "已完成".into(),
                active: i == 0,
                removed: false,
            },
            review: Review {
                revision: revision.into(),
                files: 1,
                added: 1,
                deleted: 1,
                widest: Some(2),
                lines: vec![
                    "diff --git a/test b/test".into(),
                    "@@ -1 +1 @@".into(),
                    format!("+{agent} {}", "字段".repeat(120)),
                    "-base".into(),
                ],
                problem: if i == 2 {
                    "不能显示敏感文件".into()
                } else {
                    String::new()
                },
            },
            score: (i < 2).then(|| Score {
                passed: 12 - i,
                total: 12,
                ok: i == 0,
                detail: if i == 0 {
                    "命令成功".into()
                } else {
                    "命令失败".into()
                },
            }),
        })
        .collect();
    Event::Board(
        vec![summary.clone()],
        Some(Box::new(Board {
            summary,
            cards,
            checking,
            repo: Some("demo/stars".into()),
        })),
    )
}

#[gpui::test]
fn launch_requires_confirmation_and_keeps_prompt(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, Act::Deck(Some(Deck::Race)));
    for agent in ["codex", "claude"] {
        act(&view, cx, Act::Race(Action::Toggle(agent.into())));
    }
    act(&view, cx, Act::Race(Action::Prompt));
    cx.simulate_input("修复边界情况");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("补充测试");
    cx.simulate_keystrokes("enter");
    act(&view, cx, Act::Race(Action::Create));
    act(&view, cx, Act::Race(Action::Cancel));
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
    act(&view, cx, Act::Race(Action::Create));
    act(&view, cx, Act::Race(Action::Confirm));
    act(&view, cx, Act::Race(Action::Confirm));
    let mut sent = rx.try_iter().filter_map(|cmd| match cmd {
        Cmd::Race(req) => Some(req),
        _ => None,
    });
    assert!(matches!(sent.next(), Some(Request::New {
        agents, prompt, parent: Some(7), root, ..
    }) if agents == ["codex","claude"] && prompt == "修复边界情况\n补充测试" && root.to_str() == Some("/test")));
    assert!(sent.next().is_none());
}

#[gpui::test]
fn review_localizes_warning_without_rewriting_test_command(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let command = r#"["test", "启动中", "{0}", "{1}"]"#;
    act(&view, cx, Act::Deck(Some(Deck::Race)));
    view.update(cx, |w, cx| {
        w.race_event(comparison("original", false), cx);
        w.race.check = command.into();
    });
    for language in 0..crate::extensions::locale::LANGUAGES.len() {
        crate::extensions::locale::activate(language, Default::default());
        act(&view, cx, Act::Race(Action::Check));
        view.read_with(cx, |w, _| {
            let pending = w.race.pending.as_ref().unwrap();
            if language == 2 {
                assert!(pending.description.contains("Only run commands you trust."));
            }
            assert_eq!(pending.description.matches(command).count(), 1);
            assert!(matches!(&pending.request, Request::Check(12, text) if text == command));
        });
        act(&view, cx, Act::Race(Action::Cancel));
    }
    crate::extensions::locale::activate(0, Default::default());
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
}

#[gpui::test]
fn wide_and_tall_patches_scroll_independently_in_each_lane(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1380.), px(850.)));
    act(&view, cx, Act::Deck(Some(Deck::Race)));
    let mut event = comparison("wide", false);
    if let Event::Board(_, Some(board)) = &mut event {
        let review = &mut board.cards[0].review;
        review.lines.resize(50_000, " context".into());
        review.widest = Some(review.lines.len());
        review.lines.push(format!("+{}tail", "x".repeat(40_000)));
    }
    view.update(cx, |w, cx| w.race_event(event, cx));
    cx.run_until_parked();
    let [first, second] = view.read_with(cx, |w, _| {
        [1, 2].map(|id| w.race.diff_scrolls[&id].0.borrow().base_handle.clone())
    });
    let max = first.max_offset();
    assert!(max.width > px(40_000.) && max.height > px(100_000.));
    for delta in [point(-max.width, px(0.)), point(px(0.), -max.height)] {
        cx.simulate_event(ScrollWheelEvent {
            position: first.bounds().center(),
            delta: ScrollDelta::Pixels(delta),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    // GPUI rounds the scroll limits and the row positions separately.
    assert!((first.offset().x + max.width).abs() < px(1.));
    assert!((first.offset().y + max.height).abs() < px(1.));
    assert_eq!(second.offset(), point(px(0.), px(0.)));
}

#[gpui::test]
fn compare_and_approve_only_reviewed_revision(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, Act::Deck(Some(Deck::Race)));
    for (width, height) in [(1380., 850.), (760., 490.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Race(comparison("original", false)), window, cx);
            })
        });
        cx.run_until_parked();
    }
    act(&view, cx, Act::Race(Action::Command));
    cx.simulate_input("cargo test");
    cx.simulate_keystrokes("enter");
    act(&view, cx, Act::Race(Action::Check));
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
    act(&view, cx, Act::Race(Action::Confirm));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Race(Request::Check(12, s)) if s == "cargo test"))
    );
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Race(comparison("original", true)), window, cx);
        })
    });
    act(&view, cx, Act::Race(Action::Choose(1, Method::Merge)));
    assert!(!view.read_with(cx, |w, _| w.race.pending.is_some()));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Race(comparison("original", false)), window, cx);
        })
    });
    act(&view, cx, Act::Race(Action::Choose(3, Method::Merge)));
    assert!(!view.read_with(cx, |w, _| w.race.pending.is_some()));
    act(&view, cx, Act::Race(Action::Cleanup));
    act(&view, cx, Act::Race(Action::Cancel));
    act(&view, cx, Act::Race(Action::Choose(2, Method::Squash)));
    act(&view, cx, Act::Race(Action::Cancel));
    act(&view, cx, Act::Race(Action::Choose(1, Method::Pr)));
    assert!(view.read_with(cx, |w, _| {
        w.race
            .pending
            .as_ref()
            .unwrap()
            .description
            .contains("github.com/demo/stars")
    }));
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Race(comparison("newer", false)), window, cx);
        })
    });
    act(&view, cx, Act::Race(Action::Confirm));
    assert!(rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(Request::Adopt(a))
        if a.race == 12 && a.entry == 1 && a.method == Method::Pr && a.revision == "original" && a.repo.as_deref() == Some("demo/stars"))));
}
