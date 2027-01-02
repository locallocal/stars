use super::{Command, Update, start};
use crate::{
    agents::AGENTS,
    jobs::Cli,
    pty,
    session::{Link, Message},
    store::Store,
    terminal_settings::{CellSize, TerminalSettings},
    vt::Input,
};
use anyhow::Result;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command as Child,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn wait_for_update(
    events: &async_channel::Receiver<Update>,
    matches: &dyn Fn(&Update) -> bool,
) -> Result<Update> {
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        if let Ok(e) = events.try_recv() {
            if let Update::Error(message) | Update::Unavailable(message) = e {
                anyhow::bail!(message);
            }
            if matches(&e) {
                return Ok(e);
            }
        } else {
            thread::sleep(Duration::from_millis(3));
        }
    }
    anyhow::bail!("timed out waiting for Stars engine");
}

#[test]
fn bot_sessions_keep_their_home_across_engine_restarts() -> Result<()> {
    let Some(test_root) = env::var_os("STARS_BOT_TEST_ROOT") else {
        let d = tempfile::tempdir()?;
        let root = d.path().canonicalize()?;
        fs::create_dir(root.join("workspace"))?;
        fs::create_dir(root.join("normal"))?;
        let script = root.join("probe-agent");
        fs::write(
            &script,
            r#"#!/bin/sh
[ -n "$STARS_SESSION_ID" ] || exit 0
printf '%s\n' "$HOME" "$CODEX_HOME" "$STARS_BOT_HOME" "${STARS_BOT_ACCESS:+yes}" > probe
"#,
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        for phase in ["launch", "restart"] {
            let output = Child::new(env::current_exe()?)
                .env("STARS_BOT_TEST_ROOT", &root)
                .env("STARS_BOT_TEST_PHASE", phase)
                .env("STARS_DATA_DIR", root.join("state"))
                .env("HOME", root.join("normal"))
                .env_remove("CODEX_HOME")
                .env(crate::agents::bin_var("codex"), &script)
                .args([
                    "--exact",
                    "engine::tests::bot_sessions_keep_their_home_across_engine_restarts",
                    "--nocapture",
                ])
                .output()?;
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return Ok(());
    };
    let test_root = PathBuf::from(test_root);
    let root = test_root.join("workspace");
    let (tx, events) = start(Some(root.clone()));
    wait_for_update(&events, &|e| matches!(e, Update::Project(_, true)))?;
    let db = Store::open()?;
    let cli = |args: &[&str]| -> Result<()> {
        let (reply, rx) = mpsc::channel();
        tx.send(Command::Cli(Cli {
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: root.clone(),
            session: None,
            reply,
        }))?;
        rx.recv_timeout(Duration::from_secs(5))?
            .map_err(anyhow::Error::msg)?;
        Ok(())
    };
    let probe = || -> Result<(i64, String)> {
        let Update::Exited(id, code) =
            wait_for_update(&events, &|e| matches!(e, Update::Exited(..)))?
        else {
            unreachable!()
        };
        assert_eq!(code, 0);
        let contents = fs::read_to_string(root.join("probe"))?;
        fs::remove_file(root.join("probe"))?;
        Ok((id, contents))
    };
    let sessions = db.sessions()?;
    let restart = env::var("STARS_BOT_TEST_PHASE")? == "restart";
    assert_eq!(sessions.len(), if restart { 3 } else { 0 });
    if !restart {
        for name in ["A", "B"] {
            cli(&["bot", "create", "--name", name, "--agent", "codex"])?;
        }
    }
    // The third job shares the first bot's tools even though the two bots
    // share a project, agent and account. Reopen using desktop history only.
    for (index, name) in ["A", "B", "A"].into_iter().enumerate() {
        if !restart {
            cli(&["bot", "run", "--bot", name, "--prompt", "test"])?;
        } else {
            tx.send(Command::Start(
                root.clone(),
                "codex".into(),
                Some(sessions[index].id),
                Link::default(),
            ))?;
        }
        let (id, contents) = probe()?;
        let bot: i64 =
            db.0.query_row("SELECT id FROM bot_config WHERE name=?1", [name], |r| {
                r.get(0)
            })?;
        assert_eq!(db.session_bot_id(id)?, bot);
        let home = test_root.join(format!("state/workspaces/1/bots/bot-{bot}"));
        assert_eq!(
            contents,
            format!("{0}\n{0}/.codex\n{0}\nyes\n", home.display())
        );
    }
    if restart {
        tx.send(Command::Start(
            root.clone(),
            "codex".into(),
            None,
            Link::default(),
        ))?;
        let (id, contents) = probe()?;
        assert!(db.session_bot_id(id).is_err());
        assert_eq!(contents, format!("{}/normal\n\n\n\n", test_root.display()));
        tx.send(Command::Start(
            root.clone(),
            "codex".into(),
            None,
            Link {
                kind: "bot".into(),
                ..Default::default()
            },
        ))?;
        let result = wait_for_update(&events, &|e| matches!(e, Update::Started(_)));
        assert!(matches!(result, Err(e) if e.to_string().contains("无法验证此会话所属的助手")));
    }
    tx.send(Command::Close(None))?;
    wait_for_update(&events, &|e| matches!(e, Update::Quit))?;
    Ok(())
}

#[test]
fn project_turns_share_one_agent_and_keep_their_session_after_restart() -> Result<()> {
    use crate::bots::{Change, Event, Request};
    use std::os::unix::net::UnixDatagram;
    let Some(dir) = env::var_os("STARS_PROJECT_CHAT_TEST") else {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let script = dir.join("chat-agent");
        fs::create_dir(dir.join("workspace"))?;
        fs::write(
            &script,
            r#"#!/bin/sh
[ -n "$STARS_SESSION_ID" ] || exit 0
[ "$STARS_PROJECT_BOT" = 1 ] || exit 2
stty raw -echo
printf '%s' "$STARS_EVENT_SOCKET" > inbox
printf 'project-terminal-ready\r\n'
exec cat > /dev/null
"#,
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        for _ in 0..2 {
            let output = Child::new(env::current_exe()?)
                .env("STARS_PROJECT_CHAT_TEST", &dir)
                .env("STARS_DATA_DIR", dir.join("state"))
                .env("HOME", &dir)
                .env_remove("CODEX_HOME")
                .env(crate::agents::bin_var("codex"), &script)
                .args(["--exact", "engine::tests::project_turns_share_one_agent_and_keep_their_session_after_restart", "--nocapture"])
                .output()?;
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return Ok(());
    };
    let root = PathBuf::from(dir).join("workspace");
    let (tx, events) = start(Some(root.clone()));
    let until = |matches: &dyn Fn(&Update) -> bool| wait_for_update(&events, matches);
    let Update::Bots(Event::Snapshot(data)) = until(
        &|e| matches!(e, Update::Bots(Event::Snapshot(data)) if data.project(&root).is_some()),
    )?
    else {
        unreachable!()
    };
    let bot = data.project(&root).unwrap().id;
    let db = Store::open()?;
    let old = db.project_chat(bot)?.map(|(id, _)| id);
    let restart = old.is_some();
    for text in ["询问进度", "继续说明"] {
        tx.send(Command::Bots(Request::Change(Change::Run(
            bot,
            text.into(),
            root.clone(),
        ))))?;
    }
    let Update::Sent(session, first) = until(&|e| matches!(e, Update::Sent(..)))? else {
        unreachable!()
    };
    if restart {
        assert_eq!(old, Some(session));
        assert!(first.contains("已补充说明"));
    }
    // Opening and leaving the project terminal only changes visibility.
    // The scheduler keeps the same live process across both turns.
    tx.send(Command::Visible(vec![session]))?;
    tx.send(Command::Size(session, 96, 18))?;
    until(&|e| {
        matches!(e, Update::Frame(id, frame) if *id == session
        && frame.rows.len() == 18
        && frame.copy((0, 0), (17, 95)).contains("project-terminal-ready"))
    })?;
    tx.send(Command::Visible(vec![]))?;
    tx.send(Command::Check(None))?;
    until(&|e| matches!(e, Update::Guard(None, _, _, 1)))?;
    let socket = UnixDatagram::unbound()?;
    let inbox = fs::read_to_string(root.join("inbox"))?;
    let turn = |prompt: &str| -> i64 {
        prompt
            .split_once("worker done --turn ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let report = |turn: Option<i64>, text: &str| -> Result<()> {
        let event = serde_json::json!({"type":"worker_done", "text":text, "turn":turn});
        socket.send_to(&serde_json::to_vec(&event)?, &inbox)?;
        Ok(())
    };
    let initial = turn(&first);
    report(Some(initial), "正在整理")?;
    let Update::Sent(second, prompt) = until(&|e| matches!(e, Update::Sent(..)))? else {
        unreachable!()
    };
    assert_eq!(second, session);
    assert!(prompt.contains("正在整理") && prompt.contains("继续说明"));
    let current = turn(&prompt);
    assert_ne!(current, initial);
    report(Some(initial), "上一轮迟到的结果")?;
    report(None, "无轮次")?;
    report(Some(current), "已补充说明")?;
    let Update::Bots(Event::Snapshot(done)) = until(&|e| {
        matches!(e, Update::Bots(Event::Snapshot(data))
        if data.jobs.iter().all(|job| job.state=="done" && job.session==Some(session)))
    })?
    else {
        unreachable!()
    };
    assert_eq!(done.jobs[0].detail, "已补充说明");
    assert_eq!(db.sessions()?.len(), 1);
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM launches", [], |r| r.get::<_, i64>(0))?,
        if restart { 2 } else { 1 }
    );
    tx.send(Command::Check(None))?;
    until(&|e| matches!(e, Update::Guard(None, _, _, 0)))?;
    if restart {
        tx.send(Command::Forget(root))?;
        until(
            &|e| matches!(e, Update::Library(roots, sessions) if roots.is_empty() && sessions.is_empty()),
        )?;
    }
    tx.send(Command::Close(None))?;
    until(&|e| matches!(e, Update::Quit))?;
    Ok(())
}

// Run in a fresh process to isolate data, PATH and CLI profiles even under
// cargo's parallel test runner. The probe never invokes a real model CLI.
#[test]
fn workspace_roundtrip() -> Result<()> {
    let Some(test_root) = env::var_os("STARS_ENGINE_TEST_ROOT") else {
        let d = tempfile::tempdir()?;
        let root = d.path().canonicalize()?;
        let script = root.join("echo-agent");
        fs::write(
            &script,
            r#"#!/bin/sh
if [ "$1" = "--profile" ] && [ "$2" = "acp" ]; then
    read -r init
    echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
    read -r session
    echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"one"}}'
    read -r prompt
    case "$prompt" in
        *session/prompt*世界-*) echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"one","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ACP reply"}}}}' ;;
        *) exit 1 ;;
    esac
    echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
    read -r finish
    exit 0
