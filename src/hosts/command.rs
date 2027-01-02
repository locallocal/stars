//! Arguments cross the local PTY as argv. OpenSSH serializes the remote
//! command through a login shell, so its grammar is fixed and data constrained.
use super::*;
use crate::agents::{AGENTS, executable, is_program};
use portable_pty::CommandBuilder;
use sha2::{Digest, Sha256};
use std::{env, io::Read, process::Command};
use tempfile::TempDir;

pub fn validate_ssh(cfg: &Config) -> Result<()> {
    let target = &cfg.target;
    let valid_part = |s: &str| {
        !s.is_empty()
            && !s.starts_with(['-', '.'])
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    let (user, host) = target
        .split_once('@')
        .map_or((None, target.as_str()), |(u, h)| (Some(u), h));
    ensure!(
        target.len() <= 255
            && user.is_none_or(valid_part)
            && (valid_part(host) || host.parse::<std::net::Ipv6Addr>().is_ok()),
        "请填写 SSH 别名、主机名或 user@host。端口请写在 SSH 配置中"
    );
    if cfg.root.as_os_str().is_empty() && cfg.session.is_empty() && cfg.directory.is_empty() {
        return Ok(());
    }
    if cfg.kind == Kind::Starsd {
        let key = &cfg.session;
        ensure!(
            !key.is_empty()
                && key.len() <= 64
                && !key.starts_with('-')
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
            "请填写 1–64 位会话名（英文字母、数字、-、_）或远端会话编号"
        );
        if key.bytes().all(|c| c.is_ascii_digit()) {
            ensure!(
                key.parse::<i64>().is_ok_and(|n| n > 0),
                "请输入正整数会话编号"
            );
            return Ok(());
        }
    }
    let dir = &cfg.directory;
    ensure!(
        dir.starts_with('/')
            && dir.len() <= 1024
            && dir
                .chars()
                .all(|c| c.is_alphanumeric() || "/_-. +".contains(c))
            && !dir.split('/').any(|part| part == ".."),
        "远端目录需为绝对路径，支持汉字、空格、数字、字母及 / _ - . +"
    );
    Ok(())
}

pub fn validate_image(image: &str) -> Result<()> {
    ensure!(
        !image.is_empty()
            && image.len() <= 255
            && image.as_bytes()[0].is_ascii_alphanumeric()
            && image
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-/:@".contains(&c))
            && !image.contains("//")
            && !image.contains(".."),
        "请输入本机已有的 Docker 镜像名，可含标签或摘要"
    );
    if let Some((_, digest)) = image.split_once('@') {
        ensure!(
            digest
                .strip_prefix("sha256:")
                .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
            "镜像摘要需为 sha256 加 64 位十六进制值"
        );
    }
    Ok(())
}

/// Cloud providers can supply their own native, interactive runner. Only a
/// dedicated, external program is trusted. Never execute arbitrary shell text.
pub fn recipe(cfg: &Config) -> Result<Vec<String>> {
    let args: Vec<String> = serde_json::from_str(&cfg.target)
        .context("云沙箱启动配置需要 JSON 字符串数组，第一项为启动器绝对路径")?;
    ensure!(
        (2..=32).contains(&args.len()),
        "云沙箱启动配置应含启动程序和 1–31 项参数"
    );
    let bin = Path::new(&args[0]);
    ensure!(
        bin.is_absolute() && !unsafe_text(&args[0]),
        "请选择本机启动器的绝对路径"
    );
    let real = bin.canonicalize().context("云启动器不存在")?;
    ensure!(
        executable(&real)
            && (cfg.root.as_os_str().is_empty()
                || (!real.starts_with(&cfg.root) && !bin.starts_with(&cfg.root))),
        "请使用项目外已安装的可信云启动器"
    );
    let filename = real
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    ensure!(
        !matches!(
            filename.as_str(),
            "sh" | "zsh"
                | "bash"
                | "dash"
                | "fish"
                | "env"
                | "perl"
                | "python"
                | "python3"
                | "osascript"
                | "node"
                | "cmd"
                | "powershell"
                | "pwsh"
        ),
        "请使用独立云启动器，不能直接指定脚本解释器"
    );
    ensure!(
        args.iter()
            .skip(1)
            .filter(|s| s.as_str() == "{agent}")
            .count()
            == 1,
        "请独立传入一个 {agent} 参数",
        agent = "{agent}"
    );
    for a in &args[1..] {
        if a == "{root}" || a == "{agent}" {
            continue;
        }
        let lc = a.to_ascii_lowercase();
        ensure!(
            !a.is_empty()
                && a.len() <= 1024
                && !unsafe_text(a)
                && a.chars()
                    .all(|c| c.is_alphanumeric() || "@_+ .-/:=".contains(c))
                && !matches!(lc.as_str(), "-c" | "--command" | "--eval")
                && ![
                    "password",
                    "token",
                    "secret",
                    "api-key",
                    "api_key",
                    "credential",
                    "apikey",
                    "authorization"
                ]
                .iter()
                .any(|key| lc.contains(key)),
            "云沙箱启动配置仅支持普通参数。不要在参数中传递凭据、脚本或 shell 表达式"
        );
    }
    Ok(args)
}

pub fn fingerprint(cfg: &Config) -> Result<String> {
    let path = PathBuf::from(&recipe(cfg)?[0]).canonicalize()?;
    let mut file = std::fs::File::open(&path)?;
    ensure!(
        file.metadata()?.len() <= 32 * 1024 * 1024,
        "云启动器超过 32 MiB，请使用轻量包装程序"
    );
    let mut sha = Sha256::new();
    sha.update(path.as_os_str().as_encoded_bytes());
    let mut chunk = [0u8; 65536];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        sha.update(&chunk[..n]);
    }
    Ok(format!("{:x}", sha.finalize()))
}

