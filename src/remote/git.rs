//! Review immutable objects, then atomically advance exactly the reviewed ref.
//! Never stage, stash, force-push, or let a mobile client pass paths or git flags.
use super::*;
use crate::projects;
use serde_json::{Value, json};
use std::{io::Read, path::Path, process::Stdio};
fn output(root: &Path, args: &[&str]) -> Result<String> {
    let mut proc = projects::git(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut b = vec![];
    proc.stdout
        .take()
        .unwrap()
        .take(256 * 1024 + 1)
        .read_to_end(&mut b)?;
    let status = proc.wait()?;
    ensure!(b.len() <= 256 * 1024, "变更超过 256 KiB，请在工作台核对");
    ensure!(status.success(), "Git 操作失败，请检查仓库、分支及提交身份");
    String::from_utf8(b).context("包含非 UTF-8 文件，请在工作台核对")
}
fn stats(raw: &str) -> (usize, usize) {
    raw.lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            Some((
                p.next()?.parse::<usize>().ok()?,
                p.next()?.parse::<usize>().ok()?,
            ))
        })
        .fold((0, 0), |(a, d), (x, y)| {
            (a.saturating_add(x), d.saturating_add(y))
        })
}
pub(super) fn changes(path: &Path) -> (usize, usize) {
    output(
        path,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--numstat",
            "HEAD",
            "--",
        ],
    )
    .map(|s| stats(&s))
    .unwrap_or_default()
}
fn repository(db: &Store, id: i64) -> Result<PathBuf> {
    let path:String=db.0.query_row("SELECT root FROM session WHERE id=?1 AND root IN (SELECT root FROM current_project) AND NOT EXISTS (SELECT 1 FROM host_session WHERE session=?1)",[id],|r|r.get(0)).context("请连接目标项目所在的 starsd")?;
    let root = PathBuf::from(path);
    ensure!(root.canonicalize()? == root, "项目路径已变化");
    let top = output(&root, &["rev-parse", "--show-toplevel"])?;
    ensure!(
        Path::new(top.trim_end()).canonicalize()? == root,
        "仅支持 Git 仓库根目录"
    );
    Ok(root)
}
pub(super) fn review(db: &Store, id: i64, commit: Option<(&str, &str)>) -> Result<Value> {
    let root = repository(db, id)?;
    patch(&root, commit)
}
fn patch(root: &Path, commit: Option<(&str, &str)>) -> Result<Value> {
    let cmd = |args: &[&str]| output(root, args).map(|s| s.trim_end().to_owned());
    let branch = cmd(&["symbolic-ref", "HEAD"])?;
    let short = branch
        .strip_prefix("refs/heads/")
        .context("请切换到本地分支")?;
    let old = cmd(&["rev-parse", "--verify", "HEAD^{commit}"])?;
    let tree = cmd(&["write-tree"])?;
    let revision = digest(&format!("{branch}\n{old}\n{tree}"));
    let diff = |flag: &str| {
        output(
            root,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--no-color",
                flag,
                &old,
                &tree,
                "--",
            ],
        )
    };
    let paths = diff("--name-only")?;
    ensure!(
        !paths
            .lines()
            .any(|p| p.starts_with('"') || p.split('/').any(projects::sensitive)),
        "含敏感或特殊文件名，请在工作台核对"
    );
    let raw = diff("--numstat")?;
    ensure!(
        !raw.lines().any(|l| l.starts_with("-\t")),
        "含二进制文件，请在工作台核对"
    );
    let (added, deleted) = stats(&raw);
    let content = diff("--patch")?;
    let safe = redact(&content);
    if let Some((expected, message)) = commit {
        ensure!(
            revision == expected,
            "分支或暂存内容已变更，请重新核对 Diff"
        );
        ensure!(
            !content.is_empty() && content == safe,
            "暂存区为空或含脱敏内容，请回到工作台处理"
        );
        ensure!(
            !message.trim().is_empty()
                && message.len() <= 2048
                && !crate::redaction::sensitive(message),
            "提交说明无效或含敏感信息"
        );
        let dir = PathBuf::from(cmd(&["rev-parse", "--absolute-git-dir"])?);
        ensure!(
            ![
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-apply",
                "rebase-merge",
                "sequencer",
                "BISECT_LOG"
            ]
            .iter()
            .any(|p| dir.join(p).exists()),
            "请在工作台完成正在进行的 Git 操作"
        );
        let new = cmd(&["commit-tree", &tree, "-p", &old, "-m", message])?;
        ensure!(
            branch == cmd(&["symbolic-ref", "HEAD"])? && tree == cmd(&["write-tree"])?,
            "暂存内容或分支有变更，请重新核对"
        );
        cmd(&[
            "update-ref",
            "-m",
            "Stars Mobile commit",
            &branch,
            &new,
            &old,
        ])
        .context("分支有变更，已取消提交")?;
        return Ok(
            json!({"ok":true,"message":format!("已提交 {} · {}",short,&new[..8]),"commit":new}),
        );
    }
    Ok(
        json!({"ok":true,"message":"暂存区","diff":safe,"branch":short,"revision":revision,"added":added,"deleted":deleted}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_tree_is_the_only_tree_committed() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let git = |a: &[&str]| output(root, a);
        git(&["init", "-b", "test"])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.invalid"])?;
        git(&["commit", "--allow-empty", "-m", "base"])?;
        let stage = |value: &str| -> Result<()> {
            std::fs::write(root.join("a"), value)?;
            git(&["add", "a"])?;
            Ok(())
        };
        stage("first")?;
        let first = patch(root, None)?;
        stage("second")?;
        ensure!(
            patch(root, Some((first["revision"].as_str().unwrap(), "refuse"))).is_err(),
            "stale review"
        );
        let second = patch(root, None)?;
        std::fs::write(root.join("a"), "unstaged")?;
        patch(
            root,
            Some((second["revision"].as_str().unwrap(), "reviewed")),
        )?;
        assert_eq!(git(&["show", "HEAD:a"])?, "second");
        assert_eq!(std::fs::read_to_string(root.join("a"))?, "unstaged");
        std::fs::write(root.join(".env"), "TOKEN=dummy")?;
        git(&["add", "-f", ".env"])?;
        assert!(patch(root, None).is_err());
        Ok(())
    }
}