fi
printf '\033]133;C\007READY:%s[%s][%s]\r\n' "$#" "$1" "$2"
read -r line
printf '\033]133;D;0\007\033[32mreceived [%s]\033[0m\r\n' "$line"
read -r finish
"#,
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        let mut child = Child::new(env::current_exe()?);
        for preset in AGENTS {
            child.env(crate::agents::bin_var(preset.id), &script).env(
                format!(
                    "STARS_{}_LOG_DIR",
                    preset.id.to_ascii_uppercase().replace('-', "_")
                ),
                root.join("unused"),
            );
        }
        let output = child
            .env("STARS_BIN_AGY", root.join("missing"))
            .env("STARS_ENGINE_TEST_ROOT", &root)
            .env("STARS_DATA_DIR", root.join("state"))
            .args([
                "--exact",
                "engine::tests::workspace_roundtrip",
                "--nocapture",
            ])
            .output()?;
        assert!(output.status.success(), "{output:?}");
        return Ok(());
    };
    let script = PathBuf::from(&test_root).join("echo-agent");
    let root = PathBuf::from(test_root).join("workspace");
    fs::create_dir(&root)?;
    fs::write(root.join("hello.rs"), "fn main() {}")?;
    let (tx, events) = start(Some(root.clone()));
    let until = |matches: &dyn Fn(&Update) -> bool| wait_for_update(&events, matches);
    until(&|e| matches!(e,Update::Project(p,true) if p.files==["hello.rs"]))?;
    tx.send(Command::Preview(root.clone(), "hello.rs".into(), false))?;
    until(&|e| matches!(e,Update::Preview(_,_,_,s) if s=="fn main() {}"))?;
    tx.send(Command::Configure("agy", Some(script.clone())))?;
    until(
        &|e| matches!(e, Update::Detected(found, paths, info) if found.contains(&"agy") && paths.get("agy")==Some(&script) && info.resolved.get("agy")==Some(&script)),
    )?;
    tx.send(Command::Configure("shell", Some(script.clone())))?;
    until(
        &|e| matches!(e, Update::Detected(found, paths, _) if found.contains(&"shell") && paths.get("shell")==Some(&script)),
    )?;
    assert_eq!(Store::open()?.launchers()?["shell"], script);
    let literal = "$(touch unexpected); *";
    let settings = TerminalSettings {
        agent_args: [
            ("claude".into(), vec!["--model".into(), literal.into()]),
            ("shell".into(), vec!["-c".into(), "touch unexpected".into()]),
        ]
        .into(),
        ..Default::default()
    };
    tx.send(Command::TerminalSettings(
        settings.clone(),
        CellSize::default(),
    ))?;
    tx.send(Command::Start(
        root.clone(),
        "shell".into(),
        None,
        Link::default(),
    ))?;
    let Update::Started(shell) = until(&|e| matches!(e, Update::Started(s) if s.agent == "shell"))?
    else {
        unreachable!()
    };
    until(
        &|e| matches!(e, Update::Frame(id,f) if *id == shell.id && f.copy((0,0),(11,83)).contains("READY:0[][]")),
    )?;
    // Switching changes the visible catalog and subscriptions, never the PTY.
    use crate::store::workspace::{Action, Setup, View};
    tx.send(Command::Workspace(Action::Create(
        "Team".into(),
        View {
            session: Some(shell.id),
            page: "session".into(),
            ..View::default()
        },
    )))?;
    until(&|e| matches!(e,Update::Workspace(c) if c.active==2 && c.projects.is_empty()))?;
    until(
        &|e| matches!(e,Update::Library(roots,sessions) if roots.is_empty() && sessions.is_empty()),
    )?;
    tx.send(Command::Check(None))?;
    until(&|e| matches!(e, Update::Guard(None, _, _, 1)))?;
    let other = root.with_file_name("other");
    fs::create_dir(&other)?;
    tx.send(Command::Workspace(Action::Add(
        other.clone(),
        Setup {
            details: crate::store::workspace::ProjectDetails {
                name: "Other".into(),
                description: "A second project".into(),
                ..Default::default()
            },
            agent: "codex".into(),
            profile: 0,
            host: None,
        },
    )))?;
    until(
        &|e| matches!(e,Update::Workspace(c) if c.active==2 && c.projects.get(&other).is_some_and(|p| p.details.description == "A second project")),
    )?;
    until(
        &|e| matches!(e,Update::Bots(crate::bots::Event::Snapshot(data)) if data.project(&other).is_some_and(|b|b.agent=="codex") && data.project(&root).is_none()),
    )?;
    tx.send(Command::Workspace(Action::Switch(1, View::default())))?;
    until(&|e| matches!(e,Update::Workspace(c) if c.active==1 && c.view.session==Some(shell.id)))?;
    until(&|e| {
        matches!(e,Update::Library(roots,sessions) if roots==std::slice::from_ref(&root) &&
        sessions.iter().any(|s|s.id==shell.id && s.pid.is_some() && s.pid==shell.pid))
    })?;
    until(&|e| matches!(e,Update::Project(p,true) if p.root==root))?;
    tx.send(Command::Close(Some(shell.id)))?;
    tx.send(Command::Configure("shell", None))?;
    until(&|e| matches!(e, Update::Detected(_, paths, _) if !paths.contains_key("shell")))?;
    assert!(!Store::open()?.launchers()?.contains_key("shell"));
    let mut ids = vec![];
    for p in AGENTS {
        tx.send(Command::Start(
            root.clone(),
            p.id.into(),
            None,
            Link::default(),
        ))?;
        if let Update::Started(s) = until(&|e| matches!(e, Update::Started(_)))? {
            ids.push(s.id);
        }
    }
    // A delayed callback from a previous incarnation must never affect the
    // current session. The queued dashboard request acts as an ordering fence.
    tx.send(Command::Hook(ids[0], 0, None, Message::default()))?;
    tx.send(Command::Stream(ids[0], 0, pty::Event::Exit(42)))?;
    tx.send(Command::Dashboard)?;
    let barrier = until(&|event| {
        matches!(
            event,
            Update::Hook(..) | Update::Exited(..) | Update::Buckets(_)
        )
    })?;
    assert!(matches!(barrier, Update::Buckets(_)));
    // The socket caller gets an error reply, without surfacing a desktop
    // error or forwarding privileged operations from a managed terminal.
    for (session, command, expected) in [
        (ids[0], "schedule", "请在工作台或独立终端管理自动化"),
        (i64::MAX, "status", "来源会话不可用"),
    ] {
        let (reply, response) = mpsc::channel();
        tx.send(Command::Cli(Cli {
            args: vec![command.into()],
            cwd: root.clone(),
            session: Some(session),
            reply,
        }))?;
        assert_eq!(
            response.recv_timeout(Duration::from_secs(5))?,
            Err(expected.into())
        );
    }
    // Neither of the tiled sessions owns keyboard focus. Resizing one
    // must not change its neighbour's terminal or restart either process.
    tx.send(Command::Select(None))?;
    tx.send(Command::Visible(vec![ids[0], ids[1]]))?;
    tx.send(Command::Size(ids[0], 84, 12))?;
    tx.send(Command::Size(ids[1], 96, 14))?;
    tx.send(Command::TerminalSettings(
        settings,
        CellSize {
            width: 12,
            height: 30,
        },
    ))?;
    let mut dimensions = std::collections::BTreeSet::new();
    while dimensions.len() < 2 {
        if let Update::Frame(id, f) = until(
            &|e| matches!(e,Update::Frame(id,f) if (*id==ids[0] && f.rows.len()==12)|| (*id==ids[1] && f.rows.len()==14)),
        )? {
            dimensions.insert((id, f.rows.len()));
        }
    }
    tx.send(Command::Visible(vec![]))?;
    let mut resumed = None;
    for (&id, preset) in ids.iter().zip(AGENTS) {
        tx.send(Command::Select(Some(id)))?;
        if preset.id == "dsh" {
            until(
                &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains("DeepSeek Harness")),
            )?;
            tx.send(Command::Input(id, Input::Text(format!("世界-{id}\r"))))?;
            until(
                &|e| matches!(e, Update::Messages(n,m) if *n==id && m.iter().any(|r|r.role=="assistant" && r.text=="ACP reply")),
            )?;
            continue;
        }
        let expected = if preset.id == "claude" {
            resumed = Some(id);
            format!("READY:2[--model][{literal}]")
        } else {
            "READY:0[][]".into()
        };
        until(
            &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains(&expected)),
        )?;
        tx.send(Command::Input(id, Input::Text(format!("世界-{id}\r"))))?;
        until(
            &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains(&format!("received [世界-{id}]"))),
        )?;
    }
    // Restarting a historical session must not inject the current desktop
    // arguments, even when the executable is the same.
    let resumed = resumed.unwrap();
    tx.send(Command::Input(resumed, Input::Text("exit\r".into())))?;
    until(&|e| matches!(e,Update::Exited(id,0) if *id == resumed))?;
    tx.send(Command::Start(
        root.clone(),
        "claude".into(),
        Some(resumed),
        Link::default(),
    ))?;
    until(&|e| matches!(e, Update::Started(s) if s.id == resumed))?;
    until(
        &|e| matches!(e,Update::Frame(id,f) if *id == resumed && f.copy((0,0),(11,83)).contains("READY:0[][]")),
    )?;
    assert!(!root.join("unexpected").exists());
    // Changing view must never replace the PTY or the isolated child profile.
    tx.send(Command::AddProfile("work".into()))?;
    let Update::Profiles(_, profile) = until(&|e| matches!(e,Update::Profiles(_,n) if *n>0))?
    else {
        unreachable!()
    };
    let link = Link {
        profile,
        parent: Some(ids[0]),
        chat: true,
        kind: "review".into(),
    };
    tx.send(Command::Branch(
        root.clone(),
        "claude".into(),
        link.clone(),
        "审查草稿".into(),
    ))?;
    let Update::Started(child) = until(&|e| matches!(e,Update::Started(s) if s.link==link))? else {
        unreachable!()
    };
    let id = child.id;
    until(&|e| matches!(e,Update::Seed(n,t) if *n==id&&t=="审查草稿"))?;
    tx.send(Command::View(id, false))?;
    tx.send(Command::Select(Some(id)))?;
    until(
        &|e| matches!(e,Update::Frame(n,f) if *n==id&&f.copy((0,0),(11,83)).contains("READY:0[][]")),
    )?;
    tx.send(Command::View(id, true))?;
    tx.send(Command::Deliver(id, "测试\n审查".into(), None))?;
    let mut ack = false;
    let mut echo = false;
    while !ack || !echo {
        match until(&|e| matches!(e,Update::Sent(n,_) |Update::Frame(n,_) if *n==id))? {
            Update::Sent(_, t) => {
                assert_eq!(t, "测试\n审查");
                ack = true;
            }
            Update::Frame(_, f) => {
                echo |= f.copy((0, 0), (11, 83)).contains("received [测试 审查]")
            }
            _ => unreachable!(),
        }
    }
    tx.send(Command::Dashboard)?;
    until(
        &|e| matches!(e,Update::Buckets(rows) if rows.iter().any(|r|r.profile==profile&&r.agent=="claude")),
    )?;
    tx.send(Command::Budget(profile, 500, 1_800))?;
    until(
        &|e| matches!(e,Update::Profiles(rows,n) if *n == profile && rows.iter().any(|p| p.id==profile && p.short==500 && p.long==1_800)),
    )?;
    tx.send(Command::DeleteProfile(profile))?;
    assert_eq!(
        until(&|e| matches!(e, Update::Profiles(..)))
            .err()
            .unwrap()
            .to_string(),
        "请先关闭使用此账号的运行中会话"
    );
    tx.send(Command::Input(id, Input::Text("exit\r".into())))?;
    until(&|e| matches!(e,Update::Exited(n,0) if *n == id))?;
    tx.send(Command::DeleteProfile(profile))?;
    until(&|e| matches!(e, Update::Profiles(rows,0) if rows.len()==1))?;
    tx.send(Command::Start(
        root.clone(),
        "claude".into(),
        Some(id),
        Link::default(),
    ))?;
    assert_eq!(
        until(&|e| matches!(e, Update::Started(_)))
            .err()
            .unwrap()
            .to_string(),
        "账号已删除，无法重新启动此会话"
    );
    tx.send(Command::Configure("agy", None))?;
    until(
        &|e| matches!(e, Update::Detected(found, paths, info) if !found.contains(&"agy") && !paths.contains_key("agy") && !info.resolved.contains_key("agy") && !info.desktop_only.contains(&"agy") && info.invalid_env.contains(&"agy")),
    )?;
    tx.send(Command::Check(None))?;
    until(&|e| matches!(e,Update::Guard(None,ports,false,_) if ports.is_empty()))?;
    tx.send(Command::Close(None))?;
    until(&|e| matches!(e, Update::Quit))?;
    let db = Store::open()?;
    assert_eq!(db.roots()?, vec![root]);
    let restored = db.sessions()?;
    assert_eq!(restored.len(), AGENTS.len() + 1);
    assert_eq!(restored.last().unwrap().link, link);
    assert!(restored.iter().all(|s| s.pid.is_none()));
    Ok(())
}