// Resolve aliases on the target's PATH. Once an executable is found its exit
// status belongs to the session, even if it fails. If nothing matches, let the
// shell report the missing primary command as usual.
const SELECT_AGENT: &str = concat!(
    r#"for bin in "$@"; do "#,
    r#"resolved=$(command -v "$bin" 2>/dev/null) && "#,
    r#"[ -f "$resolved" ] && [ -x "$resolved" ] && exec "$resolved"; "#,
    r#"done; exec "$1""#,
);

// The same fixed selector runs over SSH and in Docker. Reject unrelated
// agent and dsh commands. No candidate is executed to identify its product.
const SELECT_BRANDED: &str = r##"run_agent() {
    if [ "$0" = "stars-probe" ]; then exit 0; fi
    exec "$@"
}
for bin in "$@"; do
    path=$(command -v "$bin") || continue
    case "$path" in /*) ;; *) continue ;; esac
    [ -f "$path" ] && [ -x "$path" ] || continue
    target=$(command -p readlink -f "$path" 2>/dev/null || command -p readlink "$path" 2>/dev/null || printf %s "$path")
    case "$target" in cursor|*/cursor|*/Contents/MacOS/*) continue ;; esac
    case "$bin:$target" in
        cursor-agent:*|agent:cursor-agent|agent:*/cursor-agent) run_agent "$path" ;;
        dsh:*/@deepseek-ai/dsh/lib/bin.js|dsh:*/DeepSeek\ Harness.app/Contents/Resources/runtime/cli/bin/dsh)
            run_agent "$path" --profile acp ;;
        dsh:*)
            if [ "$(command -p head -c 2 "$path")" = "#!" ] &&
                command -p head -c 8192 "$path" | command -p grep -Eq "@deepseek-ai/dsh|DeepSeek Harness"; then
                run_agent "$path" --profile acp
            fi ;;
    esac
done
echo "No matching CLI found for $1" >&2
exit 127"##;

fn selector(agent: &str, names: &[&str]) -> Option<&'static str> {
    match agent {
        "cursor-agent" | "dsh" => Some(SELECT_BRANDED),
        _ if names.len() > 1 => Some(SELECT_AGENT),
        _ => None,
    }
}

fn target_commands(agent: &str) -> Result<&'static [&'static str]> {
    if agent == "shell" {
        return Ok(&["/bin/sh"]);
    }
    let names = AGENTS
        .iter()
        .find(|p| p.id == agent)
        .context("未知的终端程序")?
        .commands();
    // OpenSSH serializes argv via the remote login shell. Keep all command
    // names literal and exclude paths, flags and expansion characters.
    ensure!(
        !names.is_empty()
            && names.iter().all(|name| !name.is_empty()
                && !name.starts_with('-')
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))),
        "未知的终端程序"
    );
    Ok(names)
}

