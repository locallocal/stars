//! Bounded, read-only @ references. Called on the project worker, never in render.
use crate::{
    projects::{self, Snapshot},
    redaction,
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use std::{
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

fn permitted(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        && !redaction::sensitive(text)
}

fn mention(path: &str) -> String {
    if path
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '\\' | '\'' | '`' | '$' | ';' | '&' | '|'))
    {
        format!("@{}", serde_json::Value::String(path.to_owned()))
    } else {
        format!("@{path}")
    }
}

// Declarations only. This deliberately doesn't parse expressions or persist a
// source index. Go receivers and TS/JS arrow bindings are handled separately.
static DECL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?x)
    ^\s*(?:@\w+(?:\([^)]*\))?\s+)*
    (?:(?:pub(?:\([^)]*\))?|export|declare|default|abstract|open|public|private|protected|
        fileprivate|internal|override|final|static|async|unsafe|mutating|nonisolated|class|const)\s+)*
    (?:
        (?:func(?:\s+\([^)]*\))?|function\*?|fn|def|class|struct|enum|trait|union|protocol|
          typealias|type|interface|actor|extension)\s+(?P<decl>[\p{L}_$][\w$]*)
        |
        (?:let|var|const)\s+(?P<arrow>[\p{L}_$][\w$]*)\s*(?::[^=]+)?=\s*
           (?:async\s*)?(?:function\b|(?:<[^>]+>\s*)?(?:\([^)]*\)|\w+)\s*(?::[^=]+)?=>)
    )").expect("valid declaration grammar")
});

fn source(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "rs" | "swift" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyi" | "go"
    ) && !path.ends_with(".min.js")
        && !path.ends_with(".generated.ts")
        && !path.split('/').any(|part| {
            part.starts_with('.')
                || matches!(
                    part,
                    "target"
                        | "vendor"
                        | "node_modules"
                        | "Pods"
                        | "Carthage"
                        | "DerivedData"
                        | "build"
                        | "out"
                        | "dist"
                        | "generated"
                        | "__pycache__"
                        | "venv"
                        | "site-packages"
                )
        })
        && permitted(path)
}

/// Search recently changed files first, followed by the project's normal order.
pub fn symbols(project: &Snapshot, query: &str) -> Vec<String> {
    let mut out = vec![];
    let mut budget = 2 * 1024 * 1024;
    let query = query.trim().trim_start_matches('@');
    if query.len() > 160 || project.root.canonicalize().ok().as_ref() != Some(&project.root) {
        return out;
    }
    let query = query.to_lowercase();
    let mut seen = std::collections::HashSet::new();
    let paths = project
        .changes
        .iter()
        .filter(|c| c.status != "D" && !c.binary)
        .map(|c| &c.path)
        .chain(project.files.iter());
    for path in paths
        .filter(|p| source(p) && seen.insert(p.as_str()))
        .take(160)
    {
        if budget == 0 {
            break;
        }
        let Some(contents) = projects::source_text(&project.root, path, &mut budget) else {
            continue;
        };
        let match_path = path.to_lowercase().contains(&query);
        for (ix, line) in contents.lines().enumerate() {
            if line.len() > 1024 {
                continue;
            }
            let Some(caps) = DECL.captures(line) else {
                continue;
            };
            let Some(name) = caps.name("decl").or_else(|| caps.name("arrow")) else {
                continue;
            };
            let name = name.as_str();
            if (match_path || name.to_lowercase().contains(&query))
                && name.len() <= 120
                && permitted(name)
            {
                out.push(format!("{}:{} ({name})", mention(path), ix + 1));
                if out.len() == 12 {
                    return out;
                }
            }
        }
    }
    out
}

