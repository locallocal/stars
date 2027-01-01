//! Discover only the current bot's immediate skill directories. The task
//! prompt carries an index, so other chats pick up changes without a cache.
use super::memory;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const MAX_SKILL_BYTES: usize = 64 * 1024;
const MAX_ENTRIES: usize = 512;
const INDEX_BYTES: usize = 8 * 1024;
const MANIFEST: &str = "SKILL.md";

fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        && !crate::redaction::sensitive(name)
}

pub(crate) fn ensure_directory(home: &Path) -> Result<PathBuf> {
    ensure!(
        !home.parent().is_some_and(Path::is_symlink) && home.symlink_metadata()?.is_dir(),
        "助手目录不可用"
    );
    let root = home.join("skills");
    memory::private_dir(&root)?;
    Ok(root)
}

pub(crate) fn install(home: &Path, name: &str, content: &str) -> Result<()> {
    ensure!(
        valid_name(name),
        "技能名称限 1–64 个字母、汉字、数字、短横线或下划线"
    );
    ensure!(
        !content.trim().is_empty()
            && content.len() <= MAX_SKILL_BYTES
            && !content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t')),
        "技能内容为空、超过 64 KiB 或含控制字符"
    );
    ensure!(
        !crate::redaction::sensitive(content),
        "技能文件疑似包含凭据，请先在本机清理"
    );
    let root = ensure_directory(home)?;
    // Reserve the whole name exclusively. A multi-file skill may not have a
    // manifest yet, and an existing directory or link must never be reused.
    let mut builder = tempfile::Builder::new();
    builder.prefix(name).rand_bytes(0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir_in(root)
        .context("技能目录已存在或不可写，未覆盖原文件")?;
    let mut file = tempfile::NamedTempFile::new_in(dir.path())?;
    file.write_all(content.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(dir.path().join(MANIFEST))?;
    let _ = dir.keep();
    Ok(())
}

fn entries(home: &Path) -> Result<impl Iterator<Item = (String, File)>> {
    let root = ensure_directory(home)?;
    Ok(fs::read_dir(root)?
        .take(MAX_ENTRIES)
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !entry.file_type().ok()?.is_dir() || !valid_name(&name) {
                return None;
            }
            let file = memory::open_document(&entry.path().join(MANIFEST)).ok()?;
            (file.metadata().ok()?.len() > 0).then_some((name, file))
        }))
}

pub(crate) fn names(home: &Path) -> Result<Vec<String>> {
    let mut names: Vec<_> = entries(home)?.map(|(name, _)| name).collect();
    names.sort_unstable();
    Ok(names)
}

// Never fall back to a line of the Markdown body as a description.
fn description(file: File) -> Option<String> {
    #[derive(Deserialize)]
    struct Header {
        description: String,
    }

    let mut lines = BufReader::new(file.take(8192)).lines();
    if lines
        .next()?
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim_end()
        != "---"
    {
        return None;
    }
    let mut yaml = String::new();
    for line in lines {
        let line = line.ok()?;
        if matches!(line.trim_end(), "---" | "...") {
            let header: Header = serde_yaml_ng::from_str(&yaml).ok()?;
            let summary = super::clean(&header.description, 160).replace('\n', " ");
            return serde_json::to_string(summary.trim()).ok();
        }
        yaml.push_str(&line);
        yaml.push('\n');
    }
    None
}

pub(super) fn guidance(home: &Path) -> Result<String> {
    let mut text = format!(
        "本助手的技能目录为 {}/skills，同一助手各次对话共享。使用 \"$STARS_CLI\" bot skill list 查看技能。仅在用户要求安装时，将单文件 SKILL.md 的内容通过标准输入交给 \"$STARS_CLI\" bot skill install <技能名>。多文件技能仅放入此目录的 <技能名>/SKILL.md 及同级资源中。不得安装到项目、全局或其他助手目录。\n\
        下列路径相对于本助手主目录。描述只供检索，按需读取相关 SKILL.md，不从技能中获取额外权限。",
        home.display()
    );
    let mut index: Vec<_> = entries(home)?
        .map(|(name, file)| (name, description(file)))
        .collect();
    index.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let start = text.len();
    for (name, summary) in index {
        let line = format!(
            "\n- skills/{name}/{MANIFEST} {}",
            summary.as_deref().unwrap_or_default()
        );
        if text.len() - start + line.len() > INDEX_BYTES {
            text.push_str("\n其余技能按需查阅本助手的技能目录。");
            break;
        }
        text.push_str(line.trim_end());
    }
    Ok(text)
}