/// The command grammar and executable candidates are all built-in.
pub(super) fn discovery_script() -> Result<String> {
    use std::fmt::Write;
    let mut script = String::from("set -f\n");
    for preset in AGENTS {
        let id = preset.id;
        let names = target_commands(id)?.join(" ");
        if matches!(id, "cursor-agent" | "dsh") {
            writeln!(
                &mut script,
                "(set -- {names}; {SELECT_BRANDED}) 2>/dev/null && echo STARS_TOOL {id}"
            )?;
        } else {
            writeln!(
                &mut script,
                r#"for bin in {names}; do
                path=$(command -v "$bin" 2>/dev/null) || continue
                [ -f "$path" ] && [ -x "$path" ] && echo STARS_TOOL {id} && break
            done"#
            )?;
        }
    }
    script.push_str("exit 0");
    ensure!(!script.contains('\''), "无效的检测脚本");
    Ok(script)
}

fn remote_command(cfg: &Config, agent: &str) -> Result<String> {
    validate_ssh(cfg)?;
    ensure!(is_program(agent), "未知的终端程序");
    if cfg.kind == Kind::Starsd {
        return Ok(if cfg.session.bytes().all(|b| b.is_ascii_digit()) {
            format!("exec stars attach {}", cfg.session)
        } else {
            format!(
                "exec stars attach --new {agent} --cwd '{}' --name '{}'",
                cfg.directory, cfg.session
            )
        });
    }
    let names = target_commands(agent)?;
    if let Some(script) = selector(agent, names) {
        return Ok(format!(
            "cd '{}' && exec /bin/sh -c '{script}' stars {}",
            cfg.directory,
            names.join(" ")
        ));
    }
    let exe = if agent == "shell" {
        r#""$SHELL" -l"#
    } else {
        names[0]
    };
    Ok(format!("cd '{}' && exec {exe}", cfg.directory))
}

pub(super) fn program(tool: &str) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(unix)]
    match tool {
        "ssh" => candidates.push(PathBuf::from("/usr/bin/ssh")),
        "docker" => {
            candidates.extend(
                [
                    "/Applications/Docker.app/Contents/Resources/bin/docker",
                    "/opt/homebrew/bin/docker",
                    "/usr/local/bin/docker",
                    "/usr/bin/docker",
                ]
                .map(PathBuf::from),
            );
            if let Some(home) = env::home_dir() {
                candidates.push(home.join(".docker/bin/docker"))
            }
        }
        _ => bail!("未知的运行程序"),
    }
    #[cfg(windows)]
    match tool {
        "ssh" => candidates.push(PathBuf::from(r"C:\Windows\System32\OpenSSH\ssh.exe")),
        "docker" => candidates.push(PathBuf::from(
            r"C:\Program Files\Docker\Docker\resources\bin\docker.exe",
        )),
        _ => bail!("未知的运行程序"),
    }
    candidates
        .into_iter()
        .find(|p| executable(p))
        .with_context(|| format!("未找到 {tool}，请先安装原生客户端"))
}

fn variables(ssh: bool, home: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
    let mut vars = Vec::new();
    for key in [
        "USER",
        "LOGNAME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "SystemRoot",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            vars.push((key, v))
        }
    }
    if ssh && let Some(socket) = env::var_os("SSH_AUTH_SOCK") {
        vars.push(("SSH_AUTH_SOCK", socket));
    }
    #[cfg(unix)]
    vars.push((
        "PATH",
        "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin".into(),
    ));
    #[cfg(windows)]
    if let Some(path) = env::var_os("PATH") {
        vars.push(("PATH", path))
    }
    vars.extend([
        ("HOME", home.as_os_str().to_owned()),
        ("USERPROFILE", home.as_os_str().to_owned()),
        ("SSH_ASKPASS_REQUIRE", "never".into()),
        ("TERM", "xterm-256color".into()),
        ("COLORTERM", "truecolor".into()),
        ("TERM_PROGRAM", "Stars".into()),
    ]);
    vars
}

