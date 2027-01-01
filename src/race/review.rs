//! Bounded, stable worktree previews. Only a reviewed patch may be adopted.
use super::{
    Entry, Review, Summary,
    worktree::{check_entry, head},
};
use crate::{
    projects::{candidate_revision, git},
    redaction::redact,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
    process::{Command as Process, Stdio},
    thread,
};

const LIMIT: usize = 768 * 1024;
const TOO_LARGE: &str = "差异超过 768 KiB，请在工作树内审阅";
fn patch_output(mut cmd: Process, untracked: bool, remaining: usize) -> Result<Vec<u8>> {
    // Binary-file and submodule diagnostics in a textual patch are localized.
    cmd.env("LC_ALL", "C");
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut bytes = vec![];
    let result = child
        .stdout
        .take()
        .context("无法读取变更")?
        .take(remaining as u64 + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > remaining {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    ensure!(bytes.len() <= remaining, TOO_LARGE);
    ensure!(
        status.success() || (untracked && status.code() == Some(1)),
        "无法完整生成 Diff"
    );
    Ok(bytes)
}

pub(super) fn pipe(mut cmd: Process, bytes: &[u8]) -> Result<String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().context("Git 输入不可用")?;
    // The child may emit a long diagnostic before consuming the entire patch.
    let (out, write) = thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(bytes));
        (child.wait_with_output(), writer.join())
    });
    let out = out?;
    ensure!(
        out.status.success(),
        "Git 操作失败 · {}",
        redact(String::from_utf8_lossy(&out.stderr).trim())
    );
    write.map_err(|_| anyhow::anyhow!("未完成 Git 输入"))??;
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

pub(super) struct Patch {
    pub(super) raw: Vec<u8>,
    pub(super) head: String,
    pub(super) review: Review,
}

pub(super) fn inspect(s: &Summary, e: &Entry) -> Result<Patch> {
    let dir = &e.path;
    let current = check_entry(s, e)?;
    let (raw, files) = collect_patch(dir, &s.base)?;
    let mut review = render(&raw, files)?;
    let mut hash = git(dir);
    hash.args(["hash-object", "--stdin"]);
    review.revision = format!("{}:{}", current, pipe(hash, &raw)?);
    ensure!(head(dir)? == current, "检查时分支已变化，请刷新");
    Ok(Patch {
        raw,
        head: current,
        review,
    })
}

fn collect_patch(dir: &Path, base: &str) -> Result<(Vec<u8>, usize)> {
    // Limit discovery too. A generated directory can hold millions of names
    // before the per-file guards below can reject it.
    let discover = |args: &[&str]| -> Result<String> {
        let mut cmd = git(dir);
        cmd.args(args);
        String::from_utf8(patch_output(cmd, false, LIMIT)?).context("文件名含非 UTF-8 字节")
    };
    let files = discover(&[
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--name-only",
        "-z",
        base,
        "--",
    ])?;
    let other = discover(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut paths = HashMap::new();
    for path in files
        .split_terminator('\0')
        .chain(other.split_terminator('\0'))
    {
        ensure!(
            !paths.contains_key(path)
                && paths.len() < 200
                && !path.ends_with('/')
                && !path.chars().any(char::is_control),
            "变更过多、路径异常或存在嵌套仓库"
        );
        paths.insert(path, candidate_revision(dir, path)?);
    }
    let raw = diff(dir, base, &files, &other)?;
    for (path, version) in &paths {
        ensure!(
            candidate_revision(dir, path)? == *version,
            "读取时文件已变化，请刷新"
        );
    }
    Ok((raw, paths.len()))
}

fn diff(dir: &Path, base: &str, files: &str, other: &str) -> Result<Vec<u8>> {
    let mut diff = git(dir);
    diff.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--no-color",
        "--full-index",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        base,
        "--",
    ]);
    let mut raw = if files.is_empty() {
        vec![]
    } else {
        // Restrict generation to the paths that passed the preview guards.
        diff.args(files.split_terminator('\0'));
        patch_output(diff, false, LIMIT)?
    };
    for path in other.split_terminator('\0') {
        let mut cmd = git(dir);
        cmd.args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--full-index",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--",
            "/dev/null",
            path,
        ]);
        raw.extend(patch_output(cmd, true, LIMIT - raw.len())?);
    }
    Ok(raw)
}

fn render(raw: &[u8], files: usize) -> Result<Review> {
    let text = std::str::from_utf8(raw).context("变更含非 UTF-8 文件")?;
    ensure!(
        !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            && !text.lines().any(|l| l.starts_with("Binary files ")
                || l.contains(" mode 120000")
                || l.contains(" mode 160000")
                || l.starts_with("Submodule ")),
        "含二进制、软链或子模块，请转到工作树处理"
    );
    // The patch reader caps all files together. Keep every row of accepted
    // patches, including generated lines. A placeholder can expand the text.
    let safe = redact(text);
    ensure!(safe.len() <= LIMIT, TOO_LARGE);
    let mut review = Review {
        files,
        ..Default::default()
    };
    let mut hunk = false;
    let mut max_width = 0;
    for l in safe.lines() {
        if l.starts_with("diff --git ") {
            hunk = false;
        }
        if l.starts_with("@@ ") {
            hunk = true;
        }
        if hunk && l.starts_with('+') {
            review.added += 1;
        }
        if hunk && l.starts_with('-') {
            review.deleted += 1;
        }
        let line = l.replace('\t', "    ");
        let width = unicode_width::UnicodeWidthStr::width(line.as_str());
        if width > max_width {
            max_width = width;
            review.widest = Some(review.lines.len());
        }
        review.lines.push(line);
    }
    if safe != text {
        review.problem = "疑似敏感内容已遮盖，请在工作树核实后手动采纳".into();
    }
    Ok(review)
}
