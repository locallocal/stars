use super::{Act, Action, Avatar, Bot, Change, Cmd, Data, Document, Edit, Event, Record, Request};
use crate::{
    bots::{Batch, Crew, Plan},
    ui::tests::{act, fixture},
};
use gpui::{TestAppContext, px, size};

#[test]
fn bot_notices_keep_filenames_and_user_content_separate_from_translated_labels() {
    use super::{bot_notice, document_label};
    use crate::extensions::locale;

    for (index, language) in locale::LANGUAGES.iter().enumerate() {
        locale::activate(index, Default::default());
        for (doc, file) in [(Document::Soul, "SOUL.md"), (Document::Memory, "MEMORY.md")] {
            assert_eq!(doc.name(), file);
            let label = document_label(doc);
            let notice = bot_notice(&format!("已更新 {file}，下次分配任务时生效"));
            assert!(notice.contains(label.as_str()), "{}", language.code);
            if index != 0 {
                assert!(!notice.starts_with("已更新"), "{}", language.code);
            }
        }
        assert!(bot_notice("已创建助手群组 · 执行记录").ends_with(" · 执行记录"));
    }
    locale::activate(0, Default::default());
}

fn demo() -> Event {
    let bots = ["Scout", "Atlas"]
        .iter()
        .enumerate()
        .map(|(i, &name)| Bot {
            id: i as i64 + 1,
            avatar: Avatar::Agent,
            name: name.into(),
            root: Default::default(),
            workspace: 1,
            host: None,
            agent: if i == 0 { "codex" } else { "claude" }.into(),
            profile: 0,
            enabled: true,
            template: String::new(),
            goal: String::new(),
            home: format!("/test/bot-{i}").into(),
        })
        .collect();
    Event::Snapshot(Box::new(Data {
        bots,
        jobs: vec![Record {
            root: "/test".into(),
            position: 0,
            dependencies: Vec::new(),
            parent: None,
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
            root: "/test".into(),
            id: 3,
            bot: 2,
            rule: "event:github.ci".into(),
            goal: "分析异常".into(),
            enabled: true,
            next: None,
            last: Some(99),
            note: "已分配".into(),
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
    for (width, height) in [(1440., 900.), (800., 600.)] {
        cx.simulate_resize(size(px(width), px(height)));
        act(&view, cx, Act::Bots(Action::Home));
        assert!(cx.debug_bounds("bots-add").is_some());
        if width == 1440. {
            for selector in [
                "tool-tabs",
                "bot-tools-1",
                "bot-template-0",
                "job-detail-8",
                "bot-target-project",
            ] {
                assert!(cx.debug_bounds(selector).is_none(), "{selector}");
            }
        }
        click(cx, "bot-card-1");
        assert!(cx.debug_bounds("bot-detail-1").is_some());
        assert!(cx.debug_bounds("job-detail-8").is_some());
        assert_eq!(view.read_with(cx, |w, _| w.bots.detail), Some(1));
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |w, _| w.deck == Some(super::Deck::Bots)
            && w.bots.detail.is_none()));
        click(cx, "bot-card-2");
        assert_eq!(view.read_with(cx, |w, _| w.bots.detail), Some(2));
    }
    act(&view, cx, Act::Bots(Action::Detail(1)));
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
fn sidebar_limits_only_visible_assistants_and_never_launches_on_selection(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(1100.)));
    let Event::Snapshot(mut data) = project_data() else {
        unreachable!()
    };
    data.bots[1].enabled = false;
    for i in 3..=12 {
        let mut bot = data.bots[0].clone();
        bot.id = i;
        bot.name = format!("Helper{i}");
        data.bots.push(bot);
    }
    view.update(cx, |w, cx| w.bots_event(Event::Snapshot(data), cx));
    act(&view, cx, Act::Bots(Action::Home));
    assert!(view.read_with(cx, |w, _| w.bots.count() == 12
        && w.bots.jump_bots().len() == 12));
    assert!(cx.debug_bounds("workspace-bot-10").is_some());
    assert!(cx.debug_bounds("workspace-bot-11").is_none());
    assert!(cx.debug_bounds("workspace-bot-20").is_none());
    assert!(cx.debug_bounds("bot-card-12").is_some());
    assert!(cx.debug_bounds("bot-card-20").is_none());
    click(cx, "workspace-bot-1");
    assert!(cx.debug_bounds("bot-detail-1").is_some());
    click(cx, "workspace-bot-2");
    assert!(cx.debug_bounds("bot-detail-2").is_some());
    assert_eq!(view.read_with(cx, |w, _| w.bots.detail), Some(2));
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    click(cx, "nav-bots");
    assert!(cx.debug_bounds("bots-add").is_some());
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn avatars_are_drafts_until_saved_and_do_not_reconfigure_running_tasks(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1400.), px(960.)));
    view.update(cx, |w, cx| w.bots_event(demo(), cx));
    act(&view, cx, Act::Bots(Action::Detail(1)));
    click(cx, "bot-avatar-edit");
    click(cx, "bot-avatar-3");
    click(cx, "bot-avatar-cancel");
    assert!(changes(&recv).is_empty());
    click(cx, "bot-avatar-edit");
    click(cx, "bot-avatar-7");
    click(cx, "bot-avatar-save");
    assert!(matches!(
        changes(&recv).as_slice(),
        [Change::Avatar(1, Avatar::Builtin(7))]
    ));
    assert!(view.read_with(cx, |w, _| !w.bots.avatars.open()));
    assert!(cx.debug_bounds("job-detail-8").is_some());
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    cx.simulate_input("Aria");
    click(cx, "bot-avatar-0");
    click(cx, "bot-preset-1");
    click(cx, "bot-create-submit");
    assert!(
        matches!(changes(&recv).as_slice(), [Change::Create { avatar: Avatar::Builtin(0), name, template, .. }] if name=="Aria" && template=="Reviewer")
    );
}