pub(super) fn ssh_args(interactive: bool, target: &str, cmd: &str) -> Vec<String> {
    let mut args = vec![
        if interactive { "-tt" } else { "-T" },
        "-a",
        "-x",
        "-oClearAllForwardings=yes",
        "-oPermitLocalCommand=no",
        "-oRemoteCommand=none",
        "-oControlPath=none",
        "-oControlMaster=no",
        "-oEscapeChar=none",
        "-oServerAliveInterval=20",
        "-oServerAliveCountMax=3",
    ];
    if interactive {
        args.push("-oStrictHostKeyChecking=ask");
    } else {
        args.extend([
            "-oStrictHostKeyChecking=yes",
            "-oBatchMode=yes",
            "-oConnectTimeout=5",
            "-oUpdateHostKeys=no",
        ]);
    }
    args.extend(["--", target, cmd]);
    args.into_iter().map(str::to_owned).collect()
}

fn docker_endpoint() -> String {
    #[cfg(unix)]
    {
        if let Some(home) = env::home_dir() {
            for socket in [
                home.join(".docker/run/docker.sock"),
                home.join(".docker/desktop/docker.sock"),
            ] {
                if socket.exists() {
                    return format!("unix://{}", socket.display());
                }
            }
        }
        "unix:///var/run/docker.sock".into()
    }
    #[cfg(windows)]
    {
        "npipe:////./pipe/docker_engine".into()
    }
}
pub(super) fn docker_label(cfg: &Config) -> String {
    format!("dev.stars.host={}-{}", std::process::id(), cfg.id)
}

fn docker_args(cfg: &Config, agent: &str, tmp: &Path) -> Result<Vec<String>> {
    validate_image(&cfg.target)?;
    let root = cfg.root.to_str().context("工作目录必须为 UTF-8")?;
    ensure!(
        !root.contains([',', '"'])
            && cfg.root.parent().is_some()
            && env::home_dir().as_deref() != Some(&cfg.root),
        "请使用单独项目目录，不能挂载整个主目录或磁盘"
    );
    let mount = format!("type=bind,src={root},dst=/source,readonly,bind-recursive=disabled");
    let cidfile = tmp.join("container-id");
    let network = if cfg.network { "bridge" } else { "none" };
    let names = target_commands(agent)?;
    // Keep agent names in separate argv slots. No name or path is part of
    // the in-container shell script, and private writes disappear with tmpfs.
    let bootstrap =
        r#"mkdir -p "$HOME" && cp -R /source/. /workspace/ && cd /workspace && exec "$@""#;
    #[cfg(unix)]
    let user = {
        // SAFETY: identity queries take no arguments and have no side effects.
        let (u, g) = unsafe { (libc::geteuid(), libc::getegid()) };
        if u == 0 {
            "65534:65534".to_string()
        } else {
            format!("{u}:{g}")
        }
    };
    #[cfg(windows)]
    let user = "65534:65534".to_string();
    let args = [
        "--host",
        &docker_endpoint(),
        "run",
        "--rm",
        "--init",
        if agent == "dsh" { "-i" } else { "-it" },
        "--pull=never",
        "--cidfile",
        cidfile.to_str().context("临时路径无效")?,
        "--label",
        &docker_label(cfg),
        "--network",
        network,
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--read-only",
        "--pids-limit",
        "512",
        "--user",
        &user,
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,exec,size=512m,mode=1777",
        "--tmpfs",
        "/workspace:rw,nosuid,nodev,exec,size=4g,mode=1777",
        "--mount",
        &mount,
        "--env",
        "HOME=/tmp/stars",
        "--env",
        "TERM=xterm-256color",
        "--entrypoint",
        "/bin/sh",
        &cfg.target,
        "-ec",
        bootstrap,
        "stars",
    ];
    let mut args: Vec<_> = args.into_iter().map(str::to_owned).collect();
    if let Some(script) = selector(agent, names) {
        args.extend(["/bin/sh", "-c", script, "stars"].map(str::to_owned));
    }
    args.extend(names.iter().copied().map(str::to_owned));
    Ok(args)
}

