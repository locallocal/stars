use super::*;
use crate::pty::{Event as Output, Pty};

fn draft(root: &Path) -> Draft {
    Draft {
        root: root.into(),
        name: "远端开发机".into(),
        kind: Kind::Ssh,
        target: "dev@workshop".into(),
        directory: "/srv/示例 project".into(),
        ..Default::default()
    }
}
#[test]
fn workspace_host_uses_distinct_checkouts_and_keeps_sessions_scoped() -> Result<()> {
    use crate::store::workspace::Action;
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let other = root.join("second");
    let foreign = root.join("foreign");
    std::fs::create_dir(&other)?;
    std::fs::create_dir(&foreign)?;
    let store = Store::memory()?;
    init(&store)?;
    let id = add(
        &store,
        store.current_workspace()?,
        Draft {
            directory: String::new(),
            ..draft(Path::new(""))
        },
    )?;
    assert!(snapshot(&store)?.configs[0].mappings.is_empty());
    store.visit(&root)?;
    store.visit(&other)?;
    assert!(add(&store, store.current_workspace()?, draft(&root)).is_err());
    bind(&store, id, draft(&root))?;
    assert!(for_project(&store, id, &other, false).is_err());
    let remote = "/srv/other";
    bind(
        &store,
        id,
        Draft {
            directory: remote.into(),
            ..draft(&other)
        },
    )?;
    assert_eq!(for_project(&store, id, &other, false)?.directory, remote);
    assert_eq!(
        for_project(&store, id, &root, false)?.directory,
        draft(&root).directory
    );
    assert_eq!(snapshot(&store)?.configs[0].mappings.len(), 2);
    let session = store.create(&root, "codex", &Default::default())?;
    assert!(for_session(&store, session)?.is_none());
    assert!(session_matches(&store, session, None)?);
    assert!(!session_matches(&store, session, Some(id))?);
    remember(&store, session, id)?;
    assert!(!session_matches(&store, session, None)?);
    assert_eq!(for_session(&store, session)?.unwrap().id, id);
    store.remove_project(&other)?;
    assert_eq!(snapshot(&store)?.configs[0].mappings.len(), 1);
    let previous = store.current_workspace()?;
    store.change_workspace(Action::Create("other".into(), Default::default()))?;
    store.visit(&foreign)?;
    assert!(snapshot(&store)?.configs.is_empty());
    assert!(
        add(
            &store,
            previous,
            Draft {
                directory: String::new(),
                ..draft(Path::new(""))
            }
        )
        .is_err()
    );
    assert!(snapshot(&store)?.sessions.is_empty());
    assert!(for_session(&store, session).is_err());
    assert!(session_matches(&store, session, Some(id))?);
    assert!(for_project(&store, id, &root, false).is_err());
    // A job from the hidden workspace can still make progress.
    assert_eq!(
        for_project(&store, id, &root, true)?.directory,
        draft(&root).directory
    );
    assert!(for_project(&store, id, &foreign, true).is_err());
    assert!(bind(&store, id, draft(&foreign)).is_err());
    let second_id = add(&store, store.current_workspace()?, draft(&foreign))?;
    let foreign_session = store.create(&foreign, "codex", &Default::default())?;
    assert!(remember(&store, foreign_session, id).is_err());
    store.change_workspace(Action::Switch(previous, Default::default()))?;
    assert!(for_project(&store, second_id, &root, false).is_err());
    assert_eq!(snapshot(&store)?.sessions[&session], Some(id));
    store
        .0
        .execute_batch("CREATE TABLE bot_config(host INTEGER,archived INTEGER)")?;
    store
        .0
        .execute("INSERT INTO bot_config VALUES(?1,0)", [id])?;
    assert!(remove(&store, second_id).is_err());
    assert!(remove(&store, id).is_err());
    assert_eq!(for_session(&store, session)?.unwrap().id, id);
    store.0.execute("UPDATE bot_config SET archived=1", [])?;
    remove(&store, id)?;
    assert!(for_session(&store, session).is_err());
    assert!(!session_matches(&store, session, None)?);
    assert!(!session_matches(&store, session, Some(id))?);
    assert_eq!(snapshot(&store)?.sessions[&session], None);
    Ok(())
}

#[test]
fn containers_are_reused_by_workspace_without_sharing_checkouts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let second = root.join("second");
    std::fs::create_dir(&second)?;
    let store = Store::memory()?;
    init(&store)?;
    let id = add(
        &store,
        store.current_workspace()?,
        Draft {
            kind: Kind::Docker,
            target: "dev:1".into(),
            name: "container".into(),
            ..Default::default()
        },
    )?;
    store.visit(&root)?;
    store.visit(&second)?;
    assert_eq!(for_project(&store, id, &root, false)?.root, root);
    store.remove_project(&root)?;
    let cfg = for_project(&store, id, &second, false)?;
    assert_eq!(cfg.root, second);
    assert!(cfg.managed());
    assert!(build_job(&cfg, "shell").is_err());
    assert!(build_job(&cfg, "codex; echo").is_err());
    Ok(())
}

