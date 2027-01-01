use super::*;
use std::{collections::BTreeSet, process::Command};
use std::{net::TcpListener, sync::mpsc::Receiver, time::Instant};

const WAIT: Duration = Duration::from_secs(10);

fn test_session(script: &str, cwd: &Path) -> Result<(Pty, Receiver<Event>)> {
    let (tx, rx) = mpsc::channel();
    let mut cmd = CommandBuilder::new("/bin/sh");
    cmd.cwd(cwd);
    cmd.arg("-c");
    cmd.arg(script);
    cmd.arg("sh");
    cmd.arg(env::current_exe()?);
    cmd.arg(test_name(
        "port_guard_tracks_descendant_and_not_unrelated_listeners",
    ));
    let pty = Pty::start(cmd, size((80, 24), CellSize::default()), move |ev| {
        let _ = tx.send(ev);
    })?;
    Ok((pty, rx))
}

fn test_name(name: &str) -> String {
    format!("{}::{name}", module_path!().split_once("::").unwrap().1)
}

fn read_until(rx: &Receiver<Event>, needle: &[u8]) -> Result<Vec<u8>> {
    let deadline = Instant::now() + WAIT;
    let mut data = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))? {
            Event::Output(bytes) => data.extend_from_slice(&bytes),
            event => bail!("unexpected event {event:?}"),
        }
        if data.windows(needle.len()).any(|w| w == needle) {
            return Ok(data);
        }
    }
}

#[test]
fn only_acknowledge_complete_flushed_chat_packets() -> Result<()> {
    #[derive(Default)]
    struct Sink(Vec<u8>);
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let n = buf.len().min(2);
            self.0.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.0.ends_with(b"stop") {
                return Err(io::Error::other("flush failed"));
            }
            Ok(())
        }
    }
    let (tx, rx) = mpsc::channel();
    for (bytes, confirmation) in [
        ("key", None),
        ("encoded", Some("原始消息")),
        ("stop", Some("未送达")),
    ] {
        tx.send(InputPacket {
            bytes: bytes.as_bytes().to_vec(),
            confirmation: confirmation.map(str::to_owned),
        })
        .unwrap();
    }
    drop(tx);
    let (events, output) = mpsc::channel();
    let mut sink = Sink::default();
    write_input(&mut sink, rx, &AtomicBool::new(false), |e| {
        events.send(e).unwrap()
    });
    assert_eq!(sink.0, b"keyencodedstop");
    assert!(matches!(output.try_recv()?,Event::Delivered(t) if t=="原始消息"));
    assert!(matches!(output.try_recv()?,Event::Error(e) if e=="flush failed"));
    assert!(output.try_recv().is_err());
    Ok(())
}

#[test]
fn delivery_receipt_uses_original_text_on_real_pty() -> Result<()> {
    let (pty, rx) = test_session(
        "stty -echo; echo READY; read value; echo got:$value; read end",
        &env::temp_dir(),
    )?;
    read_until(&rx, b"READY")?;
    pty.deliver(b"sent value\r".to_vec(), "sent\nvalue".into())?;
    let mut delivered = false;
    let mut output = Vec::new();
    while !delivered || !String::from_utf8_lossy(&output).contains("got:sent value") {
        match rx.recv_timeout(WAIT)? {
            Event::Output(b) => output.extend(b),
            Event::Delivered(text) => {
                assert_eq!(text, "sent\nvalue");
                delivered = true;
            }
            other => bail!("unexpected event {other:?}"),
        }
    }
    pty.write(b"end\r")?;
    assert!(matches!(rx.recv_timeout(WAIT)?, Event::Exit(0)));
    Ok(())
}

