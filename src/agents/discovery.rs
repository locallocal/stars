//! One search plan per refresh or PTY launch. No shell startup files, agents
//! or installers are executed during discovery.
use super::{Preset, QODER_CN_START, QODER_COMMANDS, SHELL, programs};
use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

mod paths;
#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub struct QoderEditions {
    pub global: Option<PathBuf>,
    pub cn: Option<PathBuf>,
    pub global_desktop: bool,
    pub cn_desktop: bool,
    pub custom: bool,
}

impl QoderEditions {
    fn preferred(&self) -> Option<&PathBuf> {
        self.global.as_ref().or(self.cn.as_ref())
    }
}

#[derive(Debug, Default)]
pub struct Discovery {
    pub qoder: QoderEditions,
    pub resolved: HashMap<&'static str, PathBuf>,
    pub desktop_only: Vec<&'static str>,
    pub invalid_env: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Mac,
    Windows,
    Linux,
}

const NATIVE: Platform = if cfg!(windows) {
    Platform::Windows
} else if cfg!(target_os = "macos") {
    Platform::Mac
} else {
    Platform::Linux
};

pub fn executable(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let Ok(name) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: name owns a NUL-terminated path for the duration of access.
        // Match portable-pty's X_OK check for the current user.
        unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
    }
    #[cfg(windows)]
    {
        windows_launcher(path)
    }
}

fn windows_launcher(path: &Path) -> bool {
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    match ext.to_ascii_lowercase().as_str() {
        "exe" | "com" => true,
        // Keep the same restrictions as the cmd.exe launch path in pty.rs.
        "cmd" | "bat" => !path
            .to_string_lossy()
            .contains(['&', '|', '<', '>', '%', '^', '"', '\r', '\n']),
        _ => false,
    }
}

pub struct SearchPath {
    // Only general tool directories are inherited by the PTY. An application's
    // private helpers must never become commands in an unrelated session.
    dirs: Vec<PathBuf>,
    private: HashMap<&'static str, Vec<PathBuf>>,
    apps: Vec<PathBuf>,
    platform: Platform,
}

impl SearchPath {
    pub fn into_dirs(self) -> Vec<PathBuf> {
        self.dirs
    }

    pub fn detect(&self, configured: &HashMap<String, PathBuf>) -> Discovery {
        let mut result = Discovery {
            qoder: self.qoder_editions(),
            ..Default::default()
        };
        for preset in programs() {
            let id = preset.id;
            let saved = configured.get(id).map(PathBuf::as_path);
            let explicit = Self::override_path(id, saved);
            if id == "qoder" {
                result.qoder.custom = explicit.is_some();
            }
            let path = match explicit {
                Some(path) => executable(&path).then_some(path),
                None if id == "qoder" => result.qoder.preferred().cloned(),
                None => self.find(preset),
            };
            if let Some(path) = path {
                result.resolved.insert(id, path);
            } else if saved.is_none() {
                let desktop = match id {
                    "qoder" => result.qoder.global_desktop || result.qoder.cn_desktop,
                    _ => self.has_desktop(id),
                };
                if env::var_os(bin_var(id)).is_some() {
                    result.invalid_env.push(id);
                } else if desktop {
                    result.desktop_only.push(id);
                }
            }
        }
        result
    }

    fn override_path(id: &str, configured: Option<&Path>) -> Option<PathBuf> {
        configured
            .map(Path::to_owned)
            .or_else(|| env::var_os(bin_var(id)).map(PathBuf::from))
    }

    pub fn resolve(&self, id: &str, configured: Option<&Path>) -> Option<PathBuf> {
        let preset = programs().find(|preset| preset.id == id)?;
        // A missing explicit override must not select another installation.
        if let Some(path) = Self::override_path(id, configured) {
            return executable(&path).then_some(path);
        }
        self.find(preset)
    }

    fn find(&self, preset: &Preset) -> Option<PathBuf> {
        let id = preset.id;
        if id == "qoder" {
            return self.qoder_editions().preferred().cloned();
        }
        if id == SHELL.id {
            #[cfg(unix)]
            let shell = portable_pty::CommandBuilder::new_default_prog().get_shell();
            #[cfg(windows)]
            let shell =
                env::var_os("COMSPEC").unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".into());
            let path = PathBuf::from(shell);
            return executable(&path).then_some(path);
        }
        self.find_commands(id, preset.commands())
    }

