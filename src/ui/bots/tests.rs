use super::{Act, Action, Bot, Change, Cmd, Data, Document, Event, Page, Plan, Record, Request};
use crate::{
    bots::{Batch, Crew},
    ui::tests::{act, fixture},
};
use gpui::{TestAppContext, px, size};

#[test]
fn bot_notices_keep_filenames_and_user_content_separate_from_translated_labels() {
    use super::{bot_notice, crew::group_summary, document_label};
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
        let report = group_summary("协作中 · 0/1\n@任务助手 · 协作中");
        assert!(report.ends_with(" · 0/1\n@任务助手 · 协作中"));
        if index != 0 {
            assert!(!report.starts_with("协作中"), "{}", language.code);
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
            name: name.into(),
            root: "/test".into(),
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

fn click(cx: &mut gpui::VisualTestContext, name: &'static str) {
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
fn project_popup_stays_inside_a_short_window_and_protects_the_draft(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(800.), px(480.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = 19);
        w.roots
            .extend((0..50).map(|i| std::path::PathBuf::from(format!("/repo/{i}"))));
    });
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bots-add");
    cx.simulate_input("Draft");
    let trigger = cx.debug_bounds("bot-project").unwrap();
    let agent = cx.debug_bounds("bot-agent-claude").unwrap();
    click(cx, "bot-project");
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
        "bot-project",
        "bot-option-2",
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
            root,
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
    assert_eq!(root.to_str(), Some("/other"));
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
        matches!(changes(&recv).as_slice(),[Change::Create{name,root:r,agent:a,profile:9,template:t,soul:Some(s),goal:g}]
        if name == "Alpha2" && r == root && a == agent && t == template && s == soul && g == goal)
    );
    let bot = Bot {
        id: 42,
        name: "Alpha2".into(),
        agent: agent.clone(),
        home: "/test/bots/bot-42".into(),
        root: root.clone(),
        profile: 9,
        enabled: true,
        template: template.clone(),
        goal: goal.clone(),
    };
    view.update(cx, |w, cx| w.bots_event(Event::Created(Ok(bot)), cx));
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| !w.bot_editor_open() && w.bots.count() == 1));
    assert!(cx.debug_bounds("bot-card-42").is_some());
    act(&view, cx, Act::Bots(Action::Target(42)));
    assert!(view.read_with(cx, |w, _| w.bots.selected_rule() == "0 9 * * *"));
    click(cx, "schedule-goal");
    assert!(view.read_with(cx, |w, _| &w.dialog.form.text == goal));
    cx.simulate_keystrokes("enter escape");
    assert!(view.read_with(cx, |w, _| !w.bot_confirming()));
    act(&view, cx, Act::Deck(None));
    act(&view, cx, Act::Bots(Action::Run(42)));
    assert!(view.read_with(cx, |w, _| &w.dialog.form.text == goal));
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.bot_confirming()));
    assert!(cx.debug_bounds("bot-confirm").is_some());
    cx.simulate_keystrokes("escape");
    assert!(changes(&recv).is_empty());
}

#[gpui::test]
fn template_and_cli_configuration_preserve_a_custom_name(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1220.), px(820.)));
    act(&view, cx, Act::Bots(Action::Home));
    click(cx, "bot-template-0");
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
    click(cx, "bot-project");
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
fn compact_editor_rejects_missing_project_shell_and_invalid_names(cx: &mut TestAppContext) {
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
        w.set_bot_root("/test".into());
        cx.notify();
    });
    cx.simulate_keystrokes("enter");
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
    act(&view, cx, Act::Bots(Action::Template(0)));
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
fn new_bot_layout_and_readability_across_themes(cx: &mut TestAppContext) {
    use crate::{
        extensions::{locale, themes},
        ui::typography,
    };
    let (view, cx, _recv) = fixture(cx);
    act(&view, cx, Act::Bots(Action::Home));
    act(&view, cx, Act::Bots(Action::Template(4)));
    for (index, (name, palette)) in themes::THEMES.into_iter().enumerate() {
        let narrow = index % 2 == 1;
        let (width, height) = if narrow { (720., 480.) } else { (1360., 850.) };
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| {
            themes::activate(palette);
            locale::activate(index % locale::LANGUAGES.len(), Default::default());
            typography::activate(if narrow { 19 } else { 13 }, "", &w.settings.fonts);
            w.launcher.available = crate::agents::AGENTS.iter().map(|p| p.id).collect();
            w.set_bot_root("/project/目录".repeat(25).into());
            cx.notify();
        });
        cx.run_until_parked();
        let [panel, field, template, project, account, cancel, create] = [
            "bot-editor",
            "bot-name",
            "bot-preset-0",
            "bot-project",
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
    click(cx, "bot-tools-2");
    let (id, skills, _) = view.read_with(cx, |w, _| selected(w));
    assert_eq!(id, 2);
    assert_eq!(skills, ["Atlas"]);
    click(cx, "bot-tools-chat");
    assert!(view.read_with(cx, |w, _| w.bots.tools.is_none()
        && w.dialog.form.text.is_empty()));
    cx.simulate_input("请添加发布检查技能");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| matches!(w.bots.pending, Some(Change::Run(2, _)))));
    assert!(changes(&recv).is_empty());
    click(cx, "bot-confirm");
    assert!(
        matches!(changes(&recv).as_slice(), [Change::Run(2, text)] if text == "请添加发布检查技能")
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
