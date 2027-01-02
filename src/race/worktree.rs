//! Worktree identity, preparation at a single pinned commit and conservative cleanup.
use super::{
    Entry, Summary,
    storage::{entries, get},
};
use crate::{
    agents::is_agent,
    engine::Sender,
    jobs::{Launch, Owner},
    projects::{create_worktree_at, git, matches_worktree_path, run},
    redaction::redact,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub(super) fn git_text(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(run(git(dir).args(args))?
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}
pub(super) fn head(dir: &Path) -> Result<String> {
    git_text(dir, &["rev-parse", "--verify", "HEAD"])
}
pub(super) fn branch(dir: &Path) -> Result<String> {
    git_text(dir, &["symbolic-ref", "--short", "HEAD"]).context("请选择已提交的本地分支")
}
pub(super) fn verify_root(root: &Path) -> Result<()> {
    ensure!(
        root.is_absolute() && root.canonicalize()? == root,
        "项目目录已变化"
    );
    let top = git_text(root, &["rev-parse", "--show-toplevel"])?;
    ensure!(
        Path::new(&top).canonicalize()? == root,
        "请使用 Git 仓库根目录"
    );
    Ok(())
}
fn common(root: &Path) -> Result<PathBuf> {
    Ok(root
        .join(git_text(root, &["rev-parse", "--git-common-dir"])?)
        .canonicalize()?)
}
pub(super) fn check_entry(s: &Summary, e: &Entry) -> Result<String> {
    ensure!(e.has_worktree(), "工作树不可用");
    verify_root(&s.root)?;
    verify_root(&e.path)?;
    let slug = format!("race-{}-{}", s.id, e.agent);
    ensure!(
        e.path != s.root
            && matches_worktree_path(&s.root, &slug, &e.path)?
            && common(&s.root)? == common(&e.path)?
            && branch(&e.path)? == e.branch
            && e.branch == format!("wt/{slug}"),
        "工作树或 Agent 分支已变化，请手动检查"
    );
    let id = head(&e.path)?;
    git_text(&e.path, &["merge-base", "--is-ancestor", &s.base, &id])
        .context("Agent 分支不再基于原始提交")?;
    Ok(id)
}

fn validate(agents: &[String], prompt: &str) -> Result<()> {
    ensure!(
        (2..=5).contains(&agents.len())
            && agents.iter().collect::<HashSet<_>>().len() == agents.len()
            && agents
                .iter()
                .all(|a| is_agent(a) || crate::bots::assistant_id(a).is_some()),
        "请选择 2–5 个不同的 CLI Agent"
    );
    ensure!(
        !prompt.trim().is_empty()
            && prompt.len() <= 96 * 1024
            && !prompt.chars().any(|c| c.is_control() && c != '\n'),
        "请填写不含控制字符的对比任务"
    );
    Ok(())
}

fn prepare(
    db: &Connection,
    race: i64,
    root: &Path,
    base: &str,
    agent: &str,
) -> Result<Option<(i64, PathBuf)>> {
    db.execute(
        "INSERT INTO race_entry(race,agent,state) VALUES(?1,?2,'准备中')",
        params![race, agent],
    )?;
    let id = db.last_insert_rowid();
    let slug = format!("race-{race}-{agent}");
    match create_worktree_at(root, &slug, base) {
        Ok(wt) => {
            db.execute(
                "UPDATE race_entry SET path=?2,branch=?3,state='就绪' WHERE id=?1",
                params![id, wt.path.to_string_lossy(), wt.branch],
            )?;
            Ok(Some((id, wt.path)))
        }
        Err(err) => {
            db.execute(
                "UPDATE race_entry SET state=?2 WHERE id=?1",
                params![id, redact(&format!("创建失败 · {err:#}"))],
            )?;
            Ok(None)
        }
    }
}

pub(super) fn create(
    db: &Connection,
    tx: &Sender,
    root: PathBuf,
    agents: Vec<String>,
    prompt: String,
    profile: i64,
    parent: Option<i64>,
) -> Result<i64> {
    validate(&agents, &prompt)?;
    verify_root(&root)?;
    let base = head(&root).context("请先创建首个 Git 提交")?;
    let target = branch(&root)?;
    db.execute(
        "INSERT INTO race(root,branch,base) VALUES(?1,?2,?3)",
        params![root.to_str().context("项目路径需要 UTF-8")?, target, base],
    )?;
    let race = db.last_insert_rowid();
    // Prepare all worktrees at the SAME commit before launching any process.
    // A preparation failure is visible and never silently downgrades isolation.
    let mut ready = vec![];
    for agent in agents {
        if let Some((id, path)) = prepare(db, race, &root, &base, &agent)? {
            ready.push((id, path, agent));
        }
    }
    if ready.len() < 2 {
        db.execute(
            "UPDATE race_entry SET state='未派发 · 就绪不足两人' WHERE race=?1 AND state='就绪'",
            [race],
        )?;
        return Ok(race);
    }
    for (id, tree, agent) in ready {
        let launch = Launch {
            owner: Owner::Race(id),
            root: tree,
            agent,
            prompt: prompt.clone(),
            profile,
            parent,
        };
        db.execute(
            "UPDATE race_entry SET state='启动中',active=1 WHERE id=?1",
            [id],
        )?;
        if tx.send(crate::bots::route(&root, launch)).is_err() {
            db.execute(
                "UPDATE race_entry SET state='启动失败',active=0 WHERE id=?1",
                [id],
            )?;
        }
    }
    Ok(race)
}

fn remove_clean(db: &Connection, s: &Summary, e: &Entry) -> Result<()> {
    ensure!(!e.active, "运行中");
    check_entry(s, e)?;
    let active: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM launches WHERE root=?1 AND exit IS NULL)",
        [e.path.to_string_lossy()],
        |r| r.get(0),
    )?;
    ensure!(!active, "仍有活动会话");
    let status = git_text(
        &e.path,
        &[
            "status",
            "--porcelain",
            "--ignored",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?;
    ensure!(status.is_empty(), "含未提交、未跟踪或忽略文件");
    run(git(&s.root).args(["worktree", "remove", "--"]).arg(&e.path))?;
    Ok(())
}

pub(super) fn cleanup(db: &Connection, id: i64) -> Result<String> {
    let s = get(db, id)?;
    let mut clean = 0;
    let mut kept = 0;
    for e in entries(db, id)? {
        if Some(e.id) == s.winner || !e.has_worktree() {
            continue;
        }
        if remove_clean(db, &s, &e).is_ok() {
            clean += 1;
            db.execute(
                "UPDATE race_entry SET removed=1,state='已清理 · 保留分支' WHERE id=?1",
                [e.id],
            )?;
        } else {
            kept += 1;
        }
    }
    Ok(format!(
        "已移除 {clean} 个干净工作树，保留 {kept} 个运行中、有改动或需核查的工作树。所有分支均保留。"
    ))
}
