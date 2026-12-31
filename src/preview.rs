//! The GPUI process never loads WebKit. Only a user-confirmed selection from
//! the native preview's private stdout pipe is allowed to reach a chat draft.
use anyhow::Result;
#[cfg(any(all(feature = "desktop", target_os = "macos"), test))]
use anyhow::{Context, ensure};
use std::path::Path;

#[cfg(any(all(feature = "desktop", target_os = "macos"), test))]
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

#[cfg(all(feature = "desktop", target_os = "macos"))]
mod mac;
#[cfg(all(feature = "desktop", target_os = "macos"))]
pub use mac::Host;

#[cfg(not(all(feature = "desktop", target_os = "macos")))]
#[derive(Default)]
pub struct Host;
#[cfg(not(all(feature = "desktop", target_os = "macos")))]
impl Host {
    pub fn docked() -> Self {
        Self
    }
    pub fn open(&mut self, _: &Path, _: &str, _: impl Fn(String) + Send + 'static) -> Result<()> {
        anyhow::bail!("独立预览需要 macOS 桌面版")
    }
    pub fn open_for_cli(
        &mut self,
        _: &Path,
        _: &str,
        _: impl Fn(String) + Send + 'static,
        _: Option<std::sync::mpsc::Sender<Result<String, String>>>,
    ) -> Result<()> {
        anyhow::bail!("预览需要 macOS 桌面版")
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