#[gpui::test]
fn late_documents_and_archived_assistants_cannot_reopen_detail(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(demo(), cx));
    act(&view, cx, Act::Bots(Action::Detail(2)));
    view.update(cx, |w, cx| {
        w.bots_event(Event::Document(1, Document::Memory, "other".into()), cx)
    });
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    click(cx, "bot-avatar-edit");
    let Event::Snapshot(mut data) = demo() else {
        unreachable!()
    };
    data.bots.pop();
    view.update(cx, |w, cx| w.bots_event(Event::Snapshot(data), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("bots-add").is_some());
    assert!(view.read_with(cx, |w, _| !w.bots.avatars.open()));
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn notifications_distinguish_project_turns_from_assigned_tasks(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    view.update(cx, |w, cx| {
        w.bots_event(project_data(), cx);
        w.open_bot_job(12, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("job-detail-12").is_some());
    view.update(cx, |w, cx| w.open_bot_job(10, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-turn-10").is_some());
    assert!(view.read_with(cx, |w, _| w.bots.selected_task().is_none()));
    view.update(cx, |w, cx| w.open_bot_job(13, cx));
    assert!(
        recv.try_iter()
            .any(|c| matches!(c, Cmd::Inspect(path) if path == std::path::Path::new("/different")))
    );
}

#[gpui::test]
fn edit_original_document_from_detail_uses_real_fields(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
    act(&view, cx, Act::Bots(Action::Detail(2)));
    cx.update(|_, app| {
        view.update(app, |w, cx| {
            w.bots_event(Event::Document(2, Document::Memory, "初稿".into()), cx)
        })
    });
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("补充测试");
    cx.simulate_keystrokes("enter");
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Save{bot:2,original,text,..})) if original=="初稿" && text=="初稿\n补充测试")));
}

pub(super) fn click(cx: &mut gpui::VisualTestContext, name: &'static str) {
    let point = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .center();
    cx.simulate_click(point, gpui::Modifiers::none());
    cx.run_until_parked();
}

fn changes(recv: &std::sync::mpsc::Receiver<Cmd>) -> Vec<Change> {
    recv.try_iter()
        .filter_map(|cmd| match cmd {
            Cmd::Bots(Request::Change(c)) => Some(c),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn environment_popup_stays_inside_a_short_window_and_protects_the_draft(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(800.), px(480.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = 19);
        w.hosts_event(crate::hosts::Event::Snapshot(fleet(50)), cx);
    });
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    cx.simulate_input("Draft");
    let trigger = cx.debug_bounds("bot-host").unwrap();
    let agent = cx.debug_bounds("bot-agent-claude").unwrap();
    click(cx, "bot-host");
    let panel = cx.debug_bounds("dropdown-panel").unwrap();
    assert!(
        panel.top() >= px(9.) && panel.bottom() < trigger.top(),
        "{panel:?} / {trigger:?}"
    );
    assert_eq!(agent, cx.debug_bounds("bot-agent-claude").unwrap());
    cx.simulate_keystrokes("down backspace");
    cx.simulate_input("x");
    assert!(view.read_with(cx, |w, _| w.dropdown.is_some()
        && w.dialog.form.text == "Draft"));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.bot_editor_open() && w.dropdown.is_none()));
    click(cx, "bot-account");
    assert_eq!(agent, cx.debug_bounds("bot-agent-claude").unwrap());
    cx.simulate_keystrokes("escape");
    cx.simulate_input("2");
    assert!(view.read_with(cx, |w, _| w.dialog.form.text == "Draft2"));
}

