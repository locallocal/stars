//! Read-only sampling, opt-in for this app instance. Never ask for a
//! password, accept a new host key, or run a custom recipe in the background.
use super::{Config, Kind, Sample, command};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Read,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const LINUX: &str = r#"printf 'STARS_CPU '; head -n 1 /proc/stat; sleep 1; printf 'STARS_CPU '; head -n 1 /proc/stat; awk '/^MemTotal:/{t=$2} /^MemAvailable:/{a=$2} END{if(t>0 && a>0) print "STARS_MEM",t-a}' /proc/meminfo"#;

pub(super) fn bounded(mut command: Command) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().context("无法读取探测结果")?;
    let (send, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        let _ = send.send(stdout.take(32769).read_to_end(&mut output).map(|_| output));
    });
    let deadline = Instant::now() + Duration::from_secs(9);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "连接未就绪，请在终端完成登录并核对环境");
            break;
        }
        if Instant::now() >= deadline {
            #[cfg(unix)]
            if child.id() > 1 {
                // SAFETY: this child is the leader of its own group, created
                // above, and has not yet been reaped.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            bail!("采样超时，请检查连接")
        }
        thread::sleep(Duration::from_millis(75));
    }
    let bytes = rx
        .recv_timeout(Duration::from_millis(200))
        .context("采样未完成")??;
    ensure!(bytes.len() <= 32768, "采样结果过长");
    Ok(String::from_utf8(bytes)?)
}

