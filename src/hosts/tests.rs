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
fn target_is_bound_to_one_checkout_and_never_falls_back_after_removal() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let other = root.join("second");
    std::fs::create_dir(&other)?;
    let store = Store::memory()?;
    init(&store)?;
    store.visit(&root)?;
    store.visit(&other)?;
    let id = add(&store, draft(&root))?;
    assert!(add(&store, draft(&root)).is_err());
    let alt = add(&store, draft(&other))?;
    let session = store.create(&root, "codex", &Default::default())?;
    assert!(for_session(&store, session)?.is_none());
    assert!(remember(&store, session, alt).is_err());
    remember(&store, session, id)?;
    assert_eq!(for_session(&store, session)?.unwrap().id, id);
    assert_eq!(snapshot(&store)?.sessions[&session], Some(id));
    store
        .0
        .execute("DELETE FROM host_config WHERE id=?1", [id])?;
    assert!(for_session(&store, session).is_err());
    assert_eq!(snapshot(&store)?.sessions[&session], None);
    store.remove_project(&other)?;
    assert!(snapshot(&store)?.configs.is_empty());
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
    tx.send(Request::Add(draft(&root)))?;
    tx.send(Request::Refresh)?;
    tx.send(Request::Remove(1))?;
    drop(tx);
    serve(&db, rx, &out)?;
    assert!(matches!(ui.try_recv()?,Update::Hosts(Event::Snapshot(f)) if f.configs.is_empty()));
    assert!(matches!(ui.try_recv()?, Update::Hosts(Event::Added(1))));
    for _ in 0..2 {
        assert!(
            matches!(ui.try_recv()?,Update::Hosts(Event::Snapshot(f)) if f.configs[0].root==root)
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
