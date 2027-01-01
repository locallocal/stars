//! One search plan per refresh or PTY launch. No shell startup files, agents
//! or installers are executed during discovery.
use super::{Preset, SHELL, programs};
use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

mod paths;
#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub struct Discovery {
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
        let mut result = Discovery::default();
        for preset in programs() {
            let id = preset.id;
            let saved = configured.get(id).map(PathBuf::as_path);
            if let Some(path) = self.resolve(id, saved) {
                result.resolved.insert(id, path);
            } else if saved.is_none() {
                if env::var_os(override_key(id)).is_some() {
                    result.invalid_env.push(id);
                } else if self.has_desktop(id) {
                    result.desktop_only.push(id);
                }
            }
        }
        result
    }

    pub fn resolve(&self, id: &str, configured: Option<&Path>) -> Option<PathBuf> {
        let preset = programs().find(|preset| preset.id == id)?;
        // Explicit selections are authoritative. A missing override must not
        // silently run a different installation with the user's credentials.
        if let Some(path) = configured {
            return executable(path).then(|| path.to_owned());
        }
        if let Some(path) = env::var_os(override_key(id)).map(PathBuf::from) {
            return executable(&path).then_some(path);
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
        self.find(preset)
    }

    fn find(&self, preset: &Preset) -> Option<PathBuf> {
        let extra = self.private.get(preset.id).into_iter().flatten();
        for dir in self.dirs.iter().chain(extra) {
            if let Some(path) = self.find_in(dir, preset) {
                return Some(path);
            }
        }
        if self.platform == Platform::Mac {
            for root in &self.apps {
                for relative in mac_helpers(preset.id) {
                    let path = root.join(relative);
                    if self.auto_candidate(preset.id, &path) {
                        return Some(path);
                    }
                }
            }
        }
        None
    }

    fn find_in(&self, dir: &Path, preset: &Preset) -> Option<PathBuf> {
        for name in preset.commands() {
            let path = dir.join(name);
            if self.platform == Platform::Windows {
                for ext in ["exe", "cmd", "bat", "com"] {
                    let candidate = path.with_extension(ext);
                    if self.auto_candidate(preset.id, &candidate) {
                        return Some(candidate);
                    }
                }
            } else if self.auto_candidate(preset.id, &path) {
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
        if id == "qoder"
            && (target.ends_with("Resources/app/bin/qoder")
                || target.ends_with("resources/app/bin/qoder")
                || target.ends_with("Qoder/bin/qoder.cmd"))
        {
            return false;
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
            "zcode" => ("ZCode", "zcode"),
            "traecli" => ("TRAE", "trae"),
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

fn override_key(id: &str) -> String {
    format!("STARS_BIN_{}", id.to_ascii_uppercase())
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
        "qoder" => &["Qoder.app/Contents/Resources/bin/qodercli"],
        "traecli" => &["TRAE.app/Contents/Resources/bin/traecli"],
        _ => &[],
    }
}
