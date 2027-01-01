use super::plan::validate_plan;
use super::*;
use crate::session::Message;
use crate::{
    engine::Command,
    jobs::{Launch, Owner},
    projects,
};
use anyhow::{Context, bail};
use jobs::Event as Job;
use std::time::Duration;

fn spec(json: &str) -> Dispatch {
    Dispatch {
        root: "/tmp".into(),
        agent: "codex".into(),
        goal: "审核变更".into(),
        parallel: 2,
        profile: 0,
        plan: (!json.is_empty()).then(|| json.into()),
    }
}
fn msg(kind: &str, body: &str) -> Job {
    Job::Message(Message {
        role: "system".into(),
        title: kind.into(),
        text: body.into(),
        ..Default::default()
    })
}

#[test]
fn rejects_bad_graphs_before_dispatch() {
    for bad in [
        "[]",
        r#"[{"id":"a","prompt":"a","after":["bad"]}]"#,
        r#"[{"id":"a","prompt":"a","after":["b"]},{"id":"b","prompt":"b","after":["a"]}]"#,
        r#"[{"id":"a","prompt":"a"},{"id":"a","prompt":"duplicate"}]"#,
        r#"[{"id":"../foo","prompt":"x"}]"#,
        r#"[{"id":"bad","agent":"shell","prompt":"x"}]"#,
        r#"[{"id":"a","prompt":"a","dependsOn":["typo"]}]"#,
    ] {
        assert!(validate_plan(bad, "codex").is_err(), "{bad}");
    }
}