    // Scan both even when the first succeeds. An international CLI outside
    // PATH still takes priority over a CN command earlier in PATH.
    fn qoder_editions(&self) -> QoderEditions {
        let (global, cn) = QODER_COMMANDS.split_at(QODER_CN_START);
        QoderEditions {
            global: self.find_commands("qoder", global),
            cn: self.find_commands("qodercn", cn),
            global_desktop: self.has_desktop("qoder"),
            cn_desktop: self.has_desktop("qodercn"),
            custom: false,
        }
    }

    fn find_commands(&self, id: &str, commands: &[&str]) -> Option<PathBuf> {
        let extra = self.private.get(id).into_iter().flatten();
        for dir in self.dirs.iter().chain(extra) {
            if let Some(path) = self.find_in(dir, id, commands) {
                return Some(path);
            }
        }
        if matches!(id, "qoder" | "qodercn") {
            for bin in self.private.get(id).into_iter().flatten() {
                for name in commands {
                    if let Some(path) = self.qoder_install(id, bin, name) {
                        return Some(path);
                    }
                }
            }
        }
        if self.platform == Platform::Mac {
            for root in &self.apps {
                for relative in mac_helpers(id) {
                    let path = root.join(relative);
                    if self.auto_candidate(id, &path) {
                        return Some(path);
                    }
                }
            }
        }
        None
    }

    // Desktop-managed installs can have no PATH shim. Use only the installer's
    // active version, never an arbitrary executable left behind by an update.
    fn qoder_install(&self, id: &str, bin: &Path, name: &str) -> Option<PathBuf> {
        let dir = bin.join(name);
        if let Some(path) = self.find_in(&dir, id, &[name]) {
            return Some(path);
        }
        let marker = dir.join("version.txt");
        let meta = marker.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 64 {
            return None;
        }
        let version = std::fs::read_to_string(marker).ok()?;
        let version = version.trim();
        if version.is_empty()
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
        {
            return None;
        }
        let ext = if self.platform == Platform::Windows {
            ".exe"
        } else {
            ""
        };
        let path = dir.join(format!("{name}-{version}{ext}"));
        self.auto_candidate(id, &path).then_some(path)
    }

    fn find_in(&self, dir: &Path, id: &str, commands: &[&str]) -> Option<PathBuf> {
        for name in commands {
            let path = dir.join(name);
            if self.platform == Platform::Windows {
                for ext in ["exe", "cmd", "bat", "com"] {
                    let candidate = path.with_extension(ext);
                    if self.auto_candidate(id, &candidate) {
                        return Some(candidate);
                    }
                }
            } else if self.auto_candidate(id, &path) {
                return Some(path);
            }
        }
        None
    }

    fn auto_candidate(&self, id: &str, path: &Path) -> bool {
        let usable = match self.platform {
            Platform::Windows => path.is_absolute() && path.is_file() && windows_launcher(path),
            _ => executable(path),
        };
        if !usable {
            return false;
        }
        // Check link targets too. Keep the original path for execution since
        // some wrappers dispatch based on their own name.
        let target = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        if self.platform == Platform::Mac
            && target
                .parent()
                .is_some_and(|p| p.ends_with("Contents/MacOS"))
        {
            return false;
        }
        if matches!(id, "qoder" | "qodercn") && !qoder_candidate(id, &target) {
            return false;
        }
        if id == "cursor-agent" {
            // Cursor installs both command names as links to cursor-agent.
            // A bare 'agent' on PATH can belong to any number of products.
            let stem =
                |p: &Path, name: &str| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(name));
            if stem(&target, "cursor") {
                return false;
            }
            if stem(path, "agent") {
                return stem(&target, "cursor-agent")
                    || (self.platform == Platform::Windows
                        && target.parent().is_some_and(|p| p.ends_with("cursor-agent")));
            }
        }
        if id == "dsh" {
            return harness_candidate(&target);
        }
        // The packaged ZCode CLI uses /usr/bin/env node, including when
        // installed as a symlink named zcode.
        if id == "zcode" && target.ends_with("zcode.cjs") {
            return self.dirs.iter().any(|d| executable(&d.join("node")));
        }
        true
    }

    fn has_desktop(&self, id: &str) -> bool {
        let (app, linux) = match id {
            "agy" => ("Antigravity", "antigravity"),
            "codex" => ("Codex", "codex"),
            "claude" => ("Claude", "claude"),
            "kimi" => ("Kimi Code", "kimi-code"),
            "grok" => ("Grok Build", "grok-build"),
            "mcode" => ("MiniMax Code", "minimax-code"),
            "qoder" => ("Qoder", "qoder"),
            "qodercn" => ("Qoder CN", "qoder-cn"),
            "zcode" => ("ZCode", "zcode"),
            "traecli" => ("TRAE", "trae"),
            "cursor-agent" => ("Cursor", "cursor"),
            "opencode" => ("OpenCode", "opencode"),
            "dsh" => ("DeepSeek Harness", "deepseek-harness"),
            _ => return false,
        };
        self.apps.iter().any(|root| match self.platform {
            Platform::Mac => root
                .join(format!("{app}.app/Contents/Info.plist"))
                .is_file(),
            Platform::Windows => root.join(app).join(format!("{app}.exe")).is_file(),
            Platform::Linux => root.join(format!("{linux}.desktop")).is_file(),
        })
    }
}

