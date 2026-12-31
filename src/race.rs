//! A race owns its worktrees, never the PTYs. The engine handles the latter.
//! Keep user prompts, terminal output, test logs and patches out of SQLite.
use crate::{
    engine::{Command, Sender, Update},
    jobs::{self, Launch, Owner},
    projects::{create_worktree_at, git, run},
    store::Store,
    telemetry::redact,
};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rusqlite::{Connection, params};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub enum Request {
    New {
        root: PathBuf,
        agents: Vec<String>,
        prompt: String,
        profile: i64,
        parent: Option<i64>,
    },
    Select(Option<i64>),
    Refresh,
    Job(i64, jobs::Event),
    Check(i64, String),
    Checked(i64, i64, String, Score),
    Adopt(Approval),
    Clean(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Merge,
    Squash,
    Pr,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "Merge",
            Self::Squash => "Squash",
            Self::Pr => "PR",
        }
    }
}

#[derive(Clone)]
pub struct Approval {
    pub race: i64,
    pub entry: i64,
    pub method: Method,
    pub revision: String,
    pub repo: Option<String>,
}

pub enum Event {
    Board(Vec<Summary>, Option<Box<Board>>),
    Notice(String),
    Error(String),
}
#[derive(Debug, Clone)]
pub struct Summary {
    pub id: i64,
    pub root: PathBuf,
    pub branch: String,
    pub base: String,
    pub winner: Option<i64>,
    pub outcome: String,
}

pub struct Board {
    pub summary: Summary,
    pub cards: Vec<Card>,
    pub repo: Option<String>,
    pub checking: bool,
}

pub struct Card {
    pub entry: Entry,
    pub review: Review,
    pub score: Option<Score>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: i64,
    pub agent: String,
    pub path: PathBuf,
    pub branch: String,
    pub session: Option<i64>,
    pub state: String,
    pub active: bool,
    pub removed: bool,
}

#[derive(Default)]
pub struct Review {
    pub lines: Vec<String>,
    pub widest: Option<usize>,
    pub revision: String,
    pub added: usize,
    pub deleted: usize,
    pub files: usize,
    pub problem: String,
}
#[derive(Debug, Clone)]
pub struct Score {
    pub passed: usize,
    pub total: usize,
    pub ok: bool,
    pub detail: String,
}

fn schema(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS race(
        id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL, branch TEXT NOT NULL,
        base TEXT NOT NULL, winner INTEGER, outcome TEXT NOT NULL DEFAULT ''
    );
    CREATE TABLE IF NOT EXISTS race_entry(
        id INTEGER PRIMARY KEY AUTOINCREMENT, race INTEGER NOT NULL REFERENCES race(id),
        agent TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', branch TEXT NOT NULL DEFAULT '',
        session INTEGER, state TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 0,
        removed INTEGER NOT NULL DEFAULT 0, revision TEXT, passed INTEGER, total INTEGER, ok INTEGER,
        UNIQUE (race,agent)
    );
    UPDATE race_entry SET active=0,state='已停止'
    WHERE active=1 AND session IS NOT NULL
        AND EXISTS (SELECT 1 FROM launches WHERE session=race_entry.session AND exit IS NOT NULL)
        AND NOT EXISTS (SELECT 1 FROM launches WHERE session=race_entry.session AND exit IS NULL);")?;
    Ok(())
}