fn sample_values(cpu: f32, memory_gb: f64) -> Result<Sample> {
    ensure!(
        (0.0..=1_000_000.).contains(&cpu) && (0.0..=1e9).contains(&memory_gb),
        "采样值无效"
    );
    Ok(Sample {
        cpu,
        memory_gb,
        time: chrono::Local::now().timestamp(),
    })
}
fn linux(raw: &str) -> Result<Sample> {
    let mut samples = Vec::new();
    let mut memory = None;
    for line in raw.lines() {
        if let Some(cpu) = line.strip_prefix("STARS_CPU cpu ") {
            let ticks: Vec<u64> = cpu
                .split_whitespace()
                .take(8)
                .map(str::parse)
                .collect::<Result<_, _>>()?;
            ensure!(ticks.len() >= 5, "CPU 数据不完整");
            let total = ticks
                .iter()
                .try_fold(0u64, |sum, &n| sum.checked_add(n))
                .context("CPU 采样无效")?;
            samples.push((total, ticks[3] + ticks[4]));
        } else if let Some(mem) = line.strip_prefix("STARS_MEM ") {
            memory = Some(mem.trim().parse::<f64>()? / 1_048_576.);
        }
    }
    ensure!(samples.len() == 2, "远端没有报告 Linux CPU 数据");
    let total = samples[1]
        .0
        .checked_sub(samples[0].0)
        .filter(|&n| n > 0)
        .context("CPU 采样缺失")?;
    let idle = samples[1]
        .1
        .checked_sub(samples[0].1)
        .filter(|&n| n <= total)
        .context("CPU 数据异常")?;
    sample_values(
        (total - idle) as f32 * 100. / total as f32,
        memory.context("远端未报告内存")?,
    )
}
fn docker(raw: &str) -> Result<Sample> {
    let mut cpu = 0.;
    let mut gb = 0.;
    let mut count = 0;
    for line in raw.lines().filter(|s| !s.trim().is_empty()) {
        let mut fields = line.split_whitespace();
        cpu += fields
            .next()
            .and_then(|s| s.strip_suffix('%'))
            .context("容器没有报告 CPU")?
            .parse::<f32>()?;
        let used = fields.next().context("容器没有报告内存")?;
        let n = used
            .find(|c: char| c.is_ascii_alphabetic())
            .context("内存单位无效")?;
        let factor = match &used[n..] {
            "B" => 1.,
            "KiB" => 1024.,
            "MiB" => 1024f64.powi(2),
            "GiB" => 1024f64.powi(3),
            "TiB" => 1024f64.powi(4),
            "kB" | "KB" => 1000.,
            "MB" => 1e6,
            "GB" => 1e9,
            "TB" => 1e12,
            _ => bail!("无法识别内存单位"),
        };
        gb += used[..n].parse::<f64>()? * factor / 1024f64.powi(3);
        count += 1;
    }
    ensure!(count > 0, "暂无活动容器");
    sample_values(cpu, gb)
}
pub(super) fn sample(cfg: &Config) -> Result<Sample> {
    match cfg.kind {
        Kind::Ssh | Kind::Starsd => {
            command::validate_ssh(cfg)?;
            let mut ssh = command::process("ssh")?;
            ssh.args(command::ssh_args(false, &cfg.target, LINUX));
            linux(&bounded(ssh)?)
        }
        Kind::Docker => {
            let mut ps = command::process("docker")?;
            ps.args([
                "ps",
                "--filter",
                &format!("label={}", command::docker_label(cfg)),
                "--format",
                "{{.ID}}",
            ]);
            let raw = bounded(ps)?;
            let ids: Vec<_> = raw
                .lines()
                .filter(|id| {
                    (12..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .take(64)
                .collect();
            ensure!(!ids.is_empty(), "暂无活动容器");
            let mut stats = command::process("docker")?;
            stats
                .args([
                    "stats",
                    "--no-stream",
                    "--format",
                    "{{.CPUPerc}} {{.MemUsage}}",
                ])
                .args(ids);
            docker(&bounded(stats)?)
        }
        Kind::Cloud => bail!("由云平台报告状态"),
    }
}

pub(super) fn discover(cfg: &Config) -> Result<Vec<&'static str>> {
    let script = command::discovery_script()?;
    let mut probe = match cfg.kind {
        Kind::Ssh | Kind::Starsd => {
            let mut ssh = command::process("ssh")?;
            ssh.args(command::ssh_args(
                false,
                &cfg.target,
                &format!("exec /bin/sh -c '{script}' stars-probe"),
            ));
            ssh
        }
        Kind::Docker => {
            let mut docker = command::process("docker")?;
            docker.args([
                "run",
                "--rm",
                "--pull=never",
                "--read-only",
                "--network=none",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges",
                "--user=65534:65534",
                "--pids-limit=32",
                "--memory=128m",
                "--cpus=1",
                "--entrypoint=/bin/sh",
                &cfg.target,
                "-c",
                &script,
                "stars-probe",
            ]);
            docker
        }
        Kind::Cloud => bail!("由云平台报告状态"),
    };
    probe.env("TERM", "dumb");
    let raw = bounded(probe)?;
    Ok(crate::agents::AGENTS
        .iter()
        .filter_map(|agent| {
            raw.lines()
                .any(|line| line.strip_prefix("STARS_TOOL ") == Some(agent.id))
                .then_some(agent.id)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn remote_detection_recognizes_aliases_without_running_them() -> Result<()> {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir()?;
        for name in ["qodercn", "kimi-code", "cursor-agent", "dsh", "codex"] {
            let bin = dir.path().join(name);
            fs::write(&bin, "#!/bin/sh\n# @deepseek-ai/dsh\n: > ran\n")?;
            fs::set_permissions(bin, fs::Permissions::from_mode(0o700))?;
        }
        let output = Command::new("/bin/sh")
            .current_dir(dir.path())
            .env_clear()
            .env("PATH", dir.path())
            .args(["-c", &command::discovery_script()?, "stars-probe"])
            .output()?;
        assert!(output.status.success());
        assert!(!dir.path().join("ran").exists());
        let text = String::from_utf8(output.stdout)?;
        for id in ["qoder", "kimi", "codex", "cursor-agent", "dsh"] {
            assert!(
                text.lines()
                    .any(|line| line.strip_prefix("STARS_TOOL ") == Some(id)),
                "{text}"
            );
        }
        Ok(())
    }

    #[test]
    fn parse_real_units_and_ignore_banners() -> Result<()> {
        let remote = linux(
            "Linux\nSTARS_CPU cpu  1 2 3 4 1 0 0 0\nSTARS_CPU cpu  3 4 5 8 1 0 0 0\nSTARS_MEM 2097152",
        )?;
        assert_eq!(remote.cpu, 60.);
        assert_eq!(remote.memory_gb, 2.);
        let c = docker("8.1% 512MiB / 4GiB\n5.9% 1GiB / 4GiB")?;
        assert_eq!((c.cpu, c.memory_gb), (14., 1.5));
        assert!(linux("STARS_CPU cpu  18446744073709551615 1 1 1 1").is_err());
        assert!(docker("NaN% 1234GiB").is_err());
        Ok(())
    }
}