fn qoder_candidate(id: &str, target: &Path) -> bool {
    let Some(parent) = target.parent() else {
        return false;
    };
    // These dispatchers also open the IDE and can survive removal of the CLI.
    // Probe their actual CLI targets separately, without executing a script.
    if parent.ends_with(".qoder/entry")
        || parent.ends_with(".qoder-cn/entry")
        || parent.ends_with("Resources/app/bin")
        || parent.ends_with("resources/app/bin")
        || parent.ends_with("Qoder/bin")
        || parent.ends_with("Qoder CN/bin")
    {
        return false;
    }
    // A stale or manually linked command must not silently launch the other edition.
    let name = target
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if id == "qoder" {
        !name.starts_with("qodercn")
            && !name.starts_with("qoderclicn")
            && !name.starts_with("qoder-cn")
    } else {
        !matches!(name.as_str(), "qoder" | "qodercli")
            && !name.starts_with("qodercli-")
            && !name
                .strip_prefix("qoder-")
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    }
}

// The distributed shell also installs a command named dsh. Only auto-select
// identifiable Harness launchers. A manual path remains an explicit override.
fn harness_candidate(target: &Path) -> bool {
    use std::io::Read;
    if target.ends_with("@deepseek-ai/dsh/lib/bin.js")
        || target.ends_with("DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh")
        || target.ends_with("DeepSeek Harness/resources/runtime/cli/bin/dsh.cmd")
    {
        return true;
    }
    // npm/pnpm shims and the Linux AppImage wrapper are small text scripts.
    // Bound the read even when the same name resolves to a native binary.
    let Ok(file) = std::fs::File::open(target) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file.take(8192).read_to_end(&mut bytes).is_err() || bytes.contains(&0) {
        return false;
    }
    let script = String::from_utf8_lossy(&bytes).replace('\\', "/");
    script.contains("@deepseek-ai/dsh") || script.contains("DeepSeek Harness")
}

pub fn bin_var(id: &str) -> String {
    format!("STARS_BIN_{}", id.to_ascii_uppercase().replace('-', "_"))
}

// Only known command-line helpers qualify. Never launch the graphical app,
// its language server, or an editor's "open file" shim as a terminal agent.
fn mac_helpers(id: &str) -> &'static [&'static str] {
    match id {
        "agy" => &[
            "Antigravity.app/Contents/Helpers/agy",
            "Antigravity.app/Contents/Resources/bin/agy",
            "Gemini.app/Contents/Helpers/agy",
        ],
        "codex" => &[
            "Codex.app/Contents/Resources/codex",
            "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
        ],
        "kimi" => &[
            "Kimi Code.app/Contents/Resources/bin/kimi",
            "Kimi Code.app/Contents/Resources/bin/kimi-code",
        ],
        "mcode" => &["MiniMax Code.app/Contents/Resources/bin/mcode"],
        "grok" => &["Grok Build.app/Contents/Resources/bin/grok"],
        "zcode" => &[
            "ZCode.app/Contents/Resources/bin/zcode",
            "ZCode.app/Contents/Resources/glm/zcode.cjs",
        ],
        "qoder" => &[
            "Qoder.app/Contents/Resources/bin/qoder",
            "Qoder.app/Contents/Resources/bin/qodercli",
        ],
        "qodercn" => &[
            "Qoder CN.app/Contents/Resources/bin/qodercn",
            "Qoder CN.app/Contents/Resources/bin/qoderclicn",
        ],
        "traecli" => &["TRAE.app/Contents/Resources/bin/traecli"],
        "dsh" => &["DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh"],
        _ => &[],
    }
}