#[test]
fn gates_freeze_dispatch_keep_revisions_and_never_implicitly_approve() -> Result<()> {
    let mut r = Run::new(
        1,
        spec(r#"[{"id":"release","prompt":"Publish release"},{"id":"other","prompt":"test"}]"#),
        "head".into(),
    )?;
    assert_eq!(r.next(), None);
    assert_eq!(r.tasks[0].stage, Stage::Gate);
    assert_eq!(r.tasks[1].stage, Stage::Queued);
    r.control(Control::Decision(
        "release".into(),
        Decision::Reject,
        "".into(),
    ))?;
    assert_eq!(r.next(), None);
    r.control(Control::Decision(
        "release".into(),
        Decision::Revise,
        "只做 dry-run".into(),
    ))?;
    assert_eq!(r.next(), None);
    r.control(Control::Decision(
        "release".into(),
        Decision::Approve,
        "".into(),
    ))?;
    assert_eq!(r.next(), Some(0));
    assert!(r.prompt(&r.tasks[0]).contains("只做 dry-run"));
    r.control(Control::Pause)?;
    assert_eq!(r.next(), None);
    r.control(Control::Resume)?;
    assert_eq!(r.next(), Some(0));
    r.control(Control::Cancel)?;
    assert!(r.control(Control::Resume).is_err());
    Ok(())
}

#[test]
fn heartbeat_cannot_complete_or_resume_a_worker() -> Result<()> {
    let mut run = Run::new(1, spec(r#"[{"id":"a","prompt":"test"}]"#), "head".into())?;
    run.tasks[0].stage = Stage::Starting;
    run.job(0, Job::Started(33))?;
    for body in [r#"{"progress":105}"#, "still working"] {
        run.job(0, msg("heartbeat", body))?;
        assert_eq!(run.tasks[0].stage, Stage::Running);
        assert_eq!(run.tasks[0].percent, 99);
    }
    run.job(0, msg("question", "need input"))?;
    run.job(0, msg("heartbeat", "10% reset"))?;
    assert_eq!(run.tasks[0].stage, Stage::Question);
    assert_eq!(run.tasks[0].note, "need input");
    assert_eq!(run.tasks[0].percent, 99);
    Ok(())
}

#[test]
fn question_blocks_until_human_decision_and_preserves_pty() -> Result<()> {
    let mut r = Run::new(
        1,
        spec(r#"[{"id":"a","prompt":"test"},{"id":"b","prompt":"check","after":["a"]}]"#),
        "head".into(),
    )?;
    r.tasks[0].stage = Stage::Starting;
    r.tasks[0].job = Some(17);
    r.job(0, Job::Started(33))?;
    r.job(0, msg("heartbeat", "47% API_KEY=secret"))?;
    assert_eq!(r.tasks[0].percent, 47);
    assert!(!serde_json::to_string(&r)?.contains("secret"));
    r.job(0, msg("question", "选择 A 或 B"))?;
    r.job(0, msg("worker_done", "cannot bypass gate"))?;
    assert_eq!(r.next(), None);
    let reply = r
        .control(Control::Decision(
            "a".into(),
            Decision::Approve,
            "选 B".into(),
        ))?
        .unwrap();
    assert_eq!(reply.session, 33);
    assert_eq!(reply.owner, Owner::Run(17));
    assert!(reply.text.contains("选 B"));
    r.job(0, Job::ReplyRejected(reply.question))?;
    assert_eq!(r.tasks[0].stage, Stage::Question);
    assert_eq!(r.tasks[0].note, "选择 A 或 B");
    assert!(!r.tasks[0].approved);
    let retry = r
        .control(Control::Decision(
            "a".into(),
            Decision::Approve,
            String::new(),
        ))?
        .unwrap();
    assert_eq!(retry.text, reply.text);
    r.job(0, msg("worker_done", "测试通过"))?;
    assert_eq!(r.next(), Some(1));
    assert!(r.prompt(&r.tasks[1]).contains("测试通过"));
    Ok(())
}

fn repo() -> Result<(tempfile::TempDir, PathBuf)> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?.join("repo");
    std::fs::create_dir(&root)?;
    projects::run(projects::git(&root).args(["init", "-q"]))?;
    projects::run(projects::git(&root).args([
        "-c",
        "user.name=Stars",
        "-c",
        "user.email=stars@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-q",
        "-m",
        "initial",
    ]))?;
    Ok((tmp, root))
}

fn launch(rx: &mpsc::Receiver<Command>) -> Result<(i64, Launch)> {
    let cmd = rx.recv_timeout(Duration::from_secs(2))?;
    if let Command::Launch(launch) = cmd
        && let Owner::Run(id) = launch.owner
    {
        return Ok((id, launch));
    }
    bail!("missing launch")
}

#[test]
fn two_worktrees_dispatched_before_completion_then_downstream_and_final_summary() -> Result<()> {
    let (_tmp, root) = repo()?;
    let (tx, rx) = mpsc::sync_channel(16);
    let s = Scheduler::open(Store::memory()?, tx)?;
    let run = s.create(Dispatch {
        root: root.clone(),
        ..spec("")
    })?;
    s.pump(run)?;
    let (owner, c) = launch(&rx)?;
    assert!(c.prompt.contains("stars run plan"));
    s.event(owner, Job::Started(101))?;
    let mut cli=jobs::Cli{cwd:c.root.clone(),args:vec!["run".into(),"plan".into(),"--run".into(),run.to_string(),"--json".into(),
        r#"[{"id":"a","prompt":"implement API"},{"id":"b","prompt":"implement UI"},{"id":"c","prompt":"test both","after":["a","b"]}]"#.into()],
        session:Some(999),reply:mpsc::channel().0};
    assert!(s.cli(&cli).is_err());
    cli.session = Some(101);
    s.cli(&cli)?;
    s.pump(run)?;
    let (a, first) = launch(&rx)?;
    let (b, second) = launch(&rx)?;
    assert!(rx.try_recv().is_err());
    assert_ne!(first.root, second.root);
    assert_ne!(first.root, root);
    let worktrees = Store::directory()?.join("worktrees");
    assert!(first.root.starts_with(&worktrees) && second.root.starts_with(&worktrees));
    assert!(first.root.join(".git").is_file() && second.root.join(".git").is_file());
    s.event(a, Job::Started(102))?;
    s.event(b, Job::Started(103))?;
    s.event(a, msg("worker_done", "completed API"))?;
    s.pump(run)?;
    assert!(rx.try_recv().is_err());
    s.event(b, msg("worker_done", "completed UI"))?;
    s.pump(run)?;
    let (last, worker) = launch(&rx)?;
    assert!(worker.prompt.contains("completed API") && worker.prompt.contains("completed UI"));
    s.event(last, Job::Started(104))?;
    s.event(last, msg("worker_done", "tests passed"))?;
    s.pump(run)?;
    assert_eq!(s.get(run)?.mode, Mode::Completed);
    assert!(matches!(rx.try_recv(), Ok(Command::Deliver(101, _, None))));
    Ok(())
}

#[test]
fn relaunch_requires_resume_reuses_tree_and_ignores_stale_exit() -> Result<()> {
    let (_tmp, root) = repo()?;
    let (tx, rx) = mpsc::sync_channel(8);
    let s = Scheduler::open(Store::memory()?, tx.clone())?;
    let run = s.create(Dispatch {
        root,
        ..spec(r#"[{"id":"test","prompt":"verify"}]"#)
    })?;
    s.pump(run)?;
    let (owner, start) = launch(&rx)?;
    s.event(owner, Job::Started(101))?;
    let s = Scheduler::open(s.db, tx)?;
    s.pump(run)?;
    assert_eq!(s.get(run)?.mode, Mode::Recovery);
    assert!(rx.try_recv().is_err());
    s.act(run, Control::Resume)?;
    s.pump(run)?;
    let (next, restart) = launch(&rx)?;
    assert_ne!(owner, next);
    assert_eq!(start.root, restart.root);
    s.event(next, Job::Started(102))?;
    s.event(owner, Job::Exited(0))?;
    assert_eq!(s.get(run)?.tasks[0].stage, Stage::Running);
    s.event(next, Job::Exited(0))?;
    assert_eq!(s.get(run)?.tasks[0].stage, Stage::Failed);
    Ok(())
}

#[test]
fn review_tracks_baseline_and_revalidates_a_line_before_delivery() -> Result<()> {
    let (_tmp, root) = repo()?;
    let (tx, rx) = mpsc::sync_channel(8);
    let s = Scheduler::open(Store::memory()?, tx)?;
    let run = s.create(Dispatch {
        root,
        ..spec(r#"[{"id":"api","prompt":"check API"}]"#)
    })?;
    s.pump(run)?;
    let (owner, worker) = launch(&rx)?;
    s.event(owner, Job::Started(102))?;
    let source = worker.root.join("example.rs");
    std::fs::write(&source, "first\nsecond\n")?;
    std::fs::write(worker.root.join(".env.private"), "never-include")?;
    projects::run(projects::git(&worker.root).args(["add", "example.rs"]))?;
    projects::run(projects::git(&worker.root).args([
        "-c",
        "user.name=Stars",
        "-c",
        "user.email=stars@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        "candidate",
    ]))?;
    let review = s.get(run)?.review("api")?;
    assert!(!review.lines.join("\n").contains("never-include"));
    let mark = review
        .marks
        .iter()
        .flatten()
        .find(|m| m.anchor.line == 2)
        .context("line 2")?;
    s.annotate(mark, "请补回归测试")?;
    assert!(
        matches!(rx.try_recv(),Ok(Command::Deliver(102,text,None)) if text.contains("example.rs")&&text.contains("second")&&text.contains("行 2"))
    );
    std::fs::write(&source, "first\nthird\n")?;
    assert!(s.annotate(mark, "不可过期投递").is_err());
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn malformed_dispatch_is_never_accepted_and_workers_cannot_grant_approvals() -> Result<()> {
    let (_tmp, root) = repo()?;
    let (tx, rx) = mpsc::sync_channel(8);
    let s = Scheduler::open(Store::memory()?, tx)?;
    let cli = |args: &[&str], session| jobs::Cli {
        cwd: root.clone(),
        args: args.iter().map(|s| s.to_string()).collect(),
        session,
        reply: mpsc::channel().0,
    };
    for cmd in [
        vec!["run", "dispatch", "--prompt", "audit", "--json"],
        vec!["run", "dispatch", "--prompt", "audit", "--jsno", "[]"],
        vec!["run", "dispatch", "--prompt", "audit", "--prompt", "other"],
        vec![
            "run",
            "dispatch",
            "--json",
            r#"[{"id":"api","prompt":"x","gate":"  "}]"#,
        ],
    ] {
        assert!(s.cli(&cli(&cmd, None)).is_err());
    }
    assert!(s.list(false)?.is_empty());
    let (id, _) = s.cli(&cli(
        &[
            "run",
            "dispatch",
            "--json",
            r#"[{"id":"api","prompt":"review","gate":"确认"}]"#,
        ],
        None,
    ))?;
    let id = id.unwrap();
    s.pump(id)?;
    let key = id.to_string();
    let args = [
        "run",
        "gate",
        "--run",
        &key,
        "--task",
        "api",
        "--decision",
        "approve",
    ];
    assert!(s.cli(&cli(&args, Some(99))).is_err());
    assert!(rx.try_recv().is_err());
    s.cli(&cli(&args, None))?;
    s.pump(id)?;
    let (owner, _) = launch(&rx)?;
    s.event(owner, Job::Started(99))?;
    assert!(s.cli(&cli(&["run", "status", &key], Some(99))).is_ok());
    assert!(s.cli(&cli(&["run", "status", &key], Some(100))).is_err());
    Ok(())
}

#[test]
fn a_full_command_queue_keeps_the_decision_open_for_retry() -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    let scheduler = Scheduler::open(Store::memory()?, tx.clone())?;
    let mut run = Run::new(
        0,
        spec(r#"[{"id":"test","prompt":"verify"}]"#),
        "base".into(),
    )?;
    run.tasks[0].stage = Stage::Starting;
    run.tasks[0].job = Some(17);
    run.job(0, Job::Started(101))?;
    run.job(0, msg("question", "选择 A 或 B"))?;
    let id = scheduler.insert(run)?;
    let answer = || Control::Decision("test".into(), Decision::Approve, "选 B".into());
    tx.try_send(Command::Dashboard).unwrap();
    assert!(scheduler.act(id, answer()).is_err());
    let saved = scheduler.get(id)?;
    assert_eq!(saved.tasks[0].stage, Stage::Question);
    assert!(!saved.tasks[0].approved);
    assert!(matches!(rx.try_recv()?, Command::Dashboard));
    scheduler.act(id, answer())?;
    assert!(
        matches!(rx.try_recv()?,Command::Reply(r) if r.owner==Owner::Run(17) && r.session==101)
    );
    assert_eq!(scheduler.get(id)?.tasks[0].stage, Stage::Running);
    Ok(())
}