#[test]
fn remote_syntax_rejects_flags_secrets_and_interpolated_commands() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let default = draft(temp.path());
    for target in [
        "-oProxyCommand=x",
        "user@-q",
        "user name",
        "x;id",
        "foo\nssh",
        "ssh://user:password@example",
        "u@@host",
        "redirection > file",
    ] {
        assert!(
            Config::prepare(Draft {
                target: target.into(),
                ..default.clone()
            })
            .is_err(),
            "{target}"
        );
    }
    for dir in [
        "~/project",
        "/a'/b",
        "/a/../b",
        "/srv/$HOME",
        "/tmp;a",
        "/tmp\nx",
        "/tmp/$(id)",
    ] {
        assert!(
            Config::prepare(Draft {
                directory: dir.into(),
                ..default.clone()
            })
            .is_err(),
            "{dir}"
        );
    }
    for key in ["", "--help", "contains spaces", "0", "build;run"] {
        assert!(
            Config::prepare(Draft {
                kind: Kind::Starsd,
                session: key.into(),
                ..default.clone()
            })
            .is_err()
        );
    }
    assert!(
        Config::prepare(Draft {
            name: "api_key=demo-secret-value".into(),
            ..default.clone()
        })
        .is_err()
    );
    let config = Config::prepare(default)?;
    assert!(command::build(&config, "shell;echo").is_err());
    Ok(())
}

#[test]
fn actor_saves_without_connecting_then_preserves_original_ui_binding() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let db = Store::memory()?;
    db.visit(&root)?;
    let (tx, rx) = mpsc::channel();
    let (out, ui) = async_channel::bounded(16);
    tx.send(Request::Add(db.current_workspace()?, draft(&root)))?;
    tx.send(Request::Refresh)?;
    tx.send(Request::Remove(1))?;
    drop(tx);
    serve(&db, rx, &out)?;
    assert!(matches!(ui.try_recv()?,Update::Hosts(Event::Snapshot(f)) if f.configs.is_empty()));
    assert!(matches!(ui.try_recv()?, Update::Hosts(Event::Added(1, 1))));
    for _ in 0..2 {
        assert!(
            matches!(ui.try_recv()?,Update::Hosts(Event::Snapshot(f)) if f.configs[0].mappings.contains_key(&root))
        );
    }
    assert!(matches!(
        ui.try_recv()?,
        Update::Hosts(Event::Watching(1, false))
    ));
    assert!(matches!(ui.try_recv()?,Update::Hosts(Event::Snapshot(f)) if f.configs.is_empty()));
    Ok(())
}

#[cfg(unix)]
#[test]
fn trusted_cloud_wrapper_runs_in_a_real_pty_without_a_real_account() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const MARKER: &str = "STARS_HOST_TEST_PROBE";
    if std::env::var_os(MARKER).is_none() {
        // Re-exec once with a private data directory and test-only secrets.
        let dir = tempfile::tempdir()?;
        let out = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "hosts::tests::trusted_cloud_wrapper_runs_in_a_real_pty_without_a_real_account",
                "--nocapture",
            ])
            .env("STARS_DATA_DIR", dir.path())
            .env(MARKER, "1")
            .env("STARS_EVENT_SOCKET", "no")
            .env("STARS_CONTROL_SOCKET", "no")
            .env("SSH_AUTH_SOCK", "no")
            .env("OPENAI_API_KEY", "no")
            .output()?;
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "{out:?}"
        );
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let root = base.join("project space");
    std::fs::create_dir(&root)?;
    let launcher = base.join("sandbox-runner");
    std::fs::write(
        &launcher,
        r#"#!/bin/sh
[ -t 0 ] && [ -z "$STARS_EVENT_SOCKET$STARS_CONTROL_SOCKET$SSH_AUTH_SOCK$OPENAI_API_KEY" ] || exit 5
[ "$#" = 2 ] && [ "$PWD" = "$HOME" ] || exit 6
printf 'START %s %s ' "$1" "$2"
stty size
read input
echo "DONE $input"
"#,
    )?;
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700))?;
    let mut cloud = Draft {
        kind: Kind::Cloud,
        root: root.clone(),
        name: "demo".into(),
        ..Default::default()
    };
    for args in [
        serde_json::json!(["/bin/sh", "-c", "{agent}"]),
        serde_json::json!([launcher, "--token", "sample", "{agent}"]),
        serde_json::json!([launcher, "--run={agent}"]),
        serde_json::json!([launcher, "{agent}", "; touch file"]),
    ] {
        cloud.target = args.to_string();
        assert!(Config::prepare(cloud.clone()).is_err());
    }
    cloud.target = serde_json::json!([launcher, "{root}", "{agent}"]).to_string();
    let cfg = Config::prepare(cloud)?;
    let (tx, rx) = mpsc::channel();
    let dimensions = crate::pty::size((109, 26), Default::default());
    let pty = Pty::spawn_host(&cfg, "codex", dimensions, move |ev| {
        let _ = tx.send(ev);
    })?;
    let mut text = String::new();
    let mut sent = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(4))? {
            Output::Output(bytes) => {
                text.push_str(&String::from_utf8_lossy(&bytes));
                if !sent && text.contains("26 109") {
                    assert!(text.contains(&format!("START {} codex", root.display())));
                    pty.write(b"manual\r")?;
                    sent = true;
                }
            }
            Output::Exit(0) => break,
            ev => bail!("unexpected event: {ev:?}"),
        }
    }
    assert!(text.contains("DONE manual"));
    std::fs::write(&launcher, "#!/bin/sh\nexit 9\n")?;
    assert!(command::build(&cfg, "codex").is_err());
    Ok(())
}
