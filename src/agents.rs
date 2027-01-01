//! Presets and executable discovery for local and remote launchers.
mod discovery;
pub(crate) mod icons;
pub use discovery::{Discovery, SearchPath, bin_var, executable};

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub color: u32,
    commands: &'static [&'static str],
}

impl Preset {
    const fn new(commands: &'static [&'static str], name: &'static str, color: u32) -> Self {
        Self {
            id: commands[0],
            name,
            color,
            commands,
        }
    }

    /// The first name is also the stable Stars ID used in storage and IPC.
    pub fn commands(&self) -> &'static [&'static str] {
        self.commands
    }
}

// Both editions use one stable ID for settings, sessions and remote commands.
const QODER_COMMANDS: &[&str] = &["qoder", "qodercli", "qodercn", "qoderclicn", "qoder-cn"];
const QODER_CN_START: usize = 2;

pub const AGENTS: &[Preset] = &[
    Preset::new(&["agy"], "Antigravity", 0x38bdf8),
    Preset::new(&["codex"], "Codex", 0x34d399),
    Preset::new(&["claude"], "Claude Code", 0xe87b4e),
    Preset::new(&["kimi", "kimi-code"], "Kimi Code", 0x818cf8),
    Preset::new(&["grok"], "Grok", 0xe2e8f0),
    Preset::new(&["mcode"], "MiniMax Code", 0xf43f5e),
    Preset::new(&["zcode"], "ZCode", 0xa78bfa),
    Preset::new(QODER_COMMANDS, "Qoder", 0x2dd4bf),
    Preset::new(&["traecli"], "TRAE CLI", 0xfb923c),
    Preset::new(&["pi"], "Pi", 0xfacc15),
    Preset::new(&["gemini"], "Gemini CLI", 0x78a9ff),
    Preset::new(&["opencode"], "OpenCode", 0xb3b5bc),
    Preset::new(&["cursor-agent", "agent"], "Cursor CLI", 0xb6c6d6),
    Preset::new(&["qwen"], "Qwen Code", 0xb197fc),
    Preset::new(&["dsh"], "DeepSeek Harness", 0x7d93fa),
];

pub const SHELL: Preset = Preset::new(&["shell"], "Shell", 0x94a3b8);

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launchers_are_ordered_and_reject_unknown_programs() {
        assert_eq!(
            programs().map(|p| p.id).collect::<Vec<_>>(),
            [
                "agy",
                "codex",
                "claude",
                "kimi",
                "grok",
                "mcode",
                "zcode",
                "qoder",
                "traecli",
                "pi",
                "gemini",
                "opencode",
                "cursor-agent",
                "qwen",
                "dsh",
                "shell"
            ]
        );
        let search = SearchPath::new();
        assert!(search.resolve("/bin/sh", None).is_none());
        assert!(search.resolve("shell; echo bad", None).is_none());
        assert!(!executable(std::path::Path::new("codex")));
    }

    #[test]
    fn shell_is_interactive_only() {
        assert!(is_program(SHELL.id));
        assert!(!is_agent(SHELL.id));
        assert!(AGENTS.iter().all(|a| is_program(a.id) && is_agent(a.id)));
        assert!(!is_program("unknown"));
    }
}
