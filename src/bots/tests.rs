use super::*;
use crate::session::Message;
use crate::{
    engine::Command,
    jobs::{Launch, Owner},
    store::Store,
};
use anyhow::bail;

fn fixture() -> Result<(tempfile::TempDir, Desk, mpsc::Receiver<Command>)> {
    let dir = tempfile::tempdir()?;
    let (tx, rx) = mpsc::sync_channel(32);
    let desk = Desk::init(Store::memory()?.0, dir.path().join("bots"), tx)?;
    desk.add("Scout", dir.path(), "codex", 0)?;
    desk.add("Atlas", dir.path(), "claude", 0)?;
    Ok((dir, desk, rx))
}
fn launch(rx: &mpsc::Receiver<Command>) -> Result<(i64, Launch)> {
    let Command::Launch(j) = rx.try_recv()? else {
        bail!("expected launch")
    };
    let Owner::Bot(key) = j.owner else {
        bail!("expected bot job")
    };
    Ok((key, j))
}
fn report(title: &str, text: &str) -> jobs::Event {
    jobs::Event::Message(Message {
        role: if title == "approval" {
            "approval"
        } else {
            "system"
        }
        .into(),
        title: title.into(),
        text: text.into(),
        elapsed_ms: None,
    })
}

#[test]
fn memory_is_isolated_checked_for_concurrent_edits_and_read_on_dispatch() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let old = memory::read(&desk.base, 1, Document::Memory)?;
    let changed = "测试前使用 cargo test";
    memory::save(&desk.base, 1, Document::Memory, &old, changed)?;
    assert!(memory::save(&desk.base, 1, Document::Memory, &old, "earlier draft").is_err());
    assert!(
        memory::save(
            &desk.base,
            1,
            Document::Memory,
            changed,
            "api_key=mock-secret-value"
        )
        .is_err()
    );
    assert_eq!(memory::read(&desk.base, 2, Document::Memory)?, old);
    assert!(desk.add("everyone", dir.path(), "codex", 0).is_err());
    assert!(desk.add("Unsafe", dir.path(), "shell", 0).is_err());
    desk.change(Change::Run(1, "检查仓库".into()))?;
    let (_, job) = launch(&rx)?;
    assert_eq!(job.root, dir.path().canonicalize()?);
    assert!(job.prompt.contains(changed) && job.prompt.contains("SOUL.md"));
    assert!(desk.change(Change::Run(1, "重复派发".into())).is_err());
    #[cfg(unix)]
    {
        let path = memory::directory(&desk.base, 1).join("MEMORY.md");
        std::fs::remove_file(&path)?;
        std::os::unix::fs::symlink(memory::directory(&desk.base, 2).join("SOUL.md"), &path)?;
        assert!(memory::read(&desk.base, 1, Document::Memory).is_err());
    }
    Ok(())
}

#[test]
fn invalid_last_crew_member_prevents_the_entire_batch() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    assert!(desk.add("Terminal", dir.path(), "shell", 0).is_err());
    desk.add_crew("Ship", vec![1, 2])?;
    desk.change(Change::Toggle(2, false))?;
    assert!(desk.group(1, "@everyone verify").is_err());
    assert!(rx.try_recv().is_err());
    assert!(desk.jobs(None)?.is_empty());
    assert!(desk.batches()?.is_empty());
    assert!(!desk.busy(1)?);
    Ok(())
}

#[test]
fn crew_mentions_inbox_and_aggregate_are_bound_to_job_and_session() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.add_crew("Ship", vec![1, 2])?;
    assert!(desk.group(1, "@Scout @Unknown check").is_err());
    assert!(rx.try_recv().is_err());
    desk.group(1, "@everyone 校验发布物")?;
    let (first, _) = launch(&rx)?;
    let (second, _) = launch(&rx)?;
    desk.job_event(first, jobs::Event::Started(71))?;
    desk.job_event(second, jobs::Event::Started(72))?;
    desk.job_event(first, report("question", "哪个版本？"))?;
    desk.job_event(second, report("approval", "人工检查命令"))?;
    assert_eq!(desk.jobs(None)?.iter().filter(|j| j.waiting()).count(), 2);
    assert!(desk.reply(second, "通过").is_err());
    desk.reply(first, "v0.6")?;
    assert!(matches!(rx.try_recv()?,Command::Reply(r) if r.session==71 && r.text=="v0.6"));
    assert!(desk.reply(first, "不能重复回复").is_err());
    desk.job_event(first, report("worker_done", "版本通过"))?;
    assert!(!desk.job_event(first, jobs::Event::Exited(1))?);
    desk.job_event(second, report("worker_done", "文档已核验"))?;
    let rollup = desk.batches()?.remove(0);
    assert!(
        !rollup.pending
            && rollup.summary.contains("2/2")
            && rollup.summary.contains("版本通过")
            && rollup.summary.contains("文档已核验")
    );
    desk.group(1, "@Atlas 只检查文档")?;
    let (_, job) = launch(&rx)?;
    assert_eq!(job.agent, "claude");
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn schedule_claims_once_skips_downtime_and_respects_pause() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.add_plan(1, "* * * * *", "执行日报", "")?;
    let due = desk.deadline()?.unwrap();
    assert!(desk.advance(due, false)?);
    assert!(!desk.advance(due, false)?);
    let (id, _) = launch(&rx)?;
    desk.job_event(id, report("worker_done", "成功"))?;
    desk.advance(due + 3600, true)?;
    assert!(rx.try_recv().is_err());
    assert_eq!(desk.deadline()?, Some(due + 3660));
    desk.change(Change::Toggle(1, false))?;
    assert!(desk.deadline()?.is_none());
    desk.change(Change::Toggle(1, true))?;
    desk.change(Change::Enable(1, false))?;
    assert!(desk.deadline()?.is_none());
    Ok(())
}

