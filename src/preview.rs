//! The GPUI process never loads WebKit. Only a user-confirmed selection from
//! the native preview's private stdout pipe is allowed to reach a chat draft.
use anyhow::{Context, Result, ensure};
use std::path::Path;

#[cfg(any(target_os = "macos", test))]
fn validate_target(root: &Path, target: &str) -> Result<String> {
    use regex::Regex;
    use std::{path::Component, sync::LazyLock};
    static LOCAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:https?://)?(?:localhost|127\.0\.0\.1|\[::1\])(?::([0-9]{1,5}))?(?:[/?#][^\\\s]*)?$").unwrap()
    });
    let target = target.trim();
    ensure!(
        !target.is_empty() && target.len() <= 4096 && !target.contains(char::is_control),
        "预览地址无效"
    );
    if let Some(parts) = LOCAL.captures(target) {
        if let Some(port) = parts.get(1) {
            ensure!(
                port.as_str().parse::<u16>().is_ok_and(|n| n > 0),
                "端口无效"
            );
        }
        return Ok(
            if target.to_ascii_lowercase().starts_with("http://")
                || target.to_ascii_lowercase().starts_with("https://")
            {
                target.to_owned()
            } else {
                format!("http://{target}")
            },
        );
    }
    ensure!(!target.contains("://"), "仅允许访问本机回环服务");
    let original = Path::new(target);
    let relative = if original.is_absolute() {
        original
            .strip_prefix(root)
            .context("文件必须位于当前项目内")?
    } else {
        original
    };
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("请使用项目内路径");
        };
        ensure!(!name.to_string_lossy().starts_with('.'), "隐藏文件不可预览");
        path.push(name);
        ensure!(
            !path
                .symlink_metadata()
                .context("文件不存在")?
                .file_type()
                .is_symlink(),
            "不能预览符号链接"
        );
    }
    ensure!(
        path.is_file() && path.canonicalize()?.starts_with(root),
        "文件必须位于当前项目内"
    );
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    ensure!(
        matches!(
            ext.as_str(),
            "md" | "markdown"
                | "html"
                | "htm"
                | "pdf"
                | "jpg"
                | "jpeg"
                | "png"
                | "gif"
                | "webp"
                | "svg"
                | "heic"
                | "avif"
                | "bmp"
                | "tiff"
                | "mp4"
                | "m4v"
                | "mov"
                | "mp3"
                | "m4a"
                | "aac"
                | "wav"
                | "flac"
                | "webm"
                | "ogg"
                | "aiff"
        ),
        "请选择 HTML、Markdown、PDF、图片或音视频文件"
    );
    Ok(relative.to_string_lossy().into_owned())
}

#[cfg(target_os = "macos")]
pub use mac::Host;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::telemetry::redact;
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
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.len() > 20_000_000
            || meta.mode() & 0o077 != 0
        {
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
    }
    impl Host {
        pub fn docked() -> Self {
            Self {
                docked: true,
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
            let config = json!({"docked":self.docked,"screenshot":shot,"root": root, "target": source, "cache": cache, "scratch": scratch.path(), "bounds": self.bounds});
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

        pub fn position(&mut self, x: f64, y: f64, width: f64, height: f64) {
            let rect = [x, y, width, height];
            if self.bounds == Some(rect) || !rect.iter().all(|v| v.is_finite()) {
                return;
            }
            self.bounds = Some(rect);
            if let Some(instance) = &mut self.current
                && instance.active.load(Ordering::Acquire)
            {
                let _ = writeln!(instance.stdin, "{}", json!({"bounds":rect}));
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
        assert!(
            prompt.contains("button") && prompt.contains(name) && !prompt.contains("123456789012")
        );
        drop(host);
        assert!(!cache.exists());
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct Host;
#[cfg(not(target_os = "macos"))]
impl Host {
    pub fn docked() -> Self {
        Self
    }
    pub fn open(&mut self, _: &Path, _: &str, _: impl Fn(String) + Send + 'static) -> Result<()> {
        anyhow::bail!("独立预览当前支持 macOS")
    }
    pub fn open_for_cli(
        &mut self,
        _: &Path,
        _: &str,
        _: impl Fn(String) + Send + 'static,
        _: Option<std::sync::mpsc::Sender<Result<String, String>>>,
    ) -> Result<()> {
        anyhow::bail!("预览仅支持 macOS")
    }
    pub fn close(&mut self) {}
    pub fn position(&mut self, _: f64, _: f64, _: f64, _: f64) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_preview_to_loopback_and_project_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        assert_eq!(
            validate_target(&root, "localhost:5173/demo")?,
            "http://localhost:5173/demo"
        );
        assert!(validate_target(&root, "http://[::1]:3000/").is_ok());
        for bad in [
            "http://localhost.evil/",
            "http://localhost@host",
            "http://127.0.0.1:99999",
            "http://user@localhost",
            "https://example.com/",
            "file:///etc/passwd",
            "../index.html",
            "https://127.0.0.1\\@other/",
        ] {
            assert!(validate_target(&root, bad).is_err(), "{bad}");
        }
        for name in [
            "index.html",
            "简介.md",
            "image.png",
            "music.m4a",
            "video.mp4",
            "book.pdf",
            ".secret.md",
            "run.sh",
        ] {
            std::fs::write(root.join(name), "demo")?;
            assert_eq!(
                validate_target(&root, name).is_ok(),
                !name.starts_with('.') && !name.ends_with(".sh")
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("run.sh"), root.join("alias.html"))?;
            assert!(validate_target(&root, "alias.html").is_err());
        }
        Ok(())
    }
}
