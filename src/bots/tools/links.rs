//! Only route known skill roots to the bot's own directory. Provider settings,
//! plugins, MCP tables and session logs always stay under its private home.
use super::config::folder;
use anyhow::{Result, ensure};
use std::{env, fs, io, os::unix::fs::symlink, path::Path};

pub(super) fn skills(home: &Path, agent: &str) -> Result<()> {
    let native = match agent {
        "codex" => Some(".codex"),
        "claude" => Some(".claude"),
        "opencode" => Some(".config/opencode"),
        "kimi" => Some(".kimi"),
        "pi" => Some(".pi/agent"),
        "qwen" => Some(".qwen"),
        "cursor-agent" => Some(".cursor"),
        _ => None,
    };
    for root in std::iter::once(".agents").chain(native) {
        let link = folder(home, root)?.join("skills");
        let target = "../".repeat(root.split('/').count()) + "skills";
        match symlink(&target, &link) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                ensure!(
                    fs::read_link(link).is_ok_and(|p| p == Path::new(&target)),
                    "助手的技能目录已被占用，请检查后再试"
                );
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

// Keep the selected account's existing sign-in where the provider stores it
// separately. Never read/copy credentials or link an entire provider directory.
// A bot-local login takes precedence, even after a provider rotates its tokens.
pub(super) fn login(home: &Path, agent: &str, profile: Option<&Path>) -> Result<()> {
    let (directory, variable, file) = match agent {
        "codex" => (".codex", "CODEX_HOME", "auth.json"),
        "claude" => (".claude", "CLAUDE_CONFIG_DIR", ".credentials.json"),
        "pi" => (".pi/agent", "PI_CODING_AGENT_DIR", "auth.json"),
        "qwen" => (".qwen", "", "oauth_creds.json"),
        "opencode" => (".local/share/opencode", "", "auth.json"),
        _ => return Ok(()),
    };
    let root = if let Some(profile) = profile {
        profile.join(directory)
    } else if !variable.is_empty()
        && let Some(dir) = env::var_os(variable)
    {
        dir.into()
    } else if let Some(dir) = env::home_dir() {
        dir.join(directory)
    } else {
        return Ok(());
    };
    let source = root.join(file);
    if !source.is_absolute()
        || !source.symlink_metadata().is_ok_and(|m| m.is_file())
        || !root.canonicalize().is_ok_and(|p| p == root)
    {
        return Ok(());
    }
    let dest = folder(home, directory)?.join(file);
    // Managed profiles move with the application data directory.
    let target = if let Some(base) = home.parent().and_then(Path::parent)
        && profile.is_some()
        && let Ok(relative) = source.strip_prefix(base)
    {
        Path::new(&"../".repeat(directory.split('/').count() + 2)).join(relative)
    } else {
        source
    };
    match symlink(&target, &dest) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = dest.symlink_metadata()?;
            ensure!(
                meta.is_file() || fs::read_link(dest).is_ok_and(|p| p == target),
                "助手配置目录或文件不安全"
            );
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
