//! Presets and executable discovery for local and remote launchers.
pub(crate) mod icons;

#[cfg(unix)]
use portable_pty::CommandBuilder;
use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub color: u32,
}

impl Preset {
    const fn new(id: &'static str, name: &'static str, color: u32) -> Self {
        Self { id, name, color }
    }
}

pub const AGENTS: &[Preset] = &[
    Preset::new("agy", "Antigravity", 0x38bdf8),
    Preset::new("codex", "Codex", 0x34d399),
    Preset::new("claude", "Claude Code", 0xe87b4e),
    Preset::new("kimi", "Kimi Code", 0x818cf8),
    Preset::new("grok", "Grok", 0xe2e8f0),
    Preset::new("mcode", "MiniMax Code", 0xf43f5e),
    Preset::new("zcode", "ZCode", 0xa78bfa),
    Preset::new("qoder", "Qoder", 0x2dd4bf),
    Preset::new("traecli", "TRAE CLI", 0xfb923c),
    Preset::new("pi", "Pi", 0xfacc15),
];

pub const SHELL: Preset = Preset::new("shell", "Shell", 0x94a3b8);

/// Launchers include the shell. Automated tasks accept agents only.
pub fn programs() -> impl Iterator<Item = &'static Preset> {
    AGENTS.iter().chain(std::iter::once(&SHELL))
}

pub fn is_agent(id: &str) -> bool {
    AGENTS.iter().any(|preset| preset.id == id)
}

pub fn is_program(id: &str) -> bool {
    id == SHELL.id || is_agent(id)
}

pub fn search_path() -> Vec<PathBuf> {
    // Finder launches generally inherit only the system PATH. Preserve the
    // user's order, adding common tool locations and excluding relative paths
    // that could otherwise select a program shipped inside a repository.
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    #[cfg(unix)]
    {
        if let Some(home) = env::home_dir() {
            for bin in [
                ".local/bin",
                ".bun/bin",
                ".cargo/bin",
                ".volta/bin",
                ".npm-global/bin",
            ] {
                dirs.push(home.join(bin));
            }
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs.retain(|dir| dir.is_absolute());
    dirs
}

pub fn executable(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

pub fn resolve(id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if !is_program(id) {
        return None;
    }
    if let Some(path) = env::var_os(format!("STARS_BIN_{}", id.to_ascii_uppercase())) {
        let path = PathBuf::from(path);
        return executable(&path).then_some(path);
    }
    if id == "shell" {
        #[cfg(unix)]
        let shell = CommandBuilder::new_default_prog().get_shell();
        #[cfg(windows)]
        let shell = env::var_os("COMSPEC").unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".into());
        let path = PathBuf::from(shell);
        return executable(&path).then_some(path);
    }
    let aliases: &[&str] = match id {
        "qoder" => &["qodercli"],
        _ => &[],
    };
    for name in std::iter::once(id).chain(aliases.iter().copied()) {
        for dir in dirs {
            #[cfg(windows)]
            let candidates = ["exe", "cmd", "bat"].map(|ext| dir.join(name).with_extension(ext));
            #[cfg(unix)]
            let candidates = [dir.join(name)];
            if let Some(bin) = candidates.into_iter().find(|p| executable(p)) {
                return Some(bin);
            }
        }
    }
    None
}

pub fn available(id: &str) -> bool {
    resolve(id, &search_path()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launchers_are_ordered_and_reject_unknown_programs() {
        assert_eq!(
            programs().map(|p| p.id).collect::<Vec<_>>(),
            [
                "agy", "codex", "claude", "kimi", "grok", "mcode", "zcode", "qoder", "traecli",
                "pi", "shell"
            ]
        );
        assert!(!available("/bin/sh"));
        assert!(!available("shell; echo bad"));
        assert!(!executable(Path::new("codex")));
    }

    #[test]
    fn shell_is_interactive_only() {
        assert!(is_program(SHELL.id));
        assert!(!is_agent(SHELL.id));
        assert!(AGENTS.iter().all(|a| is_program(a.id) && is_agent(a.id)));
        assert!(!is_program("unknown"));
    }
}