#[gpui::test]
fn create_from_empty_state_preserves_choices_on_retry_and_never_dispatches(
    cx: &mut TestAppContext,
) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1260.), px(820.)));
    view.update(cx, |w, cx| {
        w.roots.push("/other".into());
        w.profiles.push(crate::ledger::Profile {
            id: 9,
            label: "Work".into(),
            short: 0,
            long: 0,
        });
        cx.notify();
    });
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    assert!(view.read_with(cx, |w, _| w.bot_editor_open()));
    click(cx, "bot-create-submit");
    assert!(cx.debug_bounds("bot-create-error").is_some());
    assert!(changes(&recv).is_empty());

    cx.simulate_input("Alpha");
    for id in [
        "bot-preset-2",
        "bot-agent-claude",
        "bot-host",
        "bot-option-0",
        "bot-account",
        "bot-option-1",
    ] {
        click(cx, id);
    }
    click(cx, "bot-create-submit");
    cx.simulate_keystrokes("enter escape");
    assert!(view.read_with(cx, |w, _| w.bot_editor_locked()
        && w.profile == 0
        && w.root() == Some("/test".into())));
    let requests = changes(&recv);
    let [
        Change::Create {
            name,
            avatar: Avatar::Agent,
            host,
            agent,
            profile,
            template,
            soul: Some(soul),
            goal,
        },
    ] = requests.as_slice()
    else {
        panic!("expected one create, got {requests:?}");
    };
    assert_eq!(name, "Alpha");
    assert_eq!(*host, None);
    assert_eq!(agent, "claude");
    assert_eq!(*profile, 9);
    assert_eq!(template, "Daily");
    assert!(!goal.is_empty() && !soul.is_empty());

    view.update(cx, |w, cx| {
        w.bots_event(
            Event::Created(Err("助手名称重复，已归档的助手仍保留原名称".into())),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("bot-create-error").is_some());
    cx.simulate_input("2");
    cx.simulate_keystrokes("enter");
    assert!(
        matches!(changes(&recv).as_slice(),[Change::Create{name,host:r,agent:a,profile:9,template:t,soul:Some(s),goal:g,..}]
        if name == "Alpha2" && r == host && a == agent && t == template && s == soul && g == goal)
    );
    let bot = Bot {
        id: 42,
        avatar: Avatar::Agent,
        name: "Alpha2".into(),
        agent: agent.clone(),
        home: "/test/bots/bot-42".into(),
        root: Default::default(),
        host: *host,
        workspace: 1,
        profile: 9,
        enabled: true,
        template: template.clone(),
        goal: goal.clone(),
    };
    view.update(cx, |w, cx| w.bots_event(Event::Created(Ok(bot)), cx));
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| !w.bot_editor_open() && w.bots.count() == 1));
    assert!(cx.debug_bounds("bot-card-42").is_some());
    click(cx, "bot-card-42");
    click(cx, "bot-run");
    assert!(view.read_with(cx, |w, _| &w.dialog.form.text == goal));
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.bot_confirming()));
    assert!(cx.debug_bounds("bot-confirm").is_some());
    cx.simulate_keystrokes("escape");
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn development_and_design_templates_send_distinct_roles_without_starting_a_task(
    cx: &mut TestAppContext,
) {
    for (handle, expects_isolation) in [("Developer", true), ("Designer", false)] {
        let (view, cx, recv) = fixture(cx);
        let index = super::TEMPLATES
            .iter()
            .position(|t| t.handle == handle)
            .unwrap();
        act(&view, cx, Act::Bots(Action::Home));
        act(&view, cx, Act::Bots(Action::New));
        act(
            &view,
            cx,
            Act::Bots(Action::Edit(Edit::Template(Some(index)))),
        );
        cx.simulate_keystrokes("enter");
        let requests = changes(&recv);
        let [
            Change::Create {
                name,
                template,
                soul: Some(soul),
                goal,
                ..
            },
        ] = requests.as_slice()
        else {
            panic!("expected only a creation request for {handle}, got {requests:?}");
        };
        assert_eq!(name, handle);
        assert_eq!(template, handle);
        assert!(!goal.is_empty());
        assert!(soul.contains("Git"));
        assert_eq!(soul.contains("worktree"), expects_isolation);
    }
}

