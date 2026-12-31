use super::{Command, Update, start};
use crate::{
    agents::AGENTS,
    jobs::Cli,
    pty,
    session::{Link, Message},
    store::Store,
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
printf '\033]133;C\007READY\r\n'
read -r line
printf '\033]133;D;0\007\033[32mreceived [%s]\033[0m\r\n' "$line"
read -r finish
"#,
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        let mut child = Child::new(env::current_exe()?);
        for preset in AGENTS {
            child
                .env(format!("STARS_BIN_{}", preset.id.to_uppercase()), &script)
                .env(
                    format!("STARS_{}_LOG_DIR", preset.id.to_uppercase()),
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
    let until = |matches: &dyn Fn(&Update) -> bool| -> Result<Update> {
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
    };
    until(&|e| matches!(e,Update::Project(p,true) if p.files==["hello.rs"]))?;
    tx.send(Command::Preview(root.clone(), "hello.rs".into(), false))?;
    until(&|e| matches!(e,Update::Preview(_,_,_,s) if s=="fn main() {}"))?;
    tx.send(Command::Configure("agy", Some(script.clone())))?;
    until(
        &|e| matches!(e, Update::Detected(found, paths) if found.contains(&"agy") && paths.get("agy")==Some(&script)),
    )?;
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
    tx.send(Command::Hook(ids[0], 0, Message::default()))?;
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
    let mut dimensions = std::collections::BTreeSet::new();
    while dimensions.len() < 2 {
        if let Update::Frame(id, f) = until(
            &|e| matches!(e,Update::Frame(id,f) if (*id==ids[0] && f.rows.len()==12)|| (*id==ids[1] && f.rows.len()==14)),
        )? {
            dimensions.insert((id, f.rows.len()));
        }
    }
    tx.send(Command::Visible(vec![]))?;
    for &id in &ids {
        tx.send(Command::Select(Some(id)))?;
        until(
            &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains("READY")),
        )?;
        tx.send(Command::Input(id, Input::Text(format!("世界-{id}\r"))))?;
        until(
            &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains(&format!("received [世界-{id}]"))),
        )?;
    }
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
    until(&|e| matches!(e,Update::Frame(n,f) if *n==id&&f.copy((0,0),(11,83)).contains("READY")))?;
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
    tx.send(Command::Configure("agy", None))?;
    until(
        &|e| matches!(e, Update::Detected(found, paths) if !found.contains(&"agy") && !paths.contains_key("agy")),
    )?;
    tx.send(Command::Check(None))?;
    until(&|e| matches!(e,Update::Guard(None,ports,false) if ports.is_empty()))?;
    tx.send(Command::Close(None))?;
    until(&|e| matches!(e, Update::Quit))?;
    let db = Store::open()?;
    assert_eq!(db.roots()?, vec![root]);
    let restored = db.sessions()?;
    assert_eq!(restored.len(), 11);
    assert_eq!(restored.last().unwrap().link, link);
    assert!(restored.iter().all(|s| s.pid.is_none()));
    Ok(())
}