#[test]
#[ignore = "Opt in to running the installed Codex CLI with --version only"]
fn local_codex_version_in_terminal() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = SearchPath::new()
        .resolve("codex", None)
        .context("Codex is not installed")?;
    let mut cmd = CommandBuilder::new(path);
    cmd.cwd(temp.path());
    cmd.env("CODEX_HOME", temp.path());
    cmd.env("TERM", "xterm-256color");
    cmd.arg("--version");
    let mut vt = crate::vt::Vt::new(100, 12, &Default::default(), CellSize::default())?;
    let (tx, rx) = mpsc::channel();
    let pty = Pty::start(cmd, size((100, 12), CellSize::default()), move |event| {
        let _ = tx.send(event);
    })?;
    let deadline = Instant::now() + WAIT;
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))? {
            Event::Output(bytes) => {
                let reply = vt.feed(&bytes);
                if !reply.is_empty() {
                    pty.write(&reply)?;
                }
            }
            Event::Exit(0) => break,
            other => bail!("Codex version query failed: {other:?}"),
        }
    }
    let rendered = vt.frame()?.copy((0, 0), (11, 99));
    let version = rendered
        .lines()
        .find(|line| line.starts_with("codex-cli "))
        .context("Codex version was not rendered in the viewport")?;
    println!("{version}");
    Ok(())
}

#[test]
fn five_live_ptys_preserve_bytes_dimensions_cwd_and_exit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut sessions = Vec::new();
    for i in 0..5 {
        let cwd = dir.path().join(format!("project {i}"));
        std::fs::create_dir(&cwd)?;
        let session = test_session(
            r#"stty -echo; echo READY; read value; printf '\377%s\n' "$value"; pwd; stty size; exit "$value""#,
            &cwd,
        )?;
        read_until(&session.1, b"READY")?;
        sessions.push(session);
    }
    assert_eq!(
        sessions
            .iter()
            .map(|s| s.0.pid())
            .collect::<BTreeSet<_>>()
            .len(),
        5
    );
    for (i, (pty, _)) in sessions.iter().enumerate() {
        let cols = 105 + i as u16;
        let cell = CellSize {
            width: 11,
            height: 27,
        };
        pty.resize(size((cols, 31), cell))?;
        let physical = pty.master().unwrap().get_size()?;
        assert_eq!(
            (physical.pixel_width, physical.pixel_height),
            (cols * 11, 31 * 27)
        );
        pty.write(format!("{i}\r").as_bytes())?;
    }
    for (i, (_, rx)) in sessions.into_iter().enumerate() {
        let out = read_until(&rx, format!("31 {}", 105 + i).as_bytes())?;
        assert!(out.windows(2).any(|w| w == [255, b'0' + i as u8]));
        assert!(String::from_utf8_lossy(&out).contains(&format!("project {i}")));
        assert!(matches!(rx.recv_timeout(WAIT)?, Event::Exit(code) if code == i as u32));
    }
    Ok(())
}

#[test]
fn force_close_is_idempotent_and_reaps_child() -> Result<()> {
    let (mut pty, rx) = test_session("echo READY; read value", &env::temp_dir())?;
    read_until(&rx, b"READY")?;
    pty.kill()?;
    while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(_)) {}
    pty.kill()?;
    // SAFETY: check only our own test child, without sending a signal.
    assert_eq!(
        unsafe { libc::waitpid(pty.pid() as _, std::ptr::null_mut(), libc::WNOHANG) },
        -1
    );
    assert_eq!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::ECHILD)
    );
    Ok(())
}

#[test]
fn isolated_profiles_have_distinct_homes_and_no_inherited_keys() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for n in ["work", "personal"] {
        let home = temp.path().canonicalize()?.join(n);
        std::fs::create_dir(&home)?;
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.env("OPENAI_API_KEY", "test-marker");
        cmd.env("SSH_AUTH_SOCK", "test-agent");
        isolate(&mut cmd, &home)?;
        assert_eq!(cmd.get_env("HOME"), Some(home.as_os_str()));
        assert_eq!(
            cmd.get_env("CODEX_HOME"),
            Some(home.join(".codex").as_os_str())
        );
        assert!(cmd.get_env("OPENAI_API_KEY").is_none());
        assert!(cmd.get_env("SSH_AUTH_SOCK").is_none());
    }
    Ok(())
}