#[gpui::test]
fn template_and_cli_configuration_preserve_a_custom_name(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1220.), px(820.)));
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    click(cx, "bot-preset-1");
    assert!(view.read_with(cx, |w, _| w.dialog.form.text == "Reviewer"));
    click(cx, "bot-preset-3");
    assert!(view.read_with(cx, |w, _| w.dialog.form.text == "CIAnalyst"));
    cx.simulate_input("构建检查");
    click(cx, "bot-programs");
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(super::Dialog::Programs)
    )));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.bot_editor_open()
        && w.dialog.form.text == "构建检查"));
    click(cx, "bot-host");
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.bot_editor_open()));
    click(cx, "bot-preset-0");
    click(cx, "bot-account");
    click(cx, "bot-create-submit");
    assert!(
        matches!(changes(&recv).as_slice(), [Change::Create{name,template,soul:None,goal,..}]
        if name == "构建检查" && template.is_empty() && goal.is_empty())
    );
    view.update(cx, |w, cx| {
        w.bots_event(Event::Stopped("助手服务已停止".into()), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("bot-create-error").is_some());
    cx.simulate_keystrokes("enter escape");
    assert!(view.read_with(cx, |w, _| !w.bot_editor_open()));
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn compact_editor_rejects_shell_and_invalid_names(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = 19);
        w.project = None;
        w.roots.clear();
        w.launcher.available = vec!["shell"];
    });
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    cx.simulate_input("测试");
    click(cx, "bot-create-submit");
    assert!(cx.debug_bounds("bot-create-error").is_some());
    view.update(cx, |w, cx| {
        w.launcher.available = vec!["codex"];
        cx.notify();
    });
    cx.simulate_input(&"长".repeat(35));
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("bot-create-error").is_some());
    let panel = cx.debug_bounds("bot-editor").unwrap();
    let submit = cx.debug_bounds("bot-create-submit").unwrap();
    assert!(panel.right() <= px(720.) && panel.bottom() <= px(480.));
    assert!(panel.contains(&submit.center()) && submit.bottom() < panel.bottom());
    cx.simulate_keystrokes("escape");
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn name_uses_the_ime_and_measured_mouse_position(cx: &mut TestAppContext) {
    use gpui::{EntityInputHandler, Modifiers, point};
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(890.), px(600.)));
    act(&view, cx, Act::Bots(Action::Home));
    act(&view, cx, Act::Bots(Action::New));
    act(&view, cx, Act::Bots(Action::Edit(Edit::Template(Some(0)))));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.replace_and_mark_text_in_range(None, "shen", None, win, cx);
            assert_eq!(w.dialog.form.text, "Reviewer");
            w.submit_bot_creation();
        })
    });
    cx.run_until_parked();
    let field = cx.debug_bounds("bot-name").unwrap();
    assert!(field.contains(&view.read_with(cx, |w, _| w.bot_name_caret().center())));
    assert!(changes(&recv).is_empty());
    cx.simulate_input("审查");
    cx.simulate_click(
        point(field.left() + px(1.), field.center().y),
        Modifiers::none(),
    );
    cx.simulate_input("代码");
    assert!(view.read_with(cx, |w, _| w.dialog.form.text == "代码审查"));
    cx.simulate_keystrokes("escape");
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn assistant_details_and_avatar_picker_fit_all_languages(cx: &mut TestAppContext) {
    use crate::extensions::locale;
    let (view, cx, recv) = fixture(cx);
    let Event::Snapshot(mut data) = demo() else {
        unreachable!()
    };
    data.bots[1].name = "助手".repeat(12);
    data.bots[1].avatar = Avatar::Builtin(4);
    view.update(cx, |w, cx| w.bots_event(Event::Snapshot(data), cx));
    cx.simulate_resize(size(px(720.), px(480.)));
    for (i, lang) in locale::LANGUAGES.iter().enumerate() {
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_language(Some(i));
            w.extensions
                .settings
                .choose_theme(if i % 2 == 0 { 0 } else { 8 });
            w.extensions.settings.apply();
            w.change_prefs(cx, |p| p.ui_size = 19);
            cx.notify();
        });
        act(&view, cx, Act::Bots(Action::Home));
        click(cx, "bot-card-2");
        let profile = cx.debug_bounds("bot-detail-2").unwrap();
        let avatar = cx.debug_bounds("bot-avatar-edit").unwrap();
        assert!(avatar.is_contained_within(&profile), "{}", lang.code);
        click(cx, "bot-avatar-edit");
        let panel = cx.debug_bounds("bot-avatar-picker").unwrap();
        for trigger in [
            "bot-avatar-custom",
            "bot-avatar-7",
            "bot-avatar-save",
            "bot-avatar-cancel",
        ] {
            let bounds = cx.debug_bounds(trigger).unwrap();
            assert!(
                bounds.is_contained_within(&panel),
                "{} {trigger} {bounds:?} {panel:?}",
                lang.code
            );
        }
        click(cx, "bot-avatar-0");
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |w, _| !w.bot_confirming()
            && w.bots.detail_id() == Some(2)));
    }
    assert!(changes(&recv).is_empty());
    locale::activate(0, Default::default());
}

#[gpui::test]
fn new_bot_layout_and_readability_across_themes(cx: &mut TestAppContext) {
    use crate::{
        extensions::{locale, themes},
        ui::typography,
    };
    let (view, cx, _recv) = fixture(cx);
    act(&view, cx, Act::Bots(Action::Home));
    act(&view, cx, Act::Bots(Action::New));
    act(&view, cx, Act::Bots(Action::Edit(Edit::Template(Some(4)))));
    for (index, (name, palette)) in themes::THEMES.into_iter().enumerate() {
        let narrow = index % 2 == 1;
        let (width, height) = if narrow { (720., 480.) } else { (1360., 850.) };
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| {
            themes::activate(palette);
            locale::activate(index % locale::LANGUAGES.len(), Default::default());
            typography::activate(if narrow { 19 } else { 13 }, "", &w.settings.fonts);
            w.launcher.available = crate::agents::AGENTS.iter().map(|p| p.id).collect();
            w.hosts_event(crate::hosts::Event::Snapshot(fleet(25)), cx);
            cx.notify();
        });
        cx.run_until_parked();
        let [panel, field, template, project, account, cancel, create] = [
            "bot-editor",
            "bot-name",
            "bot-preset-0",
            "bot-host",
            "bot-account",
            "bot-create-cancel",
            "bot-create-submit",
        ]
        .map(|id| {
            cx.debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"))
        });
        assert!(
            panel.right() <= px(width) && panel.bottom() <= px(height),
            "{name}"
        );
        assert!(
            template.right() < field.left() && field.right() < panel.right(),
            "{name}"
        );
        assert!(
            project.right() < account.left() && account.right() < panel.right(),
            "{name}"
        );
        assert!(
            cancel.right() < create.left()
                && create.right() < panel.right()
                && create.bottom() < panel.bottom(),
            "{name}"
        );
        assert!(
            themes::contrast(
                themes::color(super::NAV_ACCENT),
                themes::color(super::CANVAS)
            ) >= 4.5,
            "{name}"
        );
    }
}

fn tool_fixture() -> (tempfile::TempDir, Event) {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let Event::Snapshot(mut data) = demo() else {
        unreachable!()
    };
    for bot in &mut data.bots {
        bot.home = base.join(format!("bot-{}", bot.id));
        bot.agent = "codex".into();
        bot.goal = "Unrelated template goal".into();
        let skill = bot.home.join("skills").join(&bot.name);
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "Local instructions").unwrap();
    }
    (temp, Event::Snapshot(data))
}

