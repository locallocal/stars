//! Swift helper lifecycle, private capture storage and selection callbacks.
use super::*;
use crate::redaction::redact;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

fn executable() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("STARS_TEST_PREVIEW") {
        return Ok(path.into());
    }
    let main = env::current_exe()?;
    let dir = main.parent().context("无法定位 Stars")?;
    let bin = if dir.ends_with("Contents/MacOS") {
        dir.parent().unwrap().join("Helpers/StarsPreview")
    } else {
        PathBuf::from(option_env!("STARS_PREVIEW_BIN").context("请重新构建预览工具")?)
    };
    ensure!(bin.is_file(), "缺少 StarsPreview，请重新构建应用");
    Ok(bin)
}

// Captures outlive the helper, so users can close it and edit the draft.
// Only the app instance that created this private directory removes it.
fn create_cache() -> Result<PathBuf> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir()
        .canonicalize()?
        .join(format!("Stars-Design-{}-{now}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

fn draft(line: &str, cache: &Path) -> Option<String> {
    let msg: Value = serde_json::from_str(line).ok()?;
    if msg.get("event")?.as_str()? != "confirmed" {
        return None;
    }
    let body = msg.get("body")?.as_str()?.trim();
    let png = msg.get("image")?.as_str()?;
    let stem = png.strip_suffix(".png")?;
    if body.is_empty()
        || body.len() > 48_000
        || stem.len() != 36
        || !stem.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
    {
        return None;
    }
    let file = cache.join(png);
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > 20_000_000 || meta.mode() & 0o077 != 0 {
        return None;
    }
    let mut magic = [0; 8];
    fs::File::open(&file).ok()?.read_exact(&mut magic).ok()?;
    if &magic != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let safe: String = body
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    Some(format!("{}\n\n元素截图：{}", redact(&safe), file.display()))
}

struct Instance {
    stdin: ChildStdin,
    child: Arc<Mutex<Child>>,
    active: Arc<AtomicBool>,
}
#[derive(Default)]
pub struct Host {
    current: Option<Instance>,
    cache: Option<PathBuf>,
    bounds: Option<[f64; 4]>,
    docked: bool,
    language: usize,
}
impl Host {
    pub fn docked() -> Self {
        Self {
            docked: true,
            language: 0,
            current: None,
            cache: None,
            bounds: None,
        }
    }
    pub fn open(
        &mut self,
        root: &Path,
        target: &str,
        callback: impl Fn(String) + Send + 'static,
    ) -> Result<()> {
        self.open_for_cli(root, target, callback, None)
    }
    pub fn open_for_cli(
        &mut self,
        root: &Path,
        target: &str,
        callback: impl Fn(String) + Send + 'static,
        screenshot: Option<std::sync::mpsc::Sender<Result<String, String>>>,
    ) -> Result<()> {
        let root = root.canonicalize().context("项目目录不可用")?;
        ensure!(root.is_dir(), "项目目录不可用");
        let source = validate_target(&root, target)?;
        let bin = executable()?;
        if self.cache.is_none() {
            self.cache = Some(create_cache()?);
        }
        let cache = self.cache.as_ref().unwrap().clone();
        // Volatile playback and rule compilation files belong to just
        // this helper; only confirmed PNGs survive a preview switch.
        let scratch = tempfile::Builder::new()
            .prefix("window-")
            .tempdir_in(&cache)?;
        let shot = screenshot.as_ref().map(|_| {
            cache.join(format!(
                "preview-{}.png",
                scratch.path().file_name().unwrap().to_string_lossy()
            ))
        });
        let config = json!({
            "docked": self.docked, "language": self.language, "screenshot": shot,
            "root": root, "target": source, "cache": cache,
            "scratch": scratch.path(), "bounds": self.bounds,
        });
        let mut cmd = Command::new(bin);
        cmd.env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for key in ["HOME", "TMPDIR", "LANG", "USER", "__CF_USER_TEXT_ENCODING"] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let mut child = cmd.spawn().context("无法启动原生预览")?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        if let Err(e) = writeln!(stdin, "{config}") {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.into());
        }
        self.close();
        let active = Arc::new(AtomicBool::new(true));
        let child = Arc::new(Mutex::new(child));
        self.current = Some(Instance {
            stdin,
            child: child.clone(),
            active: active.clone(),
        });
        thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            let mut response = screenshot;
            if let Some(sender) = response.take() {
                let (wait, rx) = std::sync::mpsc::channel();
                response = Some(wait);
                thread::spawn(move || {
                    let _ = sender.send(
                        rx.recv_timeout(std::time::Duration::from_secs(30))
                            .unwrap_or_else(|_| {
                                Err("未能获取页面截图，请检查网页响应或文件格式".into())
                            }),
                    );
                });
            }
            loop {
                let mut line = String::new();
                if !matches!(input.by_ref().take(131_072).read_line(&mut line), Ok(n) if n > 0)
                    || !line.ends_with('\n')
                    || !active.load(Ordering::Acquire)
                {
                    break;
                }
                if line.trim() == "screenshot"
                    && let Some(tx) = response.take()
                    && let Some(path) = &shot
                {
                    let _ = tx.send(if path.is_file() {
                        Ok(path.display().to_string())
                    } else {
                        Err("截图失败".into())
                    });
                }
                if let Some(prompt) = draft(&line, &cache) {
                    callback(prompt);
                }
            }
            active.store(false, Ordering::Release);
            if let Ok(mut child) = child.lock() {
                if matches!(child.try_wait(), Ok(None)) {
                    let _ = child.kill();
                }
                let _ = child.wait();
            }
            drop(scratch);
        });
        Ok(())
    }

    pub fn set_language(&mut self, index: usize) {
        let language = if index < crate::extensions::locale::LANGUAGES.len() {
            index
        } else {
            0
        };
        if self.language != language {
            self.language = language;
            self.update(json!({"language": language}));
        }
    }

    pub fn position(&mut self, x: f64, y: f64, width: f64, height: f64) {
        let rect = [x, y, width, height];
        if self.bounds == Some(rect) || !rect.iter().all(|v| v.is_finite()) {
            return;
        }
        self.bounds = Some(rect);
        self.update(json!({"bounds": rect}));
    }

    fn update(&mut self, message: Value) {
        if let Some(instance) = &mut self.current
            && instance.active.load(Ordering::Acquire)
        {
            let _ = writeln!(instance.stdin, "{message}");
        }
    }

    pub fn close(&mut self) {
        if let Some(instance) = self.current.take() {
            instance.active.store(false, Ordering::Release);
            drop(instance.stdin);
            if let Ok(mut child) = instance.child.lock() {
                if matches!(child.try_wait(), Ok(None)) {
                    let _ = child.kill();
                }
                let _ = child.wait();
            }
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.close();
        if let Some(cache) = self.cache.take() {
            let _ = fs::remove_dir_all(cache);
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires macOS WebKit XPC"]
fn docked_webkit_receives_bounds_and_returns_a_local_snapshot() -> Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path().canonicalize()?;
    fs::write(
        root.join("test.html"),
        "<!doctype html><body style='background:#38bdf8'>Stars RC</body>",
    )?;
    let (sender, rx) = std::sync::mpsc::channel();
    let mut host = Host::docked();
    host.position(0., 0., 0., 0.);
    host.open_for_cli(
        &root,
        "test.html",
        |_| panic!("no element selected"),
        Some(sender),
    )?;
    host.position(250., 150., 480., 260.);
    let file = PathBuf::from(
        rx.recv_timeout(std::time::Duration::from_secs(32))?
            .map_err(anyhow::Error::msg)?,
    );
    ensure!(
        file.starts_with(host.cache.as_ref().unwrap()),
        "outside preview storage"
    );
    let bytes = fs::read(&file)?;
    ensure!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() > 200,
        "invalid PNG"
    );
    let width = u32::from_be_bytes(bytes[16..20].try_into()?);
    ensure!(width >= 480, "empty viewport");
    host.position(0., 0., 0., 0.);
    drop(host);
    assert!(!file.exists());
    Ok(())
}
#[cfg(test)]
#[test]
fn swift_preview_checks_without_opening_a_window() -> Result<()> {
    let output = Command::new(executable()?).arg("--self-test").output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn only_native_confirmation_with_private_capture_becomes_a_draft() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let cache = create_cache()?;
    let host = Host {
        current: None,
        cache: Some(cache.clone()),
        docked: false,
        language: 0,
        bounds: None,
    };
    let name = "4A2A9967-B08D-4984-8B1C-B7414D8EC032.png";
    let file = cache.join(name);
    fs::write(&file, b"\x89PNG\r\n\x1a\n")?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
    let packet = |kind: &str, png: &str| {
        json!({"event":kind,"body":"button\napi_key=123456789012","image":png}).to_string()
    };
    assert!(draft(&packet("hover", name), &cache).is_none());
    assert!(draft(&packet("confirmed", "../secret.png"), &cache).is_none());
    let prompt = draft(&packet("confirmed", name), &cache).unwrap();
    assert!(prompt.contains("button") && prompt.contains(name) && !prompt.contains("123456789012"));
    drop(host);
    assert!(!cache.exists());
    Ok(())
}
