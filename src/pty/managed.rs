//! One-shot managed jobs never write to a terminal. This avoids sending
//! prompts to host-key, password, or interactive login screens.
use super::{Event, Pty, Transport, acp};
use crate::{hosts, redaction::redact};
use anyhow::{Context, Result, ensure};
use portable_pty::CommandBuilder;
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

const MAX_REPORT: u64 = 128 * 1024;

impl Pty {
    pub(crate) fn spawn_managed(
        config: &hosts::Config,
        agent: &str,
        prompt: String,
        emit: impl Fn(Event) + Send + Sync + 'static,
        report: impl FnOnce(String) + Send + 'static,
    ) -> Result<Self> {
        let (cmd, container) = hosts::build_job(config, agent)?;
        let mut pty = start(cmd, prompt, emit, report)?;
        pty.container = container;
        Ok(pty)
    }
}

fn start(
    cmd: CommandBuilder,
    prompt: String,
    emit: impl Fn(Event) + Send + Sync + 'static,
    report: impl FnOnce(String) + Send + 'static,
) -> Result<Pty> {
    let mut child = acp::piped(cmd)?.spawn()?;
    let mut stdin = child.stdin.take().context("Missing stdin")?;
    let stdout = child.stdout.take().context("Missing stdout")?;
    let stderr = child.stderr.take().context("Missing stderr")?;
    let exited = Arc::new(AtomicBool::new(false));
    let pty = Pty {
        transport: Transport::Managed,
        pid: child.id(),
        closing: false,
        exited: exited.clone(),
        container: None,
        #[cfg(windows)]
        killer: portable_pty::ChildKiller::clone_killer(&child),
    };
    let emit = Arc::new(emit);
    let diagnostics = emit.clone();
    thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        let mut reader = BufReader::new(stderr);
        let mut line = Vec::new();
        while let Ok(n) = (&mut reader).take(8192).read_until(b'\n', &mut line) {
            if n == 0 {
                break;
            }
            diagnostics(Event::Output(
                clean(&line).replace('\n', "\r\n").into_bytes(),
            ));
            line.clear();
        }
    });
    let writer = thread::spawn(move || stdin.write_all(prompt.as_bytes()));
    thread::spawn(move || {
        let result = (|| -> Result<String> {
            let mut bytes = Vec::new();
            stdout.take(MAX_REPORT + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 <= MAX_REPORT, "远程任务结果过长");
            let status = child.wait()?;
            exited.store(true, Ordering::Release);
            ensure!(
                status.success(),
                "远程任务失败，请检查目录、Agent 和远端登录"
            );
            writer
                .join()
                .map_err(|_| anyhow::anyhow!("无法投递任务"))??;
            let answer = clean(&bytes).trim().to_owned();
            ensure!(!answer.is_empty(), "远程任务未返回结果");
            Ok(answer)
        })();
        match result {
            Ok(answer) => {
                emit(Event::Output(answer.replace('\n', "\r\n").into_bytes()));
                report(answer);
                emit(Event::Exit(0));
            }
            Err(err) => {
                if !exited.load(Ordering::Acquire) {
                    let _ = child.kill();
                    let _ = child.wait();
                    exited.store(true, Ordering::Release);
                }
                let message = redact(&err.to_string());
                emit(Event::Output(format!("\r\n{message}\r\n").into_bytes()));
                emit(Event::Error(message));
                emit(Event::Exit(1));
            }
        }
    });
    Ok(pty)
}

fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    redact(
        &text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect::<String>(),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    fn example(script: &str) -> Result<(u32, Option<String>)> {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd.cwd(std::env::temp_dir());
        let (tx, rx) = mpsc::channel();
        let (report, answer) = mpsc::channel();
        let _worker = start(
            cmd,
            "Hello $HOME\nnext".into(),
            move |e| {
                if let Event::Exit(code) = e {
                    let _ = tx.send(code);
                }
            },
            move |msg| {
                let _ = report.send(msg);
            },
        )?;
        Ok((
            rx.recv_timeout(Duration::from_secs(4))?,
            answer.try_recv().ok(),
        ))
    }

    #[test]
    fn managed_prompt_is_literal_and_only_successful_stdout_reaches_the_bot() -> Result<()> {
        let success = example("echo Diagnostics >&2; cat")?;
        assert_eq!(success, (0, Some("Hello $HOME\nnext".into())));
        assert_eq!(example("cat; exit 2")?, (1, None));
        assert_eq!(example("cat >/dev/null")?, (1, None));
        Ok(())
    }
}