#[test]
fn trigger_filters_deduplicate_and_do_not_store_payload_or_inject_controls() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.add_plan(1, "event:github.ci", "分析失败", "repo-a")?;
    assert!(!desk.trigger("github.pr", "repo-a", 10)?);
    assert!(!desk.trigger("github.ci", "repo-b", 10)?);
    let data = "repo-a unique-hook-text \x1b[200~ api_key=example-value";
    assert!(desk.trigger("github.ci", data, 10)?);
    let (id, job) = launch(&rx)?;
    assert!(!job.prompt.contains('\x1b') && !job.prompt.contains("example-value"));
    assert!(!serde_json::to_string(&desk.snapshot()?)?.contains("unique-hook-text"));
    desk.job_event(id, report("worker_done", "已核验"))?;
    assert!(!desk.trigger("github.ci", data, 11)?);
    assert!(desk.trigger("github.ci", data, 72)?);
    Ok(())
}

#[test]
fn cli_and_restart_share_metadata_without_replaying_active_jobs() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let call = |args: &[&str]| {
        desk.cli(&jobs::Cli {
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: dir.path().into(),
            session: None,
            reply: mpsc::channel().0,
        })
    };
    call(&[
        "schedule",
        "add",
        "--bot",
        "Scout",
        "--cron",
        "0 9 * * 1-5",
        "--prompt",
        "日报",
    ])?;
    assert!(call(&["schedule", "list"])?.contains("日报"));
    call(&["bot", "run", "--bot", "1", "--prompt", "测试重启"])?;
    launch(&rx)?;
    let desk = Desk::init(desk.db, desk.base, desk.tx)?;
    assert_eq!(desk.jobs(None)?[0].state, "interrupted");
    assert_eq!(desk.plans()?.len(), 1);
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn native_approval_precedes_a_pending_question_and_never_authorizes_a_reply() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.change(Change::Run(1, "准备测试".into()))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(71))?;
    desk.job_event(id, report("heartbeat", "正在准备"))?;
    assert_eq!(desk.jobs(None)?[0].detail, "正在准备");
    for pending_first in [true, false] {
        if pending_first {
            desk.job_event(id, report("question", "使用哪个版本？"))?;
        }
        desk.job_event(id, report("approval", "请确认终端操作"))?;
        if !pending_first {
            desk.job_event(id, report("question", "使用哪个版本？"))?;
        }
        desk.job_event(id, report("heartbeat", "正在等待"))?;
        assert_eq!(desk.jobs(None)?[0].state, "approval");
        assert!(desk.reply(id, "v0.6").is_err());
        assert!(rx.try_recv().is_err());
        desk.job_event(id, report("approval_resolved", ""))?;
        assert_eq!(desk.jobs(None)?[0].state, "waiting");
        assert_eq!(desk.jobs(None)?[0].detail, "使用哪个版本？");
        desk.reply(id, "v0.6")?;
        assert!(matches!(rx.try_recv()?,Command::Reply(r) if r.session==71 && r.text=="v0.6"));
    }
    desk.job_event(id, report("approval", "下一项确认"))?;
    desk.job_event(id, report("approval_resolved", ""))?;
    assert_eq!(desk.jobs(None)?[0].state, "running");
    desk.job_event(id, report("worker_done", "完成"))?;
    assert!(!desk.job_event(id, report("approval_resolved", ""))?);
    Ok(())
}