#[gpui::test]
fn bot_tools_refresh_only_the_selected_home_and_use_normal_task_confirmation(
    cx: &mut TestAppContext,
) {
    let (view, cx, recv) = fixture(cx);
    let (_temp, snapshot) = tool_fixture();
    cx.simulate_resize(size(px(1760.), px(960.)));
    view.update(cx, |w, cx| w.bots_event(snapshot, cx));
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bot-card-1");
    click(cx, "bot-tools-1");
    let selected = |w: &super::Workspace| {
        let panel = w.bots.tools.as_ref().unwrap();
        let items = panel.result.as_ref().unwrap().as_ref().unwrap();
        (panel.id, items.skills.clone(), items.skills_dir.clone())
    };
    let (id, skills, dir) = view.read_with(cx, |w, _| selected(w));
    assert_eq!(id, 1);
    assert_eq!(skills, ["Scout"]);
    assert!(cx.debug_bounds("bot-skills").is_some());
    assert!(cx.debug_bounds("bot-mcp").is_some());
    std::fs::create_dir(dir.join("release")).unwrap();
    std::fs::write(dir.join("release/SKILL.md"), "Review").unwrap();
    click(cx, "bot-tools-refresh");
    assert_eq!(
        view.read_with(cx, |w, _| selected(w).1),
        ["Scout", "release"]
    );
    click(cx, "bot-tools-chat");
    assert!(view.read_with(cx, |w, _| w.bots.tools.is_none()
        && w.deck.is_none()
        && w.library.current == Some(7)));
    assert!(changes(&recv).is_empty());

    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bot-card-2");
    click(cx, "bot-tools-2");
    let (id, skills, _) = view.read_with(cx, |w, _| selected(w));
    assert_eq!(id, 2);
    assert_eq!(skills, ["Atlas"]);
    click(cx, "bot-tools-chat");
    assert!(view.read_with(cx, |w, _| w.bots.tools.is_none()
        && w.dialog.form.text.is_empty()));
    cx.simulate_input("请添加发布检查技能");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| matches!(
        w.bots.pending,
        Some(Change::Run(2, _, _))
    )));
    assert!(changes(&recv).is_empty());
    click(cx, "bot-confirm");
    assert!(
        matches!(changes(&recv).as_slice(), [Change::Run(2, text,_)] if text == "请添加发布检查技能")
    );
}

#[gpui::test]
fn bot_tools_list_only_the_selected_bots_mcp_servers(cx: &mut TestAppContext) {
    use std::fs;
    let (view, cx, recv) = fixture(cx);
    for agent in ["codex", "claude"] {
        let (_temp, Event::Snapshot(mut data)) = tool_fixture() else {
            unreachable!()
        };
        let install = |home: &std::path::Path, server: &str| {
            let (file, config) = if agent == "codex" {
                (
                    home.join(".codex/config.toml"),
                    format!("[mcp_servers.{server}]\nurl = 'https://example.invalid/mcp'\n"),
                )
            } else {
                (
                    home.join("mcp/servers.json"),
                    serde_json::json!({"mcpServers": {(server): {"command": "demo"}}}).to_string(),
                )
            };
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, config).unwrap();
        };
        for bot in &mut data.bots {
            bot.agent = agent.into();
            install(&bot.home, if bot.id == 1 { "build" } else { "docs" });
        }
        let home = data.bots.iter().find(|b| b.id == 1).unwrap().home.clone();
        view.update(cx, |w, cx| w.bots_event(Event::Snapshot(data), cx));
        act(&view, cx, Act::Bots(Action::Home));
        for (id, expected) in [(1, "build"), (2, "docs")] {
            act(&view, cx, Act::Bots(Action::Tools(id)));
            let servers = |w: &super::Workspace| {
                let panel = w.bots.tools.as_ref().unwrap();
                assert_eq!(panel.id, id);
                let inventory = panel.result.as_ref().unwrap().as_ref().unwrap();
                inventory.servers.clone()
            };
            assert_eq!(view.read_with(cx, |w, _| servers(w)), [expected], "{agent}");
            if id == 1 {
                let file = if agent == "codex" {
                    home.join(".codex/config.toml")
                } else {
                    home.join("mcp/servers.json")
                };
                view.read_with(cx, |w, _| {
                    let panel = w.bots.tools.as_ref().unwrap();
                    let inventory = panel.result.as_ref().unwrap().as_ref().unwrap();
                    assert_eq!(inventory.mcp_dir, file.parent().unwrap());
                });
                fs::write(file, "broken config: private data").unwrap();
                click(cx, "bot-tools-refresh");
                assert!(view.read_with(cx, |w, _| {
                    matches!(w.bots.tools.as_ref().unwrap().result, Some(Err(())))
                }));
                assert!(cx.debug_bounds("bot-tools-error").is_some());
                install(&home, "issues");
                click(cx, "bot-tools-refresh");
                assert_eq!(view.read_with(cx, |w, _| servers(w)), ["issues"], "{agent}");
            }
            click(cx, "bot-tools-done");
        }
    }
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn bot_tools_remain_scrollable_and_dismissible_when_narrow(cx: &mut TestAppContext) {
    use crate::extensions::locale::{self, LANGUAGES};
    let (view, cx, recv) = fixture(cx);
    let (_temp, snapshot) = tool_fixture();
    cx.simulate_resize(size(px(760.), px(490.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = 19);
        w.bots_event(snapshot, cx);
    });
    act(&view, cx, Act::Bots(Action::Home));
    act(&view, cx, Act::Bots(Action::Tools(2)));
    for lang in 0..LANGUAGES.len() {
        view.update(cx, |w, cx| {
            locale::activate(lang, Default::default());
            let panel = w.bots.tools.as_mut().unwrap();
            let items = panel.result.as_mut().unwrap().as_mut().unwrap();
            items.servers = (0..30).map(|i| format!("build-server-{i:02}")).collect();
            cx.notify();
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("bot-tools-panel").unwrap();
        let body = cx.debug_bounds("bot-tools-body").unwrap();
        let done = cx.debug_bounds("bot-tools-done").unwrap();
        let chat = cx.debug_bounds("bot-tools-chat").unwrap();
        assert!(panel.right() <= px(760.) && panel.bottom() <= px(490.));
        assert!(body.size.height > px(0.) && body.bottom() <= done.top());
        assert!(panel.contains(&chat.center()) && panel.contains(&done.center()));
    }
    locale::activate(0, Default::default());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.bots.tools.is_none()
        && w.deck == Some(super::Deck::Bots)));
    assert!(changes(&recv).is_empty());
}

