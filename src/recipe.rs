//! Per-checkout initialization is opt-in. Trust belongs to an exact file and
//! canonical project path, never to a branch name or to a child worktree.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    net::TcpListener,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Recipe {
    symlinks: Vec<PathBuf>,
    setup: Vec<Vec<String>>,
    port: bool,
}

fn parse(raw: &[u8]) -> Result<Recipe> {
    ensure!(raw.len() <= 65536, "stars.yaml 超过 64 KiB");
    let r: Recipe = serde_yaml_ng::from_slice(raw)?;
    ensure!(
        r.symlinks.len() <= 32 && r.setup.len() <= 16,
        "stars.yaml 步骤过多"
    );
    for path in &r.symlinks {
        ensure!(
            path.components().count() == 1
                && matches!(path.components().next(), Some(Component::Normal(_)))
                && !path.to_string_lossy().eq_ignore_ascii_case(".git"),
            "共享项限仓库顶层，不能共享 .git"
        );
    }
    for args in &r.setup {
        ensure!(
            !args.is_empty()
                && args.len() <= 128
                && !args[0].trim().is_empty()
                && args.iter().all(|s| !s.contains('\0')),
            "setup 必须为非空参数数组"
        );
    }
    Ok(r)
}
fn read(root: &Path) -> Result<Option<(Recipe, String, String)>> {
    let path = root.join("stars.yaml");
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.symlink_metadata()?.is_file(),
        "stars.yaml 必须为普通文件"
    );
    let mut raw = Vec::new();
    fs::File::open(path)?.take(65537).read_to_end(&mut raw)?;
    Ok(Some((
        parse(&raw)?,
        format!("{:x}", Sha256::digest(&raw)),
        String::from_utf8(raw)?,
    )))
}
fn trust_file(root: &Path) -> Result<PathBuf> {
    let dir = crate::store::Store::directory()?.join("recipes");
    fs::create_dir_all(&dir)?;
    Ok(dir.join(format!(
        "{:x}",
        Sha256::digest(root.as_os_str().as_encoded_bytes())
    )))
}
pub fn configure(root: &Path, args: &[String]) -> Result<String> {
    let root = root.canonicalize()?;
    let trusted = trust_file(&root)?;
    if args.first().is_some_and(|s| s == "revoke") {
        if trusted.try_exists()? {
            fs::remove_file(trusted)?
        }
        return Ok("已撤销项目初始化配置授权".into());
    }
    let (_, hash, body) = read(&root)?.context("找不到 stars.yaml")?;
    match args.first().map(String::as_str) {
        Some("trust") => {
            ensure!(
                args.get(1) == Some(&hash),
                "请先用 stars recipe show 核对完整内容与指纹"
            );
            fs::write(trusted, hash)?;
            Ok("已授权此版本的项目初始化配置".into())
        }
        None | Some("show") => {
            let ok = fs::read_to_string(trusted).ok() == Some(hash.clone());
            let clean = crate::redaction::redact(&body)
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect::<String>();
            Ok(format!(
                "{}\n{clean}\nSHA-256 {hash} · {}",
                root.display(),
                if ok {
                    "已授权"
                } else {
                    "未授权，核对后运行 stars recipe trust <SHA-256>"
                }
            ))
        }
        _ => bail!("stars recipe show | trust <SHA-256> | revoke"),
    }
}

static PORTS: LazyLock<Mutex<std::collections::HashMap<PathBuf, u16>>> =
    LazyLock::new(Default::default);
pub fn port(root: &Path) -> Option<u16> {
    PORTS.lock().ok()?.get(root).copied()
}
fn allocate(path: &Path) -> Result<u16> {
    let mut ports = PORTS.lock().map_err(|_| anyhow::anyhow!("端口分配异常"))?;
    for _ in 0..32 {
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        if !ports.values().any(|p| *p == port) {
            ports.insert(path.into(), port);
            return Ok(port);
        }
    }
    bail!("没有可用的本地端口")
}

pub fn initialize(root: &Path, path: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let Some((r, hash, _)) = read(&root)? else {
        return Ok(());
    };
    // An untrusted checkout must still work as an ordinary Git worktree.
    if fs::read_to_string(trust_file(&root)?).ok() != Some(hash) {
        return Ok(());
    }
    let path = path.canonicalize()?;
    execute(&root, &path, r).with_context(|| format!("初始化失败，已保留工作树 {}", path.display()))
}
fn execute(root: &Path, path: &Path, r: Recipe) -> Result<()> {
    for item in r.symlinks {
        let from = root.join(&item);
        let to = path.join(&item);
        let md = from.symlink_metadata()?;
        ensure!(
            (md.is_file() || md.is_dir()) && from.canonicalize()?.starts_with(root),
            "不能共享外部文件或软链"
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(from, to)?;
        #[cfg(windows)]
        if md.is_dir() {
            std::os::windows::fs::symlink_dir(from, to)?
        } else {
            std::os::windows::fs::symlink_file(from, to)?
        }
    }
    let port = r.port.then(|| allocate(path)).transpose()?;
    for args in r.setup {
        let mut c = Command::new(&args[0]);
        c.args(&args[1..])
            .current_dir(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::integrations::scrub(&mut c);
        if let Some(p) = port {
            c.env("PORT", p.to_string());
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        let mut child = c.spawn().context("无法执行预热命令")?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(status.success(), "预热命令退出 {status}");
                break;
            }
            if start.elapsed() > Duration::from_secs(120) {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                bail!("预热命令超过 120 秒");
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prevent_escape_and_unknown_options() {
        for raw in [
            "symlinks: [../key]",
            "symlinks: [/tmp]",
            "symlinks: [.git]",
            "run: echo",
            "setup: [[]]",
        ] {
            assert!(parse(raw.as_bytes()).is_err(), "{raw}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn initialized_worktrees_get_distinct_ports_and_explicit_shared_file() -> Result<()> {
        let root = tempfile::tempdir()?;
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        fs::write(root.path().join(".env"), "test")?;
        for dest in [&a, &b] {
            let r = parse(b"symlinks: [.env]\nport: true\nsetup: [[/usr/bin/touch, ready]]")?;
            execute(&root.path().canonicalize()?, dest.path(), r)?;
            assert!(dest.path().join("ready").exists());
            assert_eq!(fs::read_to_string(dest.path().join(".env"))?, "test");
        }
        assert_ne!(port(a.path()), port(b.path()));
        Ok(())
    }
}