#[test]
fn disabled_automation_manual_preview_and_archive_keep_their_boundaries() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.add_plan(1, "event:webhook", "只读检查", "")?;
    desk.change(Change::Enable(1, false))?;
    assert!(!desk.trigger("webhook", "a", 100)?);
    desk.change(Change::Fire(1))?;
    let (id, _) = launch(&rx)?;
    assert!(!desk.plan(1)?.enabled);
    desk.change(Change::Enable(1, true))?;
    desk.change(Change::Toggle(1, false))?;
    assert!(!desk.trigger("webhook", "b", 101)?);
    assert!(desk.change(Change::Fire(1)).is_err());
    assert!(desk.change(Change::Archive(1)).is_err());
    desk.job_event(id, jobs::Event::Exited(0))?;
    assert_eq!(desk.jobs(None)?[0].state, "closed");
    desk.add_crew("Release", vec![1, 2])?;
    assert!(desk.change(Change::Archive(1)).is_err());
    desk.change(Change::Disband(1))?;
    desk.change(Change::Archive(1))?;
    assert_eq!(desk.bots()?.len(), 1);
    assert!(desk.plans()?.is_empty());
    assert!(memory::read(&desk.base, 1, Document::Soul)?.contains("Scout"));
    assert_eq!(desk.jobs(None)?[0].bot, 1);
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn actor_routes_cli_to_session_and_publishes_final_snapshot() -> Result<()> {
    let (dir, desk, engine) = fixture()?;
    let (tx, requests) = mpsc::channel();
    let (ui, render) = async_channel::bounded(24);
    let task = thread::spawn(move || desk.serve(requests, &ui));
    let call = |args: &[&str]| -> Result<String> {
        let (reply, result) = mpsc::channel();
        tx.send(Request::Cli(jobs::Cli {
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: dir.path().into(),
            session: None,
            reply,
        }))?;
        result
            .recv_timeout(Duration::from_secs(3))?
            .map_err(anyhow::Error::msg)
    };
    call(&["bot", "create", "--name", "Radar", "--agent", "codex"])?;
    call(&[
        "schedule",
        "add",
        "--bot",
        "Radar",
        "--event",
        "webhook",
        "--match",
        "stars",
        "--prompt",
        "执行本地检查",
    ])?;
    tx.send(Request::Trigger("webhook".into(), "stars preflight".into()))?;
    let Command::Launch(j) = engine.recv_timeout(Duration::from_secs(3))? else {
        bail!("未派发到引擎")
    };
    let Owner::Bot(key) = j.owner else {
        bail!("任务归属不匹配")
    };
    assert!(j.prompt.contains("stars preflight"));
    tx.send(Request::Job(key, jobs::Event::Started(51)))?;
    tx.send(Request::Job(key, report("question", "检查范围？")))?;
    assert!(call(&["bot", "needs"])?.contains("检查范围？"));
    call(&[
        "bot",
        "reply",
        "--id",
        &key.to_string(),
        "--text",
        "仅检查测试",
    ])?;
    assert!(
        matches!(engine.try_recv()?,Command::Reply(r) if r.session==51 && r.owner==Owner::Bot(key) && r.text=="仅检查测试")
    );
    tx.send(Request::Job(key, report("worker_done", "检查完毕")))?;
    drop(tx);
    task.join().expect("actor joined")?;
    let mut last = None;
    while let Ok(Update::Bots(Event::Snapshot(snapshot))) = render.try_recv() {
        last = Some(snapshot);
    }
    let snapshot = last.context("缺少渲染快照")?;
    assert_eq!(snapshot.jobs.len(), 1);
    assert_eq!(snapshot.jobs[0].detail, "检查完毕");
    assert_eq!(snapshot.jobs[0].state, "done");
    Ok(())
}

#[test]
fn rejected_answer_restores_the_question_without_overriding_new_input() -> Result<()> {
    let (_dir, desk, rx) = fixture()?;
    desk.change(Change::Run(1, "准备测试".into()))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(71))?;
    desk.job_event(id, report("question", "使用哪个版本？"))?;
    desk.reply(id, "v1")?;
    let Command::Reply(reply) = rx.try_recv()? else {
        bail!("缺少答复")
    };
    assert_eq!(reply.owner, Owner::Bot(id));
    desk.job_event(id, jobs::Event::ReplyRejected(reply.question.clone()))?;
    assert_eq!(desk.jobs(None)?[0].detail, "使用哪个版本？");
    desk.reply(id, "v2")?;
    desk.job_event(id, report("question", "新的问题"))?;
    assert!(!desk.job_event(id, jobs::Event::ReplyRejected(reply.question))?);
    assert_eq!(desk.jobs(None)?[0].detail, "新的问题");
    Ok(())
}
