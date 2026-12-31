//! The manifest names an adapter, never a program or an argument. Keep the
//! displayed and executed argv together and never inject text into a PTY.
use super::Permission;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    GitHistory,
    GitStats,
    RustSources,
    SwiftSources,
    PythonSources,
    TypeScriptSources,
    Notify,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub dir: PathBuf,
    executable: PathBuf,
    args: Vec<String>,
    tool: Tool,
}
const TRUSTED_PATH: &str = "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin";

impl Tool {
    pub fn permissions(self) -> Vec<Permission> {
        if self == Self::Notify {
            vec![Permission::Notify]
        } else {
            vec![Permission::Read, Permission::Execute]
        }
    }
    pub fn plan(self, root: Option<&Path>) -> Result<Invocation> {
        let (exe, args) = match self {
            Self::GitHistory | Self::GitStats => {
                let mut v = vec![
                    "--no-pager",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "log.showSignature=false",
                ];
                if self == Self::GitHistory {
                    v.extend([
                        "log",
                        "-10",
                        "--no-color",
                        "--format=%h %as %s",
                        "HEAD",
                        "--",
                    ]);
                } else {
                    v.extend([
                        "diff",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--shortstat",
                        "HEAD",
                        "--",
                    ]);
                }
                ("git", v)
            }
            Self::Notify => {
                ensure!(cfg!(target_os = "macos"), "此通知适配器需要 macOS");
                (
                    "osascript",
                    vec!["-e", r#"display notification "Signal" with title "Stars""#],
                )
            }
            tool => {
                let language = match tool {
                    Self::RustSources => "rust",
                    Self::SwiftSources => "swift",
                    Self::PythonSources => "py",
                    Self::TypeScriptSources => "ts",
                    _ => unreachable!(),
                };
                (
                    "rg",
                    vec![
                        "--no-config",
                        "--files",
                        "--color",
                        "never",
                        "--type",
                        language,
                        "--",
                        ".",
                    ],
                )
            }
        };
        let dir = if self == Self::Notify {
            PathBuf::from("/")
        } else {
            let path = root.context("请先打开项目")?;
            ensure!(
                path.is_absolute() && path.canonicalize()? == path && path.is_dir(),
                "项目目录已变化"
            );
            if matches!(self, Self::GitHistory | Self::GitStats) {
                let meta = path
                    .join(".git")
                    .symlink_metadata()
                    .context("需要 Git 项目")?;
                ensure!(meta.is_file() || meta.is_dir(), "不支持重定向的 .git 路径");
            }
            path.into()
        };
        let binary = TRUSTED_PATH
            .split(':')
            .map(|bin| Path::new(bin).join(exe))
            .find(|p| p.is_file())
            .with_context(|| format!("未找到 {exe}"))?;
        let executable = binary.canonicalize()?;
        ensure!(
            (self == Self::Notify || !executable.starts_with(&dir))
                && [
                    "/bin",
                    "/usr/bin",
                    "/usr/local",
                    "/opt/homebrew",
                    "/Applications/Xcode.app"
                ]
                .iter()
                .any(|p| executable.starts_with(p)),
            "工具路径不受信任"
        );
        Ok(Invocation {
            dir,
            executable,
            args: args.into_iter().map(String::from).collect(),
            tool: self,
        })
    }
}

impl Invocation {
    pub fn display(&self) -> String {
        let args = std::iter::once(self.executable.to_string_lossy().to_string())
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>();
        format!(
            "{}\n{}",
            self.dir.display(),
            serde_json::to_string_pretty(&args).unwrap()
        )
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.executable);
        cmd.env_clear()
            .env("PATH", TRUSTED_PATH)
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .current_dir(&self.dir)
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::integrations::scrub(&mut cmd);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        cmd
    }
    pub fn execute(self) -> Result<String> {
        ensure!(
            self.tool.plan(Some(&self.dir))? == self,
            "命令或目录已变化，请重新确认"
        );
        let mut child = self.command().spawn()?;
        fn capture(stream: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
            thread::spawn(move || {
                let mut out = Vec::new();
                let _ = stream.take(64 * 1024).read_to_end(&mut out);
                out
            })
        }
        let result = capture(child.stdout.take().unwrap());
        let errors = capture(child.stderr.take().unwrap());
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(15) {
                #[cfg(unix)]
                // SAFETY: a new process group was created for this tool above.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                bail!("命令超过 15 秒");
            }
            thread::sleep(Duration::from_millis(30));
        };
        let stdout = result.join().unwrap_or_default();
        let stderr = errors.join().unwrap_or_default();
        let text = if status.success() { stdout } else { stderr };
        let text = crate::telemetry::redact(&String::from_utf8_lossy(&text));
        let filtered = text
            .lines()
            .take(200)
            .map(|s| {
                s.chars()
                    .filter(|c| !c.is_control())
                    .take(300)
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        ensure!(status.success(), "工具退出 {status} · {filtered}");
        Ok(if filtered.trim().is_empty() {
            "✓".to_owned()
        } else {
            filtered
        })
    }
}