#[test]
fn desktop_refreshes_external_project_changes() -> Result<()> {
    use crate::projects::{git, run};

    // Isolate the engine's database, sockets and Git configuration from other tests.
    let Some(dir) = env::var_os("STARS_REFRESH_TEST_ROOT") else {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let output = Child::new(env::current_exe()?)
            .env("STARS_REFRESH_TEST_ROOT", &dir)
            .env("STARS_DATA_DIR", dir.join("state"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "--exact",
                "engine::tests::desktop_refreshes_external_project_changes",
                "--nocapture",
            ])
            .output()?;
        assert!(output.status.success(), "{output:?}");
        return Ok(());
    };
    let root = PathBuf::from(dir).join("workspace");
    fs::create_dir(&root)?;
    run(git(&root).args(["init", "-q", "-b", "main"]))?;
    let (tx, events) = start(Some(root.clone()));
    // Wait on actual events with a deadline, independent of the reactor's tick phase.
    let (send, updates) = mpsc::channel();
    thread::spawn(move || {
        while let Ok(event) = events.recv_blocking() {
            if matches!(
                event,
                Update::Project(..) | Update::Error(_) | Update::Unavailable(_) | Update::Quit
            ) && send.send(event).is_err()
            {
                break;
            }
        }
    });
    let next = |seconds| -> Result<Update> {
        match updates.recv_timeout(Duration::from_secs(seconds))? {
            Update::Error(message) | Update::Unavailable(message) => anyhow::bail!(message),
            event => Ok(event),
        }
    };
    assert!(matches!(next(10)?, Update::Project(p, true)
        if p.root == root && p.branch == "main" && p.files.is_empty()));

    // No session, terminal output, save notification or explicit refresh.
    let path = root.join("external.txt");
    fs::write(&path, "first\nsecond\n")?;
    assert!(matches!(next(12)?, Update::Project(p, false)
        if p.root == root && p.files == ["external.txt"] && p.added == 2));

    // Reactivation must catch up before another regular poll would be due.
    tx.send(Command::WindowActive(false))?;
    fs::remove_file(path)?;
    run(git(&root).args(["checkout", "-q", "-b", "review"]))?;
    tx.send(Command::WindowActive(true))?;
    assert!(matches!(next(4)?, Update::Project(p, false)
        if p.root == root && p.branch == "review" && p.files.is_empty()
            && p.changes.is_empty() && p.added == 0));
    tx.send(Command::Close(None))?;
    assert!(matches!(next(5)?, Update::Quit));
    Ok(())
}