fn fleet(count: i64) -> crate::hosts::Fleet {
    let configs = (1..=count).map(|id|serde_json::from_value(serde_json::json!({
        "id":id, "name":format!("Host {id}"),"kind":"Ssh","root":"","directory":"","target":"demo","session":"","network":false,"digest":null
    })).unwrap()).collect();
    crate::hosts::Fleet {
        configs,
        ..Default::default()
    }
}

#[gpui::test]
fn workspace_assistant_can_be_created_without_a_project_or_local_login(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(820.)));
    view.update(cx, |w, cx| {
        w.project = None;
        w.roots.clear();
        w.launcher.available.clear();
        w.hosts_event(crate::hosts::Event::Snapshot(fleet(1)), cx);
    });
    act(&view, cx, Act::Bots(Action::New));
    cx.simulate_input("Builder");
    click(cx, "bot-host");
    click(cx, "bot-option-1");
    click(cx, "bot-agent-codex");
    click(cx, "bot-create-submit");
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Create{name,agent,host:Some(1),profile:0,..}] if name=="Builder" && agent=="codex")
    );
}

pub(super) fn project_data() -> Event {
    let Event::Snapshot(mut data) = demo() else {
        unreachable!()
    };
    let mut project = data.bots[1].clone();
    project.root = "/test".into();
    project.id = 20;
    project.name = "Project #2".into();
    data.bots.push(project);
    let mut worker = data.jobs[0].clone();
    worker.id = 12;
    worker.state = "queued".into();
    worker.detail = String::new();
    worker.parent = Some(10);
    worker.position = 1;
    worker.session = None;
    worker.source = "项目 Bot".into();
    let mut foreign = worker.clone();
    foreign.id = 13;
    foreign.position = 2;
    foreign.root = "/different".into();
    foreign.parent = None;
    let mut parent = worker.clone();
    parent.id = 10;
    parent.bot = 20;
    parent.name = "Project #2".into();
    parent.parent = None;
    parent.source = "手动".into();
    parent.state = "planning".into();
    parent.position = 0;
    let mut unassigned = worker.clone();
    unassigned.id = 11;
    unassigned.bot = 0;
    unassigned.position = 0;
    unassigned.state = "unassigned".into();
    data.jobs
        .splice(0..0, [foreign, worker, unassigned, parent]);
    Event::Snapshot(data)
}

#[gpui::test]
fn project_thread_links_to_scoped_tasks_and_keeps_drafts(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1480.), px(860.)));
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    assert!(view.read_with(cx, |w, _| {
        w.bots.count() == 2
            && w.bots
                .project_tasks(std::path::Path::new("/test"))
                .filter(|j| j.active())
                .count()
                == 3
            && w.bots.queue_len(1) == 2
            && w.bots.busy(1)
            && !w.bots.busy(20)
    }));
    click(cx, "toggle-project-chat");
    click(cx, "project-input");
    cx.simulate_input("请拆分项目任务");
    click(cx, "project-step-12");
    assert!(cx.debug_bounds("job-detail-12").is_some());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.bots.selected_task().is_none()));
    assert!(cx.debug_bounds("task-job-13").is_none());
    assert!(cx.debug_bounds("task-job-10").is_none());
    assert!(cx.debug_bounds("task-job-11").is_some());
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    click(cx, "project-input");
    assert!(view.read_with(cx, |w, _| w.project_composing()
        && w.dialog.form.text == "请拆分项目任务"));
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("先分析依赖");
    assert!(changes(&commands).is_empty());
    cx.simulate_keystrokes("enter");
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Run(20, value, root)]
        if value=="请拆分项目任务\n先分析依赖" && root==std::path::Path::new("/test"))
    );
}

#[gpui::test]
fn board_filters_and_assignment_require_explicit_confirmation(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    cx.simulate_resize(size(px(1080.), px(740.)));
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    click(cx, "task-filter-3");
    assert_eq!(
        view.read_with(cx, |w, _| w.bots.board.tab),
        super::board::View::Attention
    );
    click(cx, "task-filter-3");
    click(cx, "task-job-11");
    click(cx, "task-assign-11");
    click(cx, "bot-option-1");
    assert!(changes(&commands).is_empty());
    click(cx, "bot-confirm");
    assert!(matches!(
        changes(&commands).as_slice(),
        [Change::Assign(11, 2)]
    ));
    click(cx, "task-detail-back");
    click(cx, "add-task");
    cx.simulate_input("安排验收测试");
    cx.simulate_keystrokes("enter");
    assert!(changes(&commands).is_empty());
    click(cx, "bot-confirm");
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Run(0, goal, root)]
        if goal=="安排验收测试" && root==std::path::Path::new("/test"))
    );
}