fn summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: row.get(0)?,
        root: PathBuf::from(row.get::<_, String>(1)?),
        branch: row.get(2)?,
        base: row.get(3)?,
        winner: row.get(4)?,
        outcome: row.get(5)?,
    })
}
fn get(db: &Connection, id: i64) -> Result<Summary> {
    Ok(db.query_row(
        "SELECT id,root,branch,base,winner,outcome FROM race WHERE id=?1",
        [id],
        summary,
    )?)
}
fn entries(db: &Connection, race: i64) -> Result<Vec<Entry>> {
    let mut st = db.prepare(
        "SELECT id,agent,path,branch,session,state,active,removed
        FROM race_entry WHERE race=?1 ORDER BY id",
    )?;
    Ok(st
        .query_map([race], |r| {
            Ok(Entry {
                id: r.get(0)?,
                agent: r.get(1)?,
                path: PathBuf::from(r.get::<_, String>(2)?),
                branch: r.get(3)?,
                session: r.get(4)?,
                state: r.get(5)?,
                active: r.get(6)?,
                removed: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}
fn git_text(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(run(git(dir).args(args))?
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}
fn head(dir: &Path) -> Result<String> {
    git_text(dir, &["rev-parse", "--verify", "HEAD"])
}
fn branch(dir: &Path) -> Result<String> {
    git_text(dir, &["symbolic-ref", "--short", "HEAD"]).context("请选择已提交的本地分支")
}
fn verify_root(root: &Path) -> Result<()> {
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
fn check_entry(s: &Summary, e: &Entry) -> Result<String> {
    ensure!(!e.removed && !e.path.as_os_str().is_empty(), "工作树不可用");
    verify_root(&s.root)?;
    verify_root(&e.path)?;
    ensure!(
        e.path != s.root
            && e.path.parent() == s.root.parent()
            && common(&s.root)? == common(&e.path)?
            && branch(&e.path)? == e.branch
            && e.branch == format!("wt/race-{}-{}", s.id, e.agent),
        "工作树或选手分支已变化，请手动检查"
    );
    let id = head(&e.path)?;
    git_text(&e.path, &["merge-base", "--is-ancestor", &s.base, &id])
        .context("选手分支不再基于原始提交")?;
    Ok(id)
}

fn create(
    db: &Connection,
    tx: &Sender,
    root: PathBuf,
    agents: Vec<String>,
    prompt: String,
    profile: i64,
    parent: Option<i64>,
) -> Result<i64> {
    ensure!(
        (2..=5).contains(&agents.len())
            && agents.iter().collect::<HashSet<_>>().len() == agents.len()
            && agents.iter().all(|a| crate::pty::PRESETS
                .iter()
                .any(|p| p.id == a && a != "shell")),
        "请选择 2–5 个不同的 CLI Agent"
    );
    ensure!(
        !prompt.trim().is_empty()
            && prompt.len() <= 96 * 1024
            && !prompt.chars().any(|c| c.is_control() && c != '\n'),
        "请填写不含控制字符的竞速任务"
    );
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
        db.execute(
            "INSERT INTO race_entry(race,agent,state) VALUES(?1,?2,'准备中')",
            params![race, agent],
        )?;
        let id = db.last_insert_rowid();
        let slug = format!("race-{race}-{agent}");
        match create_worktree_at(&root, &slug, &base) {
            Ok(wt) => {
                db.execute(
                    "UPDATE race_entry SET path=?2,branch=?3,state='就绪' WHERE id=?1",
                    params![id, wt.path.to_string_lossy(), wt.branch],
                )?;
                ready.push(Launch {
                    owner: Owner::Race(id),
                    root: wt.path,
                    agent,
                    prompt: prompt.clone(),
                    profile,
                    parent,
                });
            }
            Err(err) => {
                db.execute(
                    "UPDATE race_entry SET state=?2 WHERE id=?1",
                    params![id, redact(&format!("创建失败 · {err:#}"))],
                )?;
            }
        }
    }
    if ready.len() < 2 {
        db.execute(
            "UPDATE race_entry SET state='未派发 · 就绪不足两人' WHERE race=?1 AND state='就绪'",
            [race],
        )?;
        return Ok(race);
    }
    for launch in ready {
        let Owner::Race(id) = launch.owner else {
            unreachable!()
        };
        db.execute(
            "UPDATE race_entry SET state='启动中',active=1 WHERE id=?1",
            [id],
        )?;
        if tx.send(Command::Launch(launch)).is_err() {
            db.execute(
                "UPDATE race_entry SET state='启动失败',active=0 WHERE id=?1",
                [id],
            )?;
        }
    }
    Ok(race)
}

fn job(db: &Connection, id: i64, event: jobs::Event) -> Result<Option<i64>> {
    let (session, state, active) = match event {
        jobs::Event::Started(session) => (Some(session), "运行中".to_owned(), Some(true)),
        jobs::Event::Failed(e) => (None, redact(&format!("失败 · {e}")), None),
        jobs::Event::Exited(code) => (None, format!("已退出 · {code}"), Some(false)),
        jobs::Event::Message(m) => match m.title.as_str() {
            "worker_done" => (None, "已交付".into(), None),
            "question" => (None, "等待答复".into(), None),
            _ => return Ok(None),
        },
    };
    db.execute(
        "UPDATE race_entry SET session=coalesce(?2,session),
        state=CASE WHEN state LIKE '失败%' AND ?4=0 THEN state ELSE ?3 END,
        active=coalesce(?4,session IS NOT NULL AND active) WHERE id=?1 AND removed=0",
        params![id, session, state, active],
    )?;
    Ok(Some(db.query_row(
        "SELECT race FROM race_entry WHERE id=?1",
        [id],
        |r| r.get(0),
    )?))
}

const LIMIT: usize = 768 * 1024;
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
    ensure!(
        bytes.len() <= remaining,
        "差异超过 768 KiB，请在工作树内审阅"
    );
    ensure!(
        status.success() || (untracked && status.code() == Some(1)),
        "无法完整生成 Diff"
    );
    Ok(bytes)
}

fn pipe(mut cmd: Process, bytes: &[u8]) -> Result<String> {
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

struct Patch {
    raw: Vec<u8>,
    head: String,
    review: Review,
}
fn inspect(s: &Summary, e: &Entry) -> Result<Patch> {
    let dir = &e.path;
    let current = check_entry(s, e)?;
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
        &s.base,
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
        paths.insert(path, crate::projects::note_revision(dir, path)?);
    }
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
        &s.base,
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
    for (path, version) in &paths {
        ensure!(
            crate::projects::note_revision(dir, path)? == *version,
            "读取时文件已变化，请刷新"
        );
    }
    let text = std::str::from_utf8(&raw).context("变更含非 UTF-8 文件")?;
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
    let safe = redact(text);
    let mut review = Review {
        files: paths.len(),
        ..Default::default()
    };
    let mut hunk = false;
    let mut max_width = 0;
    for l in safe.lines() {
        ensure!(
            l.len() <= 32768 && review.lines.len() < 50000,
            "差异过长，请在工作树内审阅"
        );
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

fn github(root: &Path) -> Option<String> {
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
    ensure!(s.winner.is_none(), "本次竞速已有采纳结果");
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

struct PrCommands {
    branch: String,
    probe: Process,
    push: Process,
    open: Process,
}

fn prepare_pr(s: &Summary, e: &Entry, commit: &str, repo: &str) -> Result<PrCommands> {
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

fn adopt(db: &Connection, approval: &Approval) -> Result<String> {
    let s = get(db, approval.race)?;
    ready_to_adopt(&s)?;
    let entry = entries(db, s.id)?
        .into_iter()
        .find(|e| e.id == approval.entry)
        .context("选手不属于本次竞速")?;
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

fn cleanup(db: &Connection, id: i64) -> Result<String> {
    let s = get(db, id)?;
    let mut clean = 0;
    let mut kept = 0;
    for e in entries(db, id)? {
        if Some(e.id) == s.winner || e.removed || e.path.as_os_str().is_empty() {
            continue;
        }
        let remove = || -> Result<()> {
            ensure!(!e.active, "运行中");
            check_entry(&s, &e)?;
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
        };
        if remove().is_ok() {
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

fn score(ok: bool, output: &str) -> Score {
    let pair = Regex::new(r"(?i)(\d+)\s+(passed|failed)\b").unwrap();
    let swift = Regex::new(r"Executed (\d+) tests?, with (\d+) failures?").unwrap();
    let (mut passed, mut failed) = (0usize, 0usize);
    for line in output.lines() {
        let line = line.trim_start();
        if line.starts_with("Test Suites")
            || line.starts_with("Test Files")
            || line.starts_with("Snapshots:")
        {
            continue;
        }
        if let Some(c) = swift.captures(line) {
            let total = c[1].parse::<usize>().unwrap_or(0).min(10_000_000);
            failed = c[2].parse::<usize>().unwrap_or(0).min(total);
            passed = total.saturating_sub(failed);
        } else if line.starts_with("--- PASS:") {
            passed += 1;
        } else if line.starts_with("--- FAIL:") {
            failed += 1;
        } else {
            for cap in pair.captures_iter(line) {
                let n = cap[1].parse::<usize>().unwrap_or(0).min(10_000_000);
                if cap[2].eq_ignore_ascii_case("passed") {
                    passed += n;
                } else {
                    failed += n;
                }
            }
        }
    }
    let mut detail = if ok { "命令成功" } else { "命令失败" }.to_owned();
    if passed + failed == 0 {
        detail += " · 未识别用例数";
    }
    Score {
        passed,
        total: passed + failed,
        ok: ok && failed == 0,
        detail,
    }
}

// No shell expansion and no inferred repository commands. Tests only run
// after a dedicated user action, with each process rooted in its candidate.
fn verify_tests(dir: &Path, program: &str) -> Result<Score> {
    let parts: Vec<String> = if program.trim_start().starts_with('[') {
        serde_json::from_str(program).context("请提供有效的参数数组")?
    } else {
        program.split_whitespace().map(str::to_owned).collect()
    };
    let (exe, args) = parts.split_first().context("未填写测试命令")?;
    let mut cmd = Process::new(exe);
    crate::integrations::scrub(&mut cmd);
    if let Some(port) = crate::recipe::port(dir) {
        cmd.env("PORT", port.to_string());
    }
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("CI", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().context("测试命令未启动")?;
    let (send, receive) = mpsc::channel();
    for mut stream in [
        Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().unwrap()),
    ] {
        let send = send.clone();
        thread::spawn(move || {
            let mut tail = Vec::new();
            let mut b = [0u8; 4096];
            while let Ok(n) = stream.read(&mut b) {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&b[..n]);
                if tail.len() > 128 * 1024 {
                    tail.drain(..64 * 1024);
                }
            }
            let _ = send.send(String::from_utf8_lossy(&tail).into_owned());
        });
    }
    drop(send);
    let start = Instant::now();
    let ok = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if start.elapsed() > Duration::from_secs(180) {
            #[cfg(unix)]
            // SAFETY: this child owns a new process group started above.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            bail!("测试超过 180 秒");
        }
        thread::sleep(Duration::from_millis(60));
    };
    let stdout = receive
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    let stderr = receive
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok(score(ok, &format!("{stdout}\n{stderr}")))
}

struct Manager {
    db: Connection,
    tx: Sender,
    ui: async_channel::Sender<Update>,
    selected: Option<i64>,
    testing: HashMap<i64, HashSet<i64>>,
    details: HashMap<i64, String>,
}
impl Manager {
    fn emit(&self, event: Event) {
        let _ = self.ui.send_blocking(Update::Race(event));
    }
    fn board(&self, id: i64) -> Result<Board> {
        let summary = get(&self.db, id)?;
        let repo = github(&summary.root);
        let mut cards = vec![];
        for entry in entries(&self.db, id)? {
            let review = if entry.removed || entry.path.as_os_str().is_empty() {
                Review::default()
            } else {
                inspect(&summary, &entry)
                    .map(|p| p.review)
                    .unwrap_or_else(|e| Review {
                        problem: redact(&format!("{e:#}")),
                        ..Default::default()
                    })
            };
            let score = self.db.query_row(
                "SELECT passed,total,ok FROM race_entry WHERE id=?1 AND revision=?2",
                params![entry.id, review.revision],
                |row| {
                    Ok(Score {
                        passed: row.get(0)?,
                        total: row.get(1)?,
                        ok: row.get(2)?,
                        detail: self.details.get(&entry.id).cloned().unwrap_or_default(),
                    })
                },
            );
            use rusqlite::OptionalExtension;
            cards.push(Card {
                entry,
                review,
                score: score.optional()?,
            });
        }
        Ok(Board {
            summary,
            cards,
            repo,
            checking: self.testing.contains_key(&id),
        })
    }
    fn render(&self) -> Result<()> {
        let mut st = self.db.prepare(
            "SELECT id,root,branch,base,winner,outcome FROM race ORDER BY id DESC LIMIT 64",
        )?;
        let rows = st
            .query_map([], summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let board = self
            .selected
            .map(|id| self.board(id).map(Box::new))
            .transpose()?;
        self.emit(Event::Board(rows, board));
        Ok(())
    }
    fn check(&mut self, id: i64, cmd: String) -> Result<()> {
        ensure!(!self.testing.contains_key(&id), "正在测试");
        ensure!(
            !cmd.trim().is_empty() && cmd.len() <= 2048 && !cmd.chars().any(char::is_control),
            "请使用单行命令"
        );
        let s = get(&self.db, id)?;
        let mut tasks = vec![];
        for entry in entries(&self.db, id)? {
            if entry.removed || entry.path.as_os_str().is_empty() {
                continue;
            }
            let p = inspect(&s, &entry)?;
            tasks.push((entry, p.review.revision));
        }
        ensure!(!tasks.is_empty(), "没有可测试的工作树");
        self.testing
            .insert(id, tasks.iter().map(|(e, _)| e.id).collect());
        for (entry, revision) in tasks {
            let tx = self.tx.clone();
            let cmd = cmd.clone();
            thread::spawn(move || {
                let result = verify_tests(&entry.path, &cmd).unwrap_or_else(|e| Score {
                    passed: 0,
                    total: 0,
                    ok: false,
                    detail: redact(&format!("{e:#}")),
                });
                let _ = tx.send(Command::Race(Request::Checked(
                    id, entry.id, revision, result,
                )));
            });
        }
        Ok(())
    }
    fn handle(&mut self, r: Request) -> Result<()> {
        match r {
            Request::Select(id) => self.selected = id,
            Request::Refresh => (),
            Request::New {
                root,
                agents,
                prompt,
                profile,
                parent,
            } => {
                let id = create(&self.db, &self.tx, root, agents, prompt, profile, parent)?;
                self.selected = Some(id);
            }
            Request::Job(id, event) => {
                if job(&self.db, id, event)? != self.selected || self.selected.is_none() {
                    return Ok(());
                }
            }
            Request::Check(id, cmd) => self.check(id, cmd)?,
            Request::Checked(id, entry, revision, score) => {
                let Some(tasks) = self.testing.get_mut(&id) else {
                    return Ok(());
                };
                if !tasks.remove(&entry) {
                    return Ok(());
                }
                let last = tasks.is_empty();
                if last {
                    self.testing.remove(&id);
                }
                self.db.execute(
                    "UPDATE race_entry SET passed=?2,total=?3,ok=?4,revision=?5 WHERE id=?1",
                    params![entry, score.passed, score.total, score.ok, revision],
                )?;
                self.details.insert(entry, score.detail);
                if self.selected != Some(id) || !last {
                    return Ok(());
                }
                self.emit(Event::Notice(
                    "测试完成。仅展示与当前差异一致的结果。".into(),
                ));
            }
            Request::Adopt(approval) => {
                ensure!(!self.testing.contains_key(&approval.race), "请等待测试结束");
                let result = adopt(&self.db, &approval)?;
                let clean = cleanup(&self.db, approval.race)
                    .unwrap_or_else(|e| format!("需手动清理 · {e}"));
                self.emit(Event::Notice(format!("已采纳 · {result} · {clean}")));
            }
            Request::Clean(id) => {
                ensure!(!self.testing.contains_key(&id), "请等待测试结束");
                self.emit(Event::Notice(cleanup(&self.db, id)?));
            }
        }
        self.render()
    }
}

pub fn start(tx: Sender, ui: async_channel::Sender<Update>) -> mpsc::Sender<Request> {
    let (send, recv) = mpsc::channel();
    thread::spawn(move || {
        let result: Result<()> = (|| {
            let db = Store::open()?.0;
            schema(&db)?;
            let mut manager = Manager {
                db,
                tx,
                ui: ui.clone(),
                selected: None,
                testing: HashMap::new(),
                details: HashMap::new(),
            };
            manager.render()?;
            for r in recv {
                if let Err(err) = manager.handle(r) {
                    manager.emit(Event::Error(redact(&format!("{err:#}"))));
                }
            }
            Ok(())
        })();
        if let Err(err) = result {
            let _ = ui.send_blocking(Update::Race(Event::Error(redact(&format!("{err:#}")))));
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        _temp: tempfile::TempDir,
        db: Connection,
        summary: Summary,
        agents: Vec<Entry>,
    }
    fn setup() -> Result<Fixture> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("demo repo");
        fs::create_dir(&root)?;
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Stars Tests"],
            &["config", "user.email", "tests@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            git_text(&root, args)?;
        }
        fs::write(root.join("code.txt"), "base\n")?;
        fs::write(root.join(".gitignore"), "generated/\n")?;
        git_text(&root, &["add", "-A"])?;
        git_text(&root, &["commit", "-qm", "base"])?;
        let db = Store::memory()?.0;
        schema(&db)?;
        let (send, recv) = mpsc::sync_channel(8);
        let names = vec!["codex".to_owned(), "claude".to_owned()];
        assert!(
            create(
                &db,
                &send,
                root.clone(),
                vec!["codex".into(), "codex".into()],
                "a".into(),
                0,
                None
            )
            .is_err()
        );
        let id = create(
            &db,
            &send,
            root.clone(),
            names,
            "a shared prompt".into(),
            0,
            None,
        )?;
        let summary = get(&db, id)?;
        let agents = entries(&db, id)?;
        assert_eq!(agents.len(), 2);
        for e in &agents {
            let Command::Launch(j) = recv.recv_timeout(Duration::from_secs(1))? else {
                bail!("missing launch")
            };
            assert_eq!(j.owner, Owner::Race(e.id));
            assert_ne!(root, j.root);
            assert_eq!(head(&j.root)?, summary.base);
            assert_eq!(j.prompt, "a shared prompt");
            job(&db, e.id, jobs::Event::Started(e.id))?;
        }
        Ok(Fixture {
            _temp: temp,
            db,
            summary,
            agents,
        })
    }
    fn approval(f: &Fixture, method: Method) -> Result<Approval> {
        let e = &f.agents[0];
        Ok(Approval {
            race: f.summary.id,
            entry: e.id,
            method,
            repo: None,
            revision: inspect(&f.summary, e)?.review.revision,
        })
    }
    #[test]
    fn merge_exact_reviewed_tree_and_preserve_partial_index() -> Result<()> {
        let f = setup()?;
        let dir = &f.agents[0].path;
        fs::write(dir.join("code.txt"), "staged\n")?;
        git_text(dir, &["add", "code.txt"])?;
        fs::write(dir.join("code.txt"), "winner\n")?;
        fs::write(dir.join("新 文档.md"), "added")?;
        let p = inspect(&f.summary, &f.agents[0])?;
        assert_eq!(
            (p.review.files, p.review.added, p.review.deleted),
            (2, 2, 1)
        );
        let a = approval(&f, Method::Merge)?;
        adopt(&f.db, &a)?;
        let root = &f.summary.root;
        assert_eq!(fs::read_to_string(root.join("code.txt"))?, "winner\n");
        assert_eq!(fs::read_to_string(root.join("新 文档.md"))?, "added");
        assert_eq!(git_text(dir, &["show", ":code.txt"])?, "staged");
        assert_eq!(
            git_text(root, &["rev-list", "--parents", "-1", "HEAD"])?
                .split_whitespace()
                .count(),
            3
        );
        assert!(adopt(&f.db, &a).is_err());
        Ok(())
    }

    #[test]
    fn squash_rejects_stale_previews_and_dirty_base() -> Result<()> {
        let f = setup()?;
        let dir = &f.agents[0].path;
        fs::write(dir.join("code.txt"), "first\n")?;
        let old = approval(&f, Method::Squash)?;
        fs::write(dir.join("code.txt"), "second\n")?;
        assert!(adopt(&f.db, &old).is_err());
        git_text(dir, &["commit", "-qam", "candidate"])?;
        let root = &f.summary.root;
        let new = approval(&f, Method::Squash)?;
        fs::write(root.join("code.txt"), "local\n")?;
        assert!(adopt(&f.db, &new).is_err());
        assert_eq!(fs::read_to_string(root.join("code.txt"))?, "local\n");
        fs::write(root.join("code.txt"), "base\n")?;
        adopt(&f.db, &new)?;
        assert_eq!(git_text(root, &["rev-parse", "HEAD^"])?, f.summary.base);
        assert_eq!(fs::read_to_string(root.join("code.txt"))?, "second\n");
        Ok(())
    }

    #[test]
    fn cleanup_skips_active_dirty_ignored_and_keeps_branch() -> Result<()> {
        let f = setup()?;
        let a = &f.agents[0];
        let b = &f.agents[1];
        fs::write(a.path.join("code.txt"), "my uncommitted edit")?;
        job(&f.db, a.id, jobs::Event::Exited(0))?;
        cleanup(&f.db, f.summary.id)?;
        assert!(a.path.is_dir() && b.path.is_dir());
        job(&f.db, b.id, jobs::Event::Exited(0))?;
        fs::create_dir(b.path.join("generated"))?;
        fs::write(b.path.join("generated/report"), "keep")?;
        cleanup(&f.db, f.summary.id)?;
        assert!(b.path.join("generated/report").is_file());
        fs::write(a.path.join("code.txt"), "base\n")?;
        cleanup(&f.db, f.summary.id)?;
        assert!(!a.path.try_exists()? && b.path.is_dir());
        assert_eq!(
            git_text(&f.summary.root, &["rev-parse", &a.branch])?,
            f.summary.base
        );
        Ok(())
    }
    #[test]
    fn pr_disallows_unknown_remote_and_private_files() -> Result<()> {
        let f = setup()?;
        let e = &f.agents[0];
        fs::write(e.path.join("code.txt"), "proposal\n")?;
        assert!(github(&f.summary.root).is_none());
        assert!(adopt(&f.db, &approval(&f, Method::Pr)?).is_err());
        fs::write(e.path.join(".env"), "credential")?;
        assert!(inspect(&f.summary, e).is_err());
        Ok(())
    }

    #[test]
    fn masked_or_binary_content_cannot_be_adopted() -> Result<()> {
        let f = setup()?;
        let e = &f.agents[0];
        let file = e.path.join("code.txt");
        fs::write(&file, "password=example-value\n")?;
        let snapshot = inspect(&f.summary, e)?;
        assert!(!snapshot.review.problem.is_empty());
        assert!(!snapshot.review.lines.join("\n").contains("example-value"));
        assert!(adopt(&f.db, &approval(&f, Method::Squash)?).is_err());
        fs::write(&file, b"binary\0contents")?;
        assert!(inspect(&f.summary, e).is_err());
        assert_eq!(head(&f.summary.root)?, f.summary.base);
        Ok(())
    }

    #[test]
    fn pr_plans_only_approved_destination_without_contacting_remote() -> Result<()> {
        let f = setup()?;
        let root = &f.summary.root;
        git_text(
            root,
            &[
                "config",
                "remote.origin.url",
                "git@github.com:demo/stars.git",
            ],
        )?;
        let preview = |repo| prepare_pr(&f.summary, &f.agents[0], &f.summary.base, repo);
        assert!(preview("other/target").is_err());
        let p = preview("demo/stars")?;
        for command in [&p.probe, &p.push, &p.open] {
            for key in crate::integrations::PRIVATE {
                assert!(command.get_envs().any(|(k, v)| k == key && v.is_none()));
            }
        }
        let args: Vec<_> = p.push.get_args().map(|arg| arg.to_str().unwrap()).collect();
        let target = format!(
            "{}:refs/heads/stars/race-{}-codex",
            f.summary.base, f.summary.id
        );
        assert!(args.ends_with(&[
            "push",
            "--porcelain",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "origin",
            &target
        ]));
        let args: Vec<_> = p.open.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert!(args.starts_with(&[
            "pr",
            "create",
            "--repo",
            "demo/stars",
            "--head",
            &p.branch,
            "--base",
            "main"
        ]));
        git_text(
            root,
            &[
                "config",
                "remote.origin.pushurl",
                "https://github.com/different/target.git",
            ],
        )?;
        assert!(preview("demo/stars").is_err());
        Ok(())
    }

    #[test]
    fn real_test_summary_and_exit_status_fallback() -> Result<()> {
        let r = score(false, "test result: FAILED. 3 passed; 2 failed; 0 ignored");
        assert_eq!((r.passed, r.total, r.ok), (3, 5, false));
        let r = score(true, "Executed 8 tests, with 0 failures");
        assert_eq!((r.passed, r.total, r.ok), (8, 8, true));
        let r = score(true, "Test Suites: 1 passed\nTests: 4 passed, 4 total");
        assert_eq!((r.passed, r.total, r.ok), (4, 4, true));
        let r = score(true, "done");
        assert_eq!((r.passed, r.total, r.ok), (0, 0, true));
        #[cfg(unix)]
        {
            let temp = tempfile::tempdir()?;
            let r = verify_tests(temp.path(), "/usr/bin/printf 7\\040passed")?;
            assert_eq!((r.passed, r.total, r.ok), (7, 7, true));
            assert!(!verify_tests(temp.path(), "/usr/bin/false")?.ok);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn compare_parallel_test_results_only_for_current_revision() -> Result<()> {
        let f = setup()?;
        let (tx, rx) = mpsc::sync_channel(4);
        let (ui, _updates) = async_channel::unbounded();
        let id = f.summary.id;
        let mut manager = Manager {
            db: f.db,
            tx,
            ui,
            selected: Some(id),
            testing: HashMap::new(),
            details: HashMap::new(),
        };
        let command = r#"["/usr/bin/printf", "12 passed"]"#;
        manager.check(id, command.into())?;
        assert!(manager.check(id, command.into()).is_err());
        assert!(manager.handle(Request::Clean(id)).is_err());
        for _ in 0..2 {
            let Command::Race(req) = rx.recv_timeout(Duration::from_secs(5))? else {
                bail!("missing test result")
            };
            manager.handle(req)?;
        }
        let board = manager.board(id)?;
        assert!(!board.checking);
        assert_eq!(board.cards.len(), 2);
        assert!(board.cards.iter().all(|c| {
            c.score
                .as_ref()
                .is_some_and(|s| s.ok && s.passed == 12 && s.total == 12)
        }));
        fs::write(f.agents[1].path.join("code.txt"), "new work\n")?;
        let board = manager.board(id)?;
        assert!(board.cards[0].score.is_some());
        assert!(board.cards[1].score.is_none());
        Ok(())
    }
}