pub(super) fn process(tool: &str) -> Result<Command> {
    let mut cmd = Command::new(program(tool)?);
    let home = env::home_dir().context("无法定位用户主目录")?;
    cmd.current_dir(&home)
        .env_clear()
        .envs(variables(tool == "ssh", &home));
    if tool == "docker" {
        cmd.args(["--host", &docker_endpoint()]);
    }
    Ok(cmd)
}

pub(crate) struct Container(pub TempDir);
impl Drop for Container {
    fn drop(&mut self) {
        // --rm handles normal container exits. If the PTY client was killed,
        // only remove the container identified by its private, per-run cidfile.
        let path = self.0.path().join("container-id");
        if let Ok(id) = std::fs::read_to_string(path) {
            let id = id.trim();
            if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
                let id = id.to_owned();
                thread::spawn(move || {
                    if let Ok(mut docker) = process("docker") {
                        docker.args(["rm", "--force", &id]);
                        let _ = super::probe::bounded(docker);
                    }
                });
            }
        }
    }
}
/// Unattended jobs run a fixed noninteractive CLI. The prompt is written to
/// stdin after spawn, never interpolated into shell syntax or process argv.
pub(crate) fn build_job(cfg: &Config, agent: &str) -> Result<(CommandBuilder, Option<Container>)> {
    ensure!(
        cfg.managed() && managed_agent(agent),
        "此环境不支持该助手的自动执行"
    );
    build_inner(cfg, agent, true)
}

fn job_flags(agent: &str) -> Result<&'static [&'static str]> {
    match agent {
        "codex" => Ok(&["exec", "--color", "never", "-"]),
        "claude" => Ok(&["-p", "--output-format", "text"]),
        _ => bail!("此环境不支持该助手的自动执行"),
    }
}