#[gpui::test]
fn project_coordinator_owns_the_header_but_is_not_a_temporary_session(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    let Event::Snapshot(mut data) = project_data() else {
        unreachable!()
    };
    data.jobs.iter_mut().find(|j| j.id == 10).unwrap().session = Some(98);
    view.update(cx, |w, cx| {
        let mut session = w.library.items[0].clone();
        session.id = 98;
        session.agent = "claude".into();
        session.link.kind = "bot".into();
        session.bot_id = Some(20);
        w.library.items.push(session);
        w.bots_event(Event::Snapshot(data), cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("session-row-7").is_some());
    assert!(cx.debug_bounds("session-row-98").is_none());
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.next_running(), Some(7));
        assert!(
            !w.results()
                .iter()
                .any(|(_, a)| matches!(a, Act::Session(98)))
        );
        assert_eq!(w.status_session().map(|s| s.id), Some(7));
    });
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(7));
        assert_eq!(w.status_session().map(|s| s.id), Some(98));
    });
    click(cx, "project-edit");
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(crate::ui::Dialog::Space(_))
    )));
    assert!(changes(&commands).is_empty());
}

#[gpui::test]
fn project_configuration_keeps_identity_and_never_dispatches(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    click(cx, "project-config");
    assert!(cx.debug_bounds("bot-name").is_none());
    click(cx, "bot-agent-codex");
    click(cx, "bot-create-submit");
    assert!(view.read_with(cx, |w, _| !w.bot_editor_open()));
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Configure{bot:20,agent,profile:0,host:None}] if agent=="codex")
    );
}

#[gpui::test]
fn busy_assistant_accepts_queued_work_and_shows_all_project_tickets(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Bots(Action::Detail(1)));
    assert!(
        cx.debug_bounds("job-detail-12").is_some() && cx.debug_bounds("job-detail-13").is_some()
    );
    assert!(cx.debug_bounds("job-detail-10").is_none());
    act(&view, cx, Act::Bots(Action::Run(1)));
    cx.simulate_input("准备另一个版本");
    cx.simulate_keystrokes("enter");
    click(cx, "bot-confirm");
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Run(1,_,root)] if root==std::path::Path::new("/test"))
    );
}

#[gpui::test]
fn late_snapshots_cannot_expose_assistants_after_workspace_switch(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    view.update(cx, |w, cx| {
        w.workspace.catalog.active = 2;
        w.bots_event(project_data(), cx);
    });
    assert!(view.read_with(cx, |w, _| w.bots.count() == 0 && w.bots.queues.is_empty()));
}

#[gpui::test]
fn project_and_board_keep_controls_visible_across_locales_and_themes(cx: &mut TestAppContext) {
    use crate::extensions::{locale, themes};
    let (view, cx, _) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    for (i, lang) in locale::LANGUAGES.iter().enumerate() {
        let (width, height) = if i % 2 == 1 {
            (760., 520.)
        } else {
            (1360., 820.)
        };
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_theme(i % themes::THEMES.len());
            w.extensions.settings.choose_language(Some(i));
            w.extensions.settings.apply();
            w.change_prefs(cx, |p| p.ui_size = if i % 2 == 1 { 18 } else { 13 });
            cx.notify();
        });
        act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
        for key in [
            "project-input",
            "submit-project-message",
            "project-open-agent",
            "project-edit",
            "project-config",
        ] {
            let bounds = cx.debug_bounds(key).unwrap();
            assert!(
                bounds.left() >= px(0.)
                    && bounds.right() <= px(width)
                    && bounds.top() >= px(0.)
                    && bounds.bottom() <= px(height)
                    && bounds.size.height > px(0.),
                "{key} · {} {bounds:?}",
                lang.code
            );
        }
        let cards = cx.debug_bounds("project-summary").unwrap();
        let board = cx.debug_bounds("task-board").unwrap();
        let input = cx.debug_bounds("project-input").unwrap();
        assert!(board.top() >= cards.bottom(), "{} {board:?}", lang.code);
        assert!(board.right() <= px(width), "{} {board:?}", lang.code);
        if width > 1000. {
            let row = cx.debug_bounds("task-job-12").unwrap();
            let title = cx.debug_bounds("task-title-12").unwrap();
            assert!(
                title.is_contained_within(&row) && title.size.width >= row.size.width - px(30.),
                "{} {title:?} {row:?}",
                lang.code
            );
            let add = cx.debug_bounds("add-task").unwrap();
            assert!(
                row.top() >= add.bottom()
                    && row.bottom() <= input.top()
                    && row.right() <= px(width),
                "{} {row:?}",
                lang.code
            );
        }
        let cite = cx.debug_bounds("project-cite-task").unwrap();
        let open = cx.debug_bounds("project-open-agent").unwrap();
        let send = cx.debug_bounds("submit-project-message").unwrap();
        assert!(
            cite.right() < open.left() && open.right() < send.left(),
            "{} {cite:?} {open:?} {send:?}",
            lang.code
        );
        assert!((cite.center().y - open.center().y).abs() <= px(1.));
        click(cx, "project-open-agent");
        let bar = cx.debug_bounds("project-agent-bar").unwrap();
        let back = cx.debug_bounds("project-agent-back").unwrap();
        assert!(
            back.is_contained_within(&bar) && back.right() <= px(width),
            "{} {bar:?} {back:?}",
            lang.code
        );
        click(cx, "project-agent-back");
    }
}