#[test]
fn interactive_launchers_forward_the_selected_working_directory() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // The Harness uses framed stdio and has its own transport test.
    let agents = crate::agents::AGENTS
        .iter()
        .filter(|preset| preset.id != "dsh");
    let command = |preset: &crate::agents::Preset| {
        if preset.id == "cursor-agent" {
            preset.id
        } else {
            *preset.commands().last().unwrap()
        }
    };
    // Resolve and run only local fixtures. Isolate PATH from the other tests
    // and the user's real CLIs without mutating the process environment.
    if let Some(root) = env::var_os("STARS_PTY_PRESET_PROBE") {
        let root = std::path::PathBuf::from(root);
        for preset in agents {
            let id = preset.id;
            // Exercise the secondary names while keeping the stable preset IDs.
            let fixture = root.join(command(preset));
            assert_eq!(SearchPath::new().resolve(id, None).as_ref(), Some(&fixture));
            let (tx, rx) = mpsc::channel();
            let _pty = Pty::spawn(
                Launcher {
                    bot: None,
                    id,
                    configured: None,
                    args: &[],
                },
                &root,
                None,
                None,
                size((80, 24), CellSize::default()),
                move |ev| {
                    let _ = tx.send(ev);
                },
            )?;
            let output = read_until(&rx, b"!")?;
            let expected = format!("{};0;xterm-256color;{}!", fixture.display(), root.display());
            assert!(String::from_utf8_lossy(&output).contains(&expected));
            while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(0)) {}
        }
    } else {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("test project");
        std::fs::create_dir(&root)?;
        let mut cmd = Command::new(env::current_exe()?);
        for preset in agents {
            let path = root.join(command(preset));
            std::fs::write(
                &path,
                "#!/bin/sh\nprintf '%s;%s;%s;%s!\\n' \"$0\" \"$#\" \"$TERM\" \"$PWD\"\n",
            )?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
            cmd.env_remove(crate::agents::bin_var(preset.id));
        }
        let output = cmd
            .env("STARS_PTY_PRESET_PROBE", &root)
            .env("PATH", &root)
            .args([
                "--exact",
                &test_name("interactive_launchers_forward_the_selected_working_directory"),
            ])
            .output()?;
        assert!(output.status.success(), "{output:?}");
    }
    Ok(())
}

#[test]
fn port_guard_tracks_descendant_and_not_unrelated_listeners() -> Result<()> {
    // Use a nested test process as the listener, not an external runtime.
    if env::var_os("STARS_PTY_LOOPBACK_PROBE").is_some() {
        let server = TcpListener::bind("127.0.0.1:0")?;
        println!("PORT={}!", server.local_addr()?.port());
        io::stdout().flush()?;
        io::stdin().read_line(&mut String::new())?;
        return Ok(());
    }
    let _unrelated = TcpListener::bind("127.0.0.1:0")?;
    let (mut pty, rx) = test_session(
        r#"STARS_PTY_LOOPBACK_PROBE=1 "$1" --exact "$2" --nocapture; read value"#,
        &env::temp_dir(),
    )?;
    let output = read_until(&rx, b"!")?;
    let output = String::from_utf8_lossy(&output);
    let port: u16 = output
        .split_once("PORT=")
        .context("test listener did not start")?
        .1
        .split_once('!')
        .context("test listener did not report port")?
        .0
        .parse()?;
    assert_eq!(pty.ports()?, vec![port]);
    pty.kill()?;
    while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(_)) {}
    assert!(pty.ports()?.is_empty());
    // Waitpid only waits for the shell. Its child can still be releasing
    // the socket when macOS reports the exit of the session leader.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e).context("listener still bound after closing its PTY"),
        }
    }
}
