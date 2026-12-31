//! Run explicitly requested tests in a new process group with bounded output.
use super::Score;
use anyhow::{Context, Result, bail};
use regex::Regex;
use std::{
    io::Read,
    path::Path,
    process::{Child, Command as Process, Stdio},
    sync::{LazyLock, mpsc},
    thread,
    time::{Duration, Instant},
};

pub(super) fn score(ok: bool, output: &str) -> Score {
    static PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(\d+)\s+(passed|failed)\b").expect("valid test result pattern")
    });
    static SWIFT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"Executed (\d+) tests?, with (\d+) failures?")
            .expect("valid Swift summary pattern")
    });
    let (mut passed, mut failed) = (0usize, 0usize);
    for line in output.lines() {
        let line = line.trim_start();
        if line.starts_with("Test Suites")
            || line.starts_with("Test Files")
            || line.starts_with("Snapshots:")
        {
            continue;
        }
        if let Some(c) = SWIFT.captures(line) {
            let total = c[1].parse::<usize>().unwrap_or(0).min(10_000_000);
            failed = c[2].parse::<usize>().unwrap_or(0).min(total);
            passed = total.saturating_sub(failed);
        } else if line.starts_with("--- PASS:") {
            passed += 1;
        } else if line.starts_with("--- FAIL:") {
            failed += 1;
        } else {
            for cap in PAIR.captures_iter(line) {
                let n = cap[1].parse::<usize>().unwrap_or(0).min(10_000_000);
                if cap[2].eq_ignore_ascii_case("passed") {
                    passed += n;
                } else {
                    failed += n;
                }
            }
        }
    }
    let mut detail = if ok { "命令成功" } else { "命令失败" }.to_owned();
    if passed + failed == 0 {
        detail += " · 未识别用例数";
    }
    Score {
        passed,
        total: passed + failed,
        ok: ok && failed == 0,
        detail,
    }
}

// No shell expansion and no inferred repository commands. Tests only run
// after a dedicated user action, with each process rooted in its candidate.
fn command(dir: &Path, program: &str) -> Result<Process> {
    let parts: Vec<String> = if program.trim_start().starts_with('[') {
        serde_json::from_str(program).context("请提供有效的参数数组")?
    } else {
        program.split_whitespace().map(str::to_owned).collect()
    };
    let (exe, args) = parts.split_first().context("未填写测试命令")?;
    let mut cmd = Process::new(exe);
    crate::integrations::scrub(&mut cmd);
    if let Some(port) = crate::recipe::port(dir) {
        cmd.env("PORT", port.to_string());
    }
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("CI", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    Ok(cmd)
}

fn read_tail(mut stream: impl Read + Send + 'static, send: mpsc::Sender<String>) {
    thread::spawn(move || {
        let mut tail = Vec::new();
        let mut b = [0u8; 4096];
        while let Ok(n) = stream.read(&mut b) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&b[..n]);
            if tail.len() > 128 * 1024 {
                tail.drain(..64 * 1024);
            }
        }
        let _ = send.send(String::from_utf8_lossy(&tail).into_owned());
    });
}

fn wait_for_tests(child: &mut Child) -> Result<bool> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        if start.elapsed() > Duration::from_secs(180) {
            #[cfg(unix)]
            // SAFETY: this child owns a new process group started above.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            bail!("测试超过 180 秒");
        }
        thread::sleep(Duration::from_millis(60));
    }
}

pub(super) fn verify_tests(dir: &Path, program: &str) -> Result<Score> {
    let mut cmd = command(dir, program)?;
    let mut child = cmd.spawn().context("测试命令未启动")?;
    let (send, receive) = mpsc::channel();
    read_tail(
        child.stdout.take().context("测试标准输出不可用")?,
        send.clone(),
    );
    read_tail(child.stderr.take().context("测试错误输出不可用")?, send);
    let ok = wait_for_tests(&mut child)?;
    let first = receive
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    let second = receive
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok(score(ok, &format!("{first}\n{second}")))
}
