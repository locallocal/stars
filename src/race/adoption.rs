//! Revalidate the approved revision and destination just before changing Git state.
use super::{
    Approval, Entry, Method, Summary,
    review::{Patch, inspect, pipe},
    storage::{entries, get},
    worktree::{branch, git_text, head, verify_root},
};
use crate::{
    projects::{git, run},
    redaction::redact,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::{
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
};

pub(super) fn github(root: &Path) -> Option<String> {
    let url = git_text(root, &["remote", "get-url", "--push", "--all", "origin"]).ok()?;
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|p| url.strip_prefix(p))?;
    let repo = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = repo.split_once('/')?;
    let valid = |s: &str| {
        !s.is_empty()
            && !s.starts_with(['.', '-'])
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    };
    (valid(owner) && valid(name)).then(|| repo.to_owned())
}

fn ready_to_adopt(s: &Summary) -> Result<()> {
    ensure!(s.winner.is_none(), "本次对比已有采纳方案");
    verify_root(&s.root)?;
    ensure!(
        head(&s.root)? == s.base && branch(&s.root)? == s.branch,
        "原分支或 HEAD 已变化，未执行采纳"
    );
    ensure!(
        git_text(
            &s.root,
            &[
                "status",
                "--porcelain",
                "--untracked-files=normal",
                "--ignore-submodules=none"
            ]
        )?
        .is_empty(),
        "原工作树存在未提交内容，请先处理"
    );
    let dir = PathBuf::from(git_text(&s.root, &["rev-parse", "--absolute-git-dir"])?);
    for marker in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "index.lock",
    ] {
        ensure!(!dir.join(marker).exists(), "原工作树正在执行其他 Git 操作");
    }
    Ok(())
}

// Build the exact reviewed patch against the original commit in a disposable
// index. No checkout, add, reset or stash in the user's or candidate's index.
fn reviewed_commit(s: &Summary, e: &Entry, p: &Patch, method: Method) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("review-index");
    let index_git = |args: &[&str]| {
        let mut cmd = git(&s.root);
        cmd.env("GIT_INDEX_FILE", &index).args(args);
        cmd
    };
    run(&mut index_git(&["read-tree", &s.base]))?;
    pipe(
        index_git(&["apply", "--cached", "--whitespace=nowarn", "-"]),
        &p.raw,
    )?;
    let tree = run(&mut index_git(&["write-tree"]))?;
    let preserve_history = method == Method::Merge;
    let parent = if preserve_history { &p.head } else { &s.base };
    if preserve_history && tree.trim() == git_text(&e.path, &["rev-parse", "HEAD^{tree}"])? {
        return Ok(p.head.clone());
    }
    git_text(
        &s.root,
        &[
            "commit-tree",
            tree.trim(),
            "-p",
            parent,
            "-m",
            &format!("Race #{} · {} · reviewed changes", s.id, e.agent),
        ],
    )
}

pub(super) struct PrCommands {
    pub(super) branch: String,
    pub(super) probe: Process,
    pub(super) push: Process,
    pub(super) open: Process,
}

pub(super) fn prepare_pr(s: &Summary, e: &Entry, commit: &str, repo: &str) -> Result<PrCommands> {
    ensure!(
        github(&s.root).as_deref() == Some(repo),
        "PR 目标仓库已变化"
    );
    let branch = format!("stars/race-{}-{}", s.id, e.agent);
    let title = format!("Race #{} · {}", s.id, e.agent);
    let gh = || {
        let mut cmd = Process::new("gh");
        crate::integrations::scrub(&mut cmd);
        cmd.current_dir(&s.root)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_HOST", "github.com")
            .stdin(Stdio::null());
        cmd
    };
    let mut probe = gh();
    probe.arg("--version");
    let mut push = git(&s.root);
    push.args([
        "push",
        "--porcelain",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "origin",
        &format!("{commit}:refs/heads/{branch}"),
    ]);
    let mut open = gh();
    open.args([
        "pr",
        "create",
        "--repo",
        repo,
        "--head",
        &branch,
        "--base",
        &s.branch,
        "--title",
        &title,
        "--body",
        &format!("Reviewed against {} in Stars.", s.base),
    ]);
    Ok(PrCommands {
        branch,
        probe,
        push,
        open,
    })
}

fn create_pr(s: &Summary, e: &Entry, commit: &str, repo: &str) -> Result<String> {
    let mut commands = prepare_pr(s, e, commit, repo)?;
    // Check availability before doing anything to the remote.
    ensure!(
        commands
            .probe
            .output()
            .context("需要安装 gh")?
            .status
            .success(),
        "gh 不可用"
    );
    run(&mut commands.push)?;
    let out = commands
        .open
        .output()
        .with_context(|| format!("已推送 {}，但 gh 未启动", commands.branch))?;
    ensure!(
        out.status.success(),
        "已推送 {}，但创建 PR 失败 · {}",
        commands.branch,
        redact(String::from_utf8_lossy(&out.stderr).trim())
    );
    Ok(redact(String::from_utf8_lossy(&out.stdout).trim()))
}

pub(super) fn adopt(db: &Connection, approval: &Approval) -> Result<String> {
    let s = get(db, approval.race)?;
    ready_to_adopt(&s)?;
    let entry = entries(db, s.id)?
        .into_iter()
        .find(|e| e.id == approval.entry)
        .context("该 Agent 未参与本次对比")?;
    let patch = inspect(&s, &entry)?;
    ensure!(
        !patch.raw.is_empty() && patch.review.problem.is_empty(),
        "无可安全采纳的差异"
    );
    ensure!(
        patch.review.revision == approval.revision,
        "预览后差异已变化，请刷新并重新确认"
    );
    let commit = reviewed_commit(&s, &entry, &patch, approval.method)?;
    ready_to_adopt(&s)?;
    let out = match approval.method {
        Method::Pr => create_pr(
            &s,
            &entry,
            &commit,
            approval.repo.as_deref().context("需要 GitHub origin")?,
        )?,
        method => {
            let flag = if method == Method::Merge {
                "--no-ff"
            } else {
                "--ff-only"
            };
            git_text(
                &s.root,
                &[
                    "merge",
                    flag,
                    "--no-autostash",
                    "--no-edit",
                    "--no-overwrite-ignore",
                    &commit,
                ],
            )?;
            format!(
                "{} · {}",
                method.name(),
                git_text(&s.root, &["rev-parse", "--short", "HEAD"])?
            )
        }
    };
    db.execute(
        "UPDATE race SET winner=?2,outcome=?3 WHERE id=?1",
        params![s.id, entry.id, out],
    )?;
    Ok(out)
}
