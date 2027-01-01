//! In a fresh process so all effects are confined to a temporary Git repo,
//! one private data directory and a mock CLI with no provider access.
use super::*;
use crate::engine::Update;
use serde_json::Value;
use std::{os::unix::fs::PermissionsExt, process::Command as Child, thread, time::Instant};

fn call(args: &[&str]) -> Result<String> {
    if let Some(exe) = std::env::var_os("STARS_TEST_CLI") {
        let output = Child::new(exe).args(args).output()?;
        ensure!(
            output.status.success(),
            "CLI {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    } else {
        request(args.iter().map(|s| s.to_string()).collect())
    }
}
fn wait_for(args: &[&str], pred: impl Fn(&Value) -> bool) -> Result<Value> {
    let end = Instant::now() + Duration::from_secs(16);
    loop {
        let value: Value = serde_json::from_str(&call(args)?)?;
        if pred(&value) {
            return Ok(value);
        }
        ensure!(Instant::now() < end, "timed out: {value}");
        thread::sleep(Duration::from_millis(120));
    }
}
#[test]
fn desktop_ipc_runs_gate_bot_and_recipe() -> Result<()> {
    if std::env::var_os("STARS_RC_CHILD").is_none() {
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let root = base.join("repo");
        fs::create_dir(&root)?;
        let script = base.join("agent");
        fs::write(
            &script,
            r#"#!/bin/sh
set -eu
test -z "${STARS_GITHUB_TOKEN:-}"
test -n "$STARS_SESSION_ID"
test -n "$STARS_EVENT_SOCKET"
stty -icanon -echo min 1 time 0
read -r goal
test -n "$goal"
printf 'received\n'
if [ -n "${STARS_TEST_CLI:-}" ]; then
    "$STARS_TEST_CLI" worker heartbeat "65% ready"
    "$STARS_TEST_CLI" worker done "mock result"
else
    /usr/bin/python3 -c 'import os,socket; socket.socket(socket.AF_UNIX,socket.SOCK_DGRAM).sendto(b"{\"type\":\"worker_done\",\"text\":\"mock result\"}",os.environ["STARS_EVENT_SOCKET"])'
fi
read -r stop
"#,
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
            .local_addr()?
            .port();
        let mut cmd = Child::new(std::env::current_exe()?);
        cmd.current_dir(&root)
            .env("STARS_RC_CHILD", "1")
            .env("STARS_DATA_DIR", base.join("data"))
            .env("STARS_GITHUB_TOKEN", "fixture-only")
            .env("STARS_CODEX_LOG_DIR", base.join("unused"))
            .env("STARS_BIN_CODEX", script)
            .env_remove("STARS_CONTROL_SOCKET")
            .env_remove("STARS_SESSION_ID")
            .env("STARS_WEBHOOK_PORT", port.to_string())
            .env("STARS_WEBHOOK_TOKEN", "stars-webhook-test-fixture")
            .args([
                "--exact",
                "cli::tests::desktop_ipc_runs_gate_bot_and_recipe",
                "--nocapture",
            ]);
        let output = cmd.output()?;
        ensure!(output.status.success(), "{output:?}");
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=Stars Test",
            "-c",
            "user.email=test@invalid.example",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "test",
        ],
    ] {
        ensure!(
            crate::projects::git(&cwd).args(args).status()?.success(),
            "fixture git failed"
        );
    }
    let (tx, rx) = crate::engine::start(Some(cwd.clone()));
    let (ready, init) = mpsc::channel();
    let events = thread::spawn(move || {
        while let Ok(e) = rx.recv_blocking() {
            match e {
                Update::Project(_, true) => {
                    let _ = ready.send(());
                }
                Update::Error(e) => eprintln!("Engine error {e}"),
                Update::Sent(id, text) => eprintln!("sent #{id} {} bytes", text.len()),
                Update::Hook(id, msg) => eprintln!("hook #{id} {}", msg.title),
                Update::Exited(id, code) => eprintln!("exited #{id} {code}"),
                Update::Quit => break,
                _ => (),
            }
        }
    });
    init.recv_timeout(Duration::from_secs(10))?;
    assert!(listen(tx.clone()).is_err());
    assert!(call(&["status"])?.contains("0 running"));
    let recipe = "setup: [[/usr/bin/touch, prepared]]\n";
    fs::write(cwd.join("stars.yaml"), recipe)?;
    let config = |args: &[&str]| {
        crate::recipe::configure(
            &cwd,
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
    };
    let info = config(&["show"])?;
    let digest = info
        .split("SHA-256 ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    assert!(config(&["trust", "bad"]).is_err());
    config(&["trust", digest])?;
    let first = PathBuf::from(call(&["worktree", "create", "--name", "trusted"])?);
    assert!(first.starts_with(cwd.parent().unwrap().join("data/worktrees")));
    assert!(first.join("prepared").exists());
    fs::write(cwd.join("stars.yaml"), format!("# changed\n{recipe}"))?;
    let second = call(&["worktree", "create", "--name", "changed"])?;
    assert!(!PathBuf::from(second).join("prepared").exists());
    let plan = r#"[{"id":"build","agent":"codex","prompt":"check"},{"id":"verify","after":["build"],"gate":"approve second step","agent":"codex","prompt":"review"}]"#;
    let dispatch = call(&["run", "dispatch", "--json", plan])?;
    assert_eq!(serde_json::from_str::<Value>(&dispatch)?["run"], 1);
    let status = ["run", "status", "--run", "1"];
    let waiting = wait_for(&status, |v| v["tasks"][1]["stage"] == "gate")?;
    assert_eq!(waiting["tasks"][0]["stage"], "done");
    assert!(waiting["tasks"][1]["session"].is_null());
    call(&[
        "run",
        "gate",
        "--run",
        "1",
        "--task",
        "verify",
        "--decision",
        "approve",
    ])?;
    let done = wait_for(&status, |v| v["mode"] == "completed")?;
    assert_ne!(done["tasks"][0]["tree"], done["tasks"][1]["tree"]);
    call(&["bot", "create", "--name", "watch", "--agent", "codex"])?;
    call(&[
        "schedule",
        "add",
        "--bot",
        "watch",
        "--event",
        "webhook",
        "--prompt",
        "review local file",
    ])?;
    call(&["trigger", "webhook", "local fixture"])?;
    let jobs = wait_for(&["bot", "history"], |v| v[0]["state"] == "done")?;
    assert_eq!(jobs[0]["detail"], "mock result");
    assert!(call(&["status"])?.contains("3 running"));
    let port = std::env::var("STARS_WEBHOOK_PORT")?.parse::<u16>()?;
    let post = |token: &str| -> Result<String> {
        let mut conn = std::net::TcpStream::connect(("127.0.0.1", port))?;
        conn.set_read_timeout(Some(Duration::from_secs(4)))?;
        let body = r#"{"summary":"from loopback"}"#;
        write!(
            conn,
            "POST /webhook HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut response = String::new();
        conn.read_to_string(&mut response)?;
        Ok(response)
    };
    assert!(post("invalid")?.contains("400 Bad Request"));
    assert!(post("stars-webhook-test-fixture")?.contains("202 Accepted"));
    wait_for(&["bot", "history"], |v| {
        v[0]["state"] == "done" && v[0]["id"] == 2
    })?;
    assert!(call(&["status"])?.contains("4 running"));
    tx.send(Command::Close(None))?;
    events.join().unwrap();
    Ok(())
}