pub(crate) fn build(cfg: &Config, agent: &str) -> Result<(CommandBuilder, Option<Container>)> {
    build_inner(cfg, agent, false)
}
fn build_inner(
    cfg: &Config,
    agent: &str,
    job: bool,
) -> Result<(CommandBuilder, Option<Container>)> {
    ensure!(!cfg.root.as_os_str().is_empty(), "请先打开一个项目或工作树");
    ensure!(is_program(agent), "请选择内置 Agent 或 Shell");
    cfg.validate()?;
    let mut sandbox = None;
    let mut home = env::home_dir().context("无法定位用户主目录")?;
    let (program, args) = match cfg.kind {
        Kind::Ssh | Kind::Starsd => (
            program("ssh")?,
            // ACP exchanges JSON over pipes. SSH terminal echo and line
            // conversion would corrupt the protocol. starsd still owns its PTY.
            ssh_args(
                !job && (cfg.kind == Kind::Starsd || agent != "dsh"),
                &cfg.target,
                &if job {
                    format!(
                        "{} {}",
                        remote_command(cfg, agent)?,
                        job_flags(agent)?.join(" ")
                    )
                } else {
                    remote_command(cfg, agent)?
                },
            ),
        ),
        Kind::Docker => {
            let dir = tempfile::Builder::new()
                .prefix("stars-container-")
                .tempdir()?;
            let mut args = docker_args(cfg, agent, dir.path())?;
            if job {
                let tty = args
                    .iter_mut()
                    .find(|arg| arg.as_str() == "-it")
                    .context("Docker stdin")?;
                *tty = "-i".into();
                args.extend(job_flags(agent)?.iter().copied().map(str::to_owned));
            }
            sandbox = Some(Container(dir));
            (program("docker")?, args)
        }
        Kind::Cloud => {
            let mut args = recipe(cfg)?;
            let current = fingerprint(cfg)?;
            ensure!(
                cfg.digest.as_deref() == Some(&current),
                "云启动器已变更，请核对后重新添加"
            );
            let bin = PathBuf::from(args.remove(0)).canonicalize()?;
            for arg in &mut args {
                match arg.as_str() {
                    "{agent}" => *arg = agent.into(),
                    "{root}" => *arg = cfg.root.to_string_lossy().into_owned(),
                    _ => (),
                }
            }
            let base = Store::directory()?.join("sandbox");
            home = base.join(cfg.id.to_string());
            ensure!(
                !base.is_symlink() && !home.is_symlink(),
                "云启动器配置目录不能为链接"
            );
            std::fs::create_dir_all(&home)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700))?;
            }
            (bin, args)
        }
    };
    let mut cmd = CommandBuilder::new(program);
    cmd.env_clear();
    for (key, value) in variables(cfg.kind.remote(), &home) {
        cmd.env(key, value);
    }
    cmd.cwd(&home);
    cmd.env("PWD", &home);
    cmd.args(args);
    Ok((cmd, sandbox))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ssh(root: &Path) -> Result<Config> {
        Config::prepare(Draft {
            kind: Kind::Ssh,
            name: "dev".into(),
            root: root.into(),
            target: "dev@app".into(),
            directory: "/home/project space".into(),
            ..Default::default()
        })
    }

    fn docker(root: &Path) -> Result<Config> {
        Config::prepare(Draft {
            kind: Kind::Docker,
            name: "docker".into(),
            root: root.into(),
            target: "local/tools:v1".into(),
            ..Default::default()
        })
    }

    #[test]
    fn ssh_and_starsd_have_distinct_safe_launchers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut cfg = ssh(dir.path())?;
        assert_eq!(
            remote_command(&cfg, "codex")?,
            "cd '/home/project space' && exec codex"
        );
        let shell = remote_command(&cfg, "shell")?;
        assert!(shell.contains("exec \"$SHELL\" -l"));
        let args = ssh_args(true, &cfg.target, &shell);
        assert!(
            args.contains(&"-tt".into()) && args.contains(&"-oStrictHostKeyChecking=ask".into())
        );
        assert_eq!(&args[args.len() - 3..], &["--", "dev@app", &shell]);
        let probe = ssh_args(false, &cfg.target, "sample");
        assert!(
            probe.contains(&"-oBatchMode=yes".into())
                && probe.contains(&"-oStrictHostKeyChecking=yes".into())
        );
        cfg.kind = Kind::Starsd;
        cfg.session = "work-a".into();
        assert_eq!(
            remote_command(&cfg, "claude")?,
            "exec stars attach --new claude --cwd '/home/project space' --name 'work-a'"
        );
        cfg.session = "21".into();
        assert_eq!(remote_command(&cfg, "shell")?, "exec stars attach 21");
        Ok(())
    }

    #[test]
    fn aliases_are_target_programs_not_protocol_ids_or_shell_input() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut cfg = ssh(dir.path())?;
        let docker = docker(dir.path())?;
        for preset in AGENTS {
            target_commands(preset.id)?;
        }
        for invalid in [
            "kimi-code",
            "qodercli",
            "agent",
            "cursor",
            "kimi;id",
            "qoder $(id)",
            "/bin/sh",
        ] {
            assert!(remote_command(&cfg, invalid).is_err());
            assert!(docker_args(&docker, invalid, dir.path()).is_err());
        }
        cfg.kind = Kind::Starsd;
        cfg.session = "work-a".into();
        assert_eq!(
            remote_command(&cfg, "kimi")?,
            "exec stars attach --new kimi --cwd '/home/project space' --name 'work-a'"
        );
        cfg.kind = Kind::Ssh;
        cfg.directory = "/tmp/a' || id".into();
        assert!(remote_command(&cfg, "kimi").is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ssh_and_container_reject_unrelated_agent_and_dsh_binaries() -> Result<()> {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };

        let dir = tempfile::tempdir()?;
        let mut cfg = ssh(dir.path())?;
        cfg.directory = "/".into();
        let container = docker(dir.path())?;
        let bin = dir.path().join("test bin");
        fs::create_dir(&bin)?;
        let check = |id: &str, expected: &str, code| -> Result<()> {
            let ssh = ["-c".to_owned(), remote_command(&cfg, id)?];
            let args = docker_args(&container, id, dir.path())?;
            let mode = if id == "dsh" { "-i" } else { "-it" };
            assert!(args.iter().any(|a| a == mode));
            let start = args.iter().position(|a| a == "stars").unwrap() + 1;
            for argv in [&ssh[..], &args[start + 1..]] {
                let result = Command::new("/bin/sh")
                    .env_clear()
                    .env("PATH", &bin)
                    .args(argv)
                    .output()?;
                assert_eq!(result.status.code(), Some(code), "{result:?}");
                assert_eq!(result.stdout, expected.as_bytes());
            }
            Ok(())
        };
        let launcher = |name: &str| -> Result<PathBuf> {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, "#!/bin/sh\nprintf 'running:%s' \"$*\"\n")?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
            Ok(path)
        };
        let unrelated = launcher("test bin/agent")?;
        let dsh = launcher("test bin/dsh")?;
        check("cursor-agent", "", 127)?;
        check("dsh", "", 127)?;
        fs::remove_file(&unrelated)?;
        symlink(launcher("versions/current/cursor-agent")?, unrelated)?;
        check("cursor-agent", "running:", 0)?;
        fs::remove_file(&dsh)?;
        symlink(
            launcher("lib/node_modules/@deepseek-ai/dsh/lib/bin.js")?,
            &dsh,
        )?;
        check("dsh", "running:--profile acp", 0)?;
        fs::remove_file(&dsh)?;
        launcher("test bin/dsh")?;
        fs::write(
            &dsh,
            "#!/bin/sh\n# @deepseek-ai/dsh\nprintf 'wrapper:%s' \"$*\"\n",
        )?;
        check("dsh", "wrapper:--profile acp", 0)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ssh_and_container_select_the_first_installed_command_without_retrying() -> Result<()> {
        use std::{fs, os::unix::fs::PermissionsExt};

        let dir = tempfile::tempdir()?;
        let mut cfg = ssh(dir.path())?;
        cfg.directory = "/".into();
        let docker = docker(dir.path())?;
        let bin = dir.path().join("test bin");
        fs::create_dir(&bin)?;
        for id in ["kimi", "qoder"] {
            let names = target_commands(id)?;
            let ssh = ["-c".to_owned(), remote_command(&cfg, id)?];
            let args = docker_args(&docker, id, dir.path())?;
            // Exercise the SSH command and the argv after the container's
            // copy step locally, without SSH, Docker or any installed CLI.
            let start = args.iter().position(|a| a == "stars").unwrap() + 1;
            assert_eq!(
                &args[start..start + 4],
                ["/bin/sh", "-c", SELECT_AGENT, "stars"]
            );
            assert_eq!(&args[start + 4..], names);
            let check = |name: &str, code| -> Result<()> {
                for argv in [&ssh[..], &args[start + 1..]] {
                    let result = Command::new("/bin/sh")
                        .env_clear()
                        .env("PATH", &bin)
                        .args(argv)
                        .output()?;
                    assert_eq!(result.status.code(), Some(code), "{result:?}");
                    assert_eq!(result.stdout, name.as_bytes());
                }
                Ok(())
            };
            check("", 127)?;
            // A non-executable file with the primary name is not a CLI.
            fs::write(bin.join(id), "")?;
            fs::set_permissions(bin.join(id), fs::Permissions::from_mode(0o600))?;
            for &name in names.iter().rev() {
                let status = if name == id { 42 } else { 0 };
                let path = bin.join(name);
                fs::write(
                    &path,
                    format!(
                        "#!/bin/sh\n[ \"$#\" = 0 ] || exit 99\nprintf '%s' '{name}'\nexit {status}\n"
                    ),
                )?;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
                check(name, status)?;
            }
        }
        Ok(())
    }

    #[test]
    fn docker_is_disposable_read_only_and_offline_by_default() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut cfg = docker(dir.path())?;
        for bad in [
            "--privileged",
            "../../here",
            "my:image --mount /tmp",
            "/bin/bash",
            "https://repo",
        ] {
            assert!(validate_image(bad).is_err())
        }
        let args = docker_args(&cfg, "codex", dir.path())?;
        for required in [
            "--rm",
            "--pull=never",
            "--read-only",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "none",
            "codex",
        ] {
            assert!(args.iter().any(|s| s == required))
        }
        assert!(
            args.iter()
                .any(|s| s.ends_with("dst=/source,readonly,bind-recursive=disabled"))
        );
        cfg.network = true;
        let args = docker_args(&cfg, "shell", dir.path())?;
        assert!(args.iter().any(|s| s == "bridge"));
        assert_eq!(args.last().unwrap(), "/bin/sh");
        Ok(())
    }
}