#[gpui::test]
fn project_documents_are_bound_to_the_original_coordinator(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    act(&view, cx, Act::Bots(Action::Read(20, Document::Memory)));
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Bots(Request::Read(20, Document::Memory))))
    );
    view.update(cx, |w, cx| {
        w.bots_event(Event::Document(1, Document::Memory, "other".into()), cx)
    });
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    view.update(cx, |w, cx| {
        w.bots_event(Event::Document(20, Document::Memory, "project".into()), cx)
    });
    cx.simulate_input("-notes");
    cx.simulate_keystrokes("enter");
    assert!(
        matches!(changes(&commands).as_slice(),[Change::Save{bot:20,doc:Document::Memory,text,original}] if original=="project" && text=="project-notes")
    );
}

#[gpui::test]
fn project_drawer_appends_to_the_bot_draft_and_leaves_the_parked_session_alone(
    cx: &mut TestAppContext,
) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| {
        w.bots_event(project_data(), cx);
        w.library
            .feeds
            .entry(7)
            .or_default()
            .editor
            .insert("temporary draft");
    });
    act(&view, cx, Act::Deck(Some(super::Deck::ProjectHome)));
    click(cx, "project-input");
    cx.simulate_input("project draft");
    let drawer = if cfg!(target_os = "macos") {
        "cmd-d"
    } else {
        "ctrl-d"
    };
    cx.simulate_keystrokes(drawer);
    view.read_with(cx, |w, _| {
        assert!(!w.layout.drawer_open);
        assert!(w.project_composing());
        assert_eq!(w.dialog.form.text, "project draft");
    });
    cx.simulate_keystrokes(drawer);
    click(cx, "inspector-prompts");
    click(cx, "inspector-refill-0");
    assert!(view.read_with(cx, |w, _| w.project_composing()
        && w.dialog.form.text == "project draft\n验证版本"));
    click(cx, "inspector-files");
    click(cx, "inspector-entry-1");
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(
                crate::ui::Update::Preview(
                    "/test".into(),
                    "index.html".into(),
                    false,
                    "<body>".into(),
                ),
                window,
                cx,
            );
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    click(cx, "add-selection");
    view.read_with(cx, |w, _| {
        assert!(w.project_composing());
        assert!(
            w.dialog
                .form
                .text
                .starts_with("project draft\n验证版本\nindex.html:L1")
        );
        assert!(w.dialog.form.text.contains("<body>"));
        assert_eq!(w.feed().unwrap().editor.text, "temporary draft");
    });
    assert!(changes(&commands).is_empty());
}

#[gpui::test]
fn workspace_pages_follow_the_settings_column_after_resizing(cx: &mut TestAppContext) {
    use crate::ui::{Deck, layout::SidebarMode, settings};
    let (view, cx, _) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    for (width, sidebar) in [(880., 208.), (1280., 322.), (1900., 274.)] {
        cx.simulate_resize(size(px(width), px(880.)));
        view.update(cx, |w, cx| {
            w.layout.sidebar_mode = Some(SidebarMode::Full);
            w.layout.sidebar_width = sidebar;
            w.layout.drawer = Some(false);
            cx.notify();
        });
        act(&view, cx, settings::open());
        let form = cx.debug_bounds("settings-content").unwrap();
        let check = |cx: &mut gpui::VisualTestContext, key| {
            let b = cx
                .debug_bounds(key)
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                (b.left() - form.left()).abs() <= px(1.)
                    && (b.right() - form.right()).abs() <= px(1.),
                "{key} at {width}: {b:?} / {form:?}"
            );
        };
        act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
        for key in [
            "project-title",
            "project-summary",
            "task-board",
            "project-composer",
        ] {
            check(cx, key);
        }
        click(cx, "toggle-project-chat");
        check(cx, "project-composer");
        click(cx, "toggle-project-chat");
        click(cx, "project-open-agent");
        assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::ProjectAgent));
        check(cx, "project-composer");
        click(cx, "project-agent-back");
        act(&view, cx, Act::Bots(Action::Home));
        check(cx, "bot-card-1");
        act(&view, cx, Act::Bots(Action::Detail(1)));
        check(cx, "bot-detail-1");
        act(&view, cx, Act::Deck(Some(Deck::Hosts)));
        let list = cx.debug_bounds("host-list-card").unwrap();
        let add = cx.debug_bounds("host-new").unwrap();
        assert!((list.left() - form.left()).abs() <= px(1.));
        assert!((add.right() - form.right()).abs() <= px(1.));
        act(&view, cx, Act::Dashboard);
        check(cx, "observatory-monitor");

        // Keep the center the same width. A narrow window overlays the drawer;
        // a wider window has to grow by the width of the docked drawer.
        view.update(cx, |w, cx| {
            w.layout.drawer = Some(true);
            w.layout.drawer_width = 300.;
            cx.notify();
        });
        if width >= 900. {
            cx.simulate_resize(size(px(width + 300.), px(880.)));
        }
        act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
        assert!(cx.debug_bounds("resize-drawer").is_some());
        check(cx, "project-summary");
        check(cx, "project-composer");
    }
}