/// Absolute paths are for explicitly dropped files only. A typed/relative
/// reference cannot escape the project, even through a directory symlink.
/// Return a path token, never read, copy or cache the attachment body.
pub fn reference(root: &Path, path: &Path) -> Result<String> {
    let root = root.canonicalize().context("项目目录不可用")?;
    ensure!(root.is_dir(), "项目目录不可用");
    let mut file = if path.is_absolute() {
        PathBuf::new()
    } else {
        root.clone()
    };
    for part in path.components() {
        match part {
            Component::Normal(name) => {
                let s = name.to_str().context("路径需要 UTF-8 编码")?;
                ensure!(
                    !projects::sensitive(s) && permitted(s),
                    "不可引用敏感文件或非常规路径"
                );
                file.push(name);
                let meta = file.symlink_metadata().context("文件路径无效或不可访问")?;
                ensure!(!meta.is_symlink(), "不允许引用符号链接");
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(meta.file_attributes() & 0x400 == 0, "不可引用重解析点");
                }
            }
            Component::CurDir => (),
            Component::RootDir | Component::Prefix(_) if path.is_absolute() => file.push(part),
            _ => anyhow::bail!("文件路径越界"),
        }
    }
    ensure!(file.is_file(), "只支持普通文件");
    let actual = file.canonicalize()?;
    ensure!(
        path.is_absolute() || actual.starts_with(&root),
        "文件路径越界"
    );
    #[cfg(unix)]
    ensure!(
        ![
            "/etc",
            "/private/etc",
            "/private/var/db",
            "/proc",
            "/sys",
            "/dev",
            "/System"
        ]
        .iter()
        .any(|prefix| actual.starts_with(prefix)),
        "不可引用系统文件"
    );
    let ext = actual
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        !matches!(
            ext.as_str(),
            "command"
                | "sh"
                | "zsh"
                | "bash"
                | "fish"
                | "exe"
                | "scr"
                | "cmd"
                | "bat"
                | "com"
                | "ps1"
                | "scpt"
                | "lnk"
                | "vbs"
                | "pkg"
                | "desktop"
        ),
        "不允许引用可执行脚本或程序"
    );
    let display = actual.strip_prefix(&root).unwrap_or(&actual);
    let raw = display.to_str().context("路径需要 UTF-8 编码")?;
    ensure!(
        raw.len() <= 4096 && permitted(raw),
        "文件名过长或包含敏感信息"
    );
    Ok(mention(raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn declarations_are_filtered_and_bounded() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let mut p = Snapshot {
            root: root.clone(),
            ..Default::default()
        };
        for (file, code) in [
            (
                "Main.swift",
                "@MainActor public final class MyClass {\n private func save() {}",
            ),
            ("lib.rs", "// fn fake()\npub(crate) async fn run() {}"),
            (
                "api.ts",
                "export const launch = async (data: string) => true;\ninterface Model {}",
            ),
            ("lib.py", "class Event:\n    async def process(self): pass"),
            ("main.go", "type Bag struct {}\nfunc (b *Bag) Serve() {}"),
            ("vendor/skip.rs", "fn skipped() {}"),
            (".secret.rs", "fn hidden() {}"),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, code)?;
            p.files.push(file.to_string());
        }
        let items = symbols(&p, "");
        assert_eq!(items.len(), 9, "{items:?}");
        assert_eq!(symbols(&p, "@myclass"), ["@Main.swift:1 (MyClass)"]);
        assert_eq!(symbols(&p, "RUN"), ["@lib.rs:2 (run)"]);
        assert!(items.contains(&"@api.ts:1 (launch)".into()));
        assert!(items.contains(&"@main.go:2 (Serve)".into()));
        assert!(items.contains(&"@lib.py:2 (process)".into()));
        fs::write(root.join("lib.py"), "def dispatch(): pass\n".repeat(20))?;
        assert_eq!(symbols(&p, "dispatch").len(), 12);
        Ok(())
    }
    #[test]
    fn references_keep_explicit_external_paths_without_following_links() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("project");
        fs::create_dir(&root)?;
        let outside = root.parent().unwrap().join("sample.pdf");
        fs::write(&outside, b"sample")?;
        for name in ["my image.png", ".env", "bad.command"] {
            fs::write(root.join(name), b"sample")?;
        }
        assert_eq!(
            reference(&root, &outside)?,
            format!("@{}", outside.display())
        );
        assert_eq!(
            reference(&root, Path::new("my image.png"))?,
            r#"@"my image.png""#
        );
        for name in ["../sample.pdf", ".env", "bad.command"] {
            assert!(reference(&root, Path::new(name)).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("note.txt"))?;
            assert!(reference(&root, Path::new("note.txt")).is_err());
        }
        Ok(())
    }
}
