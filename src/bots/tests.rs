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
    let desk = Desk::init(
        Store::memory()?.0,
        dir.path().canonicalize()?.join("bots"),
        tx,
    )?;
    desk.db.execute(
        "INSERT INTO project(root,workspace,seen) VALUES(?1,1,1)",
        [dir.path().canonicalize()?.to_string_lossy()],
    )?;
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
        ..Default::default()
    })
}

fn reviewer(_root: &std::path::Path, soul: &str, goal: &str) -> Change {
    Change::Create {
        name: " 审查员 ".into(),
        host: None,
        agent: "codex".into(),
        profile: 0,
        template: "review".into(),
        soul: Some(soul.into()),
        goal: goal.into(),
    }
}

#[test]
fn desktop_creation_reports_each_result_and_never_runs_a_suggestion() -> Result<()> {
    let (dir, desk, engine) = fixture()?;
    let create = reviewer(dir.path(), "只读核对变更", "检查今天的提交");
    let (tx, requests) = mpsc::channel();
    let (ui, render) = async_channel::unbounded();
    tx.send(Request::Change(create.clone()))?;
    tx.send(Request::Change(create))?;
    drop(tx);
    desk.serve(requests, &ui)?;
    assert!(matches!(
        render.try_recv()?,
        Update::Bots(Event::Snapshot(_))
    ));
    let Update::Bots(Event::Created(Ok(bot))) = render.try_recv()? else {
        bail!("expected successful creation");
    };
    assert_eq!(bot.name, "审查员");
    assert!(!bot.is_project());
    assert_eq!(bot.profile, 0);
    assert_eq!(bot.template, "review");
    assert_eq!(bot.goal, "检查今天的提交");
    assert_eq!(
        memory::read(&memory::scope(&desk.base, 1, None), bot.id, Document::Soul)?,
        "# 审查员\n\n只读核对变更\n"
    );
    assert!(
        matches!(render.try_recv()?, Update::Bots(Event::Snapshot(data)) if data.bots.len() == 3)
    );
    assert!(
        matches!(render.try_recv()?, Update::Bots(Event::Created(Err(e))) if e.contains("名称重复"))
    );
    assert!(
        matches!(render.try_recv()?, Update::Bots(Event::Snapshot(data)) if data.bots.len() == 3)
    );
    let desk = Desk::init(desk.db, desk.base, desk.tx)?;
    let saved = desk.bot(bot.id)?;
    assert_eq!(saved.goal, bot.goal);
    assert_eq!(saved.template, bot.template);
    let listing = serde_json::to_value(&saved)?;
    assert!(listing.get("goal").is_none() && listing.get("template").is_none());
    assert!(desk.plans()?.is_empty() && desk.jobs()?.is_empty() && engine.try_recv().is_err());
    desk.change(Change::Run(
        bot.id,
        "仅检查说明".into(),
        dir.path().canonicalize()?,
    ))?;
    let (_, job) = launch(&engine)?;
    assert!(job.prompt.contains("只读核对变更") && job.prompt.contains("仅检查说明"));
    assert!(!job.prompt.contains(&bot.goal));
    Ok(())
}

#[test]
fn invalid_templates_create_neither_records_nor_files() -> Result<()> {
    let (dir, desk, _) = fixture()?;
    for (soul, goal) in [
        ("api_key=mock-secret-value", "检查"),
        ("检查", "api_key=mock-secret-value"),
        ("检查", "不允许\x1b"),
        (&"x".repeat(32768), "检查"),
        ("检查", &"x".repeat(16385)),
    ] {
        assert!(desk.change(reviewer(dir.path(), soul, goal)).is_err());
    }
    assert!(desk.add("Scout2", dir.path(), "codex", 999).is_err());
    assert_eq!(desk.bots()?.len(), 2);
    assert!(!memory::directory(&memory::scope(&desk.base, 1, None), 3).exists());
    assert!(desk.bot(1)?.goal.is_empty());
    Ok(())
}

#[test]
fn failed_commit_cleans_up_only_the_new_directory_and_allows_retry() -> Result<()> {
    let (dir, desk, _) = fixture()?;
    let occupied = memory::directory(&memory::scope(&desk.base, 1, None), 3);
    std::fs::create_dir(&occupied)?;
    std::fs::write(occupied.join("SOUL.md"), "保留")?;
    // Fail after the memory files have been written, at SQL commit.
    desk.db.execute_batch(
        "CREATE TABLE blocked(id INTEGER REFERENCES bot_config(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER reject_creation AFTER INSERT ON bot_config
             BEGIN INSERT INTO blocked VALUES(-1); END;",
    )?;
    let change = reviewer(dir.path(), "只读审查", "检查变更");
    assert!(desk.change(change.clone()).is_err());
    assert_eq!(desk.bots()?.len(), 2);
    assert!(!memory::directory(&memory::scope(&desk.base, 1, None), 4).exists());
    desk.db.execute_batch("DROP TRIGGER reject_creation")?;
    desk.change(change)?;
    assert_eq!(desk.bot(4)?.template, "review");
    assert_eq!(std::fs::read_to_string(occupied.join("SOUL.md"))?, "保留");
    Ok(())
}

#[test]
fn memory_is_isolated_checked_for_concurrent_edits_and_read_on_dispatch() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let old = memory::read(&memory::scope(&desk.base, 1, None), 1, Document::Memory)?;
    let changed = "测试前使用 cargo test";
    memory::save(
        &memory::scope(&desk.base, 1, None),
        1,
        Document::Memory,
        &old,
        changed,
    )?;
    assert!(
        memory::save(
            &memory::scope(&desk.base, 1, None),
            1,
            Document::Memory,
            &old,
            "earlier draft"
        )
        .is_err()
    );
    assert!(
        memory::save(
            &memory::scope(&desk.base, 1, None),
            1,
            Document::Memory,
            changed,
            "api_key=mock-secret-value"
        )
        .is_err()
    );
    assert_eq!(
        memory::read(&memory::scope(&desk.base, 1, None), 2, Document::Memory)?,
        old
    );
    assert!(desk.add("everyone", dir.path(), "codex", 0).is_err());
    assert!(desk.add("Unsafe", dir.path(), "shell", 0).is_err());
    desk.change(Change::Run(
        1,
        "检查仓库".into(),
        dir.path().canonicalize()?,
    ))?;
    let (_, job) = launch(&rx)?;
    assert_eq!(job.root, dir.path().canonicalize()?);
    assert!(job.prompt.contains(changed) && job.prompt.contains("SOUL.md"));
    desk.change(Change::Run(
        1,
        "重复派发".into(),
        dir.path().canonicalize()?,
    ))?;
    assert_eq!(desk.jobs()?[0].state, "queued");
    assert!(rx.try_recv().is_err());
    #[cfg(unix)]
    {
        let path = memory::directory(&memory::scope(&desk.base, 1, None), 1).join("MEMORY.md");
        std::fs::remove_file(&path)?;
        std::os::unix::fs::symlink(
            memory::directory(&memory::scope(&desk.base, 1, None), 2).join("SOUL.md"),
            &path,
        )?;
        assert!(memory::read(&memory::scope(&desk.base, 1, None), 1, Document::Memory).is_err());
    }
    Ok(())
}

#[test]
fn invalid_last_crew_member_prevents_the_entire_batch() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    assert!(desk.add("Terminal", dir.path(), "shell", 0).is_err());
    desk.add_crew("Ship", vec![1, 2])?;
    desk.change(Change::Toggle(2, false))?;
    assert!(
        desk.group(1, "@everyone verify", &dir.path().canonicalize()?)
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    assert!(desk.jobs()?.is_empty());
    assert!(desk.batches()?.is_empty());
    assert!(!desk.busy(1)?);
    Ok(())
}

#[test]
fn crew_mentions_inbox_and_aggregate_are_bound_to_job_and_session() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    desk.add_crew("Ship", vec![1, 2])?;
    assert!(
        desk.group(1, "@Scout @Unknown check", &dir.path().canonicalize()?)
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    desk.group(1, "@everyone 校验发布物", &dir.path().canonicalize()?)?;
    let (first, _) = launch(&rx)?;
    let (second, _) = launch(&rx)?;
    desk.job_event(first, jobs::Event::Started(71))?;
    desk.job_event(second, jobs::Event::Started(72))?;
    desk.job_event(first, report("question", "哪个版本？"))?;
    desk.job_event(second, report("approval", "人工检查命令"))?;
    assert_eq!(desk.jobs()?.iter().filter(|j| j.waiting()).count(), 2);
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
    desk.group(1, "@Atlas 只检查文档", &dir.path().canonicalize()?)?;
    let (_, job) = launch(&rx)?;
    assert_eq!(job.agent, "claude");
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn schedule_claims_once_skips_downtime_and_respects_pause() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    desk.add_plan(1, "* * * * *", "执行日报", "", &dir.path().canonicalize()?)?;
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
    let (dir, desk, rx) = fixture()?;
    desk.add_plan(
        1,
        "event:github.ci",
        "分析失败",
        "repo-a",
        &dir.path().canonicalize()?,
    )?;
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
    assert_eq!(desk.jobs()?[0].state, "interrupted");
    assert_eq!(desk.plans()?.len(), 1);
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn native_approval_precedes_a_pending_question_and_never_authorizes_a_reply() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    desk.change(Change::Run(
        1,
        "准备测试".into(),
        dir.path().canonicalize()?,
    ))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(71))?;
    desk.job_event(id, report("heartbeat", "正在准备"))?;
    assert_eq!(desk.jobs()?[0].detail, "正在准备");
    for pending_first in [true, false] {
        if pending_first {
            desk.job_event(id, report("question", "使用哪个版本？"))?;
        }
        desk.job_event(id, report("approval", "请确认终端操作"))?;
        if !pending_first {
            desk.job_event(id, report("question", "使用哪个版本？"))?;
        }
        desk.job_event(id, report("heartbeat", "正在等待"))?;
        assert_eq!(desk.jobs()?[0].state, "approval");
        assert!(desk.reply(id, "v0.6").is_err());
        assert!(rx.try_recv().is_err());
        desk.job_event(id, report("approval_resolved", ""))?;
        assert_eq!(desk.jobs()?[0].state, "waiting");
        assert_eq!(desk.jobs()?[0].detail, "使用哪个版本？");
        desk.reply(id, "v0.6")?;
        assert!(matches!(rx.try_recv()?,Command::Reply(r) if r.session==71 && r.text=="v0.6"));
    }
    desk.job_event(id, report("approval", "下一项确认"))?;
    desk.job_event(id, report("approval_resolved", ""))?;
    assert_eq!(desk.jobs()?[0].state, "running");
    desk.job_event(id, report("worker_done", "完成"))?;
    assert!(!desk.job_event(id, report("approval_resolved", ""))?);
    Ok(())
}

#[test]
fn disabled_automation_manual_preview_and_archive_keep_their_boundaries() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    desk.add_plan(
        1,
        "event:webhook",
        "只读检查",
        "",
        &dir.path().canonicalize()?,
    )?;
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
    assert_eq!(desk.jobs()?[0].state, "closed");
    desk.add_crew("Release", vec![1, 2])?;
    assert!(desk.change(Change::Archive(1)).is_err());
    desk.change(Change::Disband(1))?;
    desk.change(Change::Archive(1))?;
    assert_eq!(desk.bots()?.len(), 1);
    assert!(desk.plans()?.is_empty());
    assert!(
        memory::read(&memory::scope(&desk.base, 1, None), 1, Document::Soul)?.contains("Scout")
    );
    assert_eq!(desk.jobs()?[0].bot, 1);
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
    let (dir, desk, rx) = fixture()?;
    desk.change(Change::Run(
        1,
        "准备测试".into(),
        dir.path().canonicalize()?,
    ))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(71))?;
    desk.job_event(id, report("question", "使用哪个版本？"))?;
    desk.reply(id, "v1")?;
    let Command::Reply(reply) = rx.try_recv()? else {
        bail!("缺少答复")
    };
    assert_eq!(reply.owner, Owner::Bot(id));
    desk.job_event(id, jobs::Event::ReplyRejected(reply.question.clone()))?;
    assert_eq!(desk.jobs()?[0].detail, "使用哪个版本？");
    desk.reply(id, "v2")?;
    desk.job_event(id, report("question", "新的问题"))?;
    assert!(!desk.job_event(id, jobs::Event::ReplyRejected(reply.question))?);
    assert_eq!(desk.jobs()?[0].detail, "新的问题");
    Ok(())
}

#[test]
fn new_and_existing_bots_share_skills_only_across_their_own_jobs() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    desk.add("Twin", dir.path(), "codex", 0)?;
    let scout = desk.bot(1)?;
    let twin = desk.bot(3)?;
    assert!(scout.home.join("skills").is_dir());
    std::fs::remove_dir(twin.home.join("skills"))?;
    let manifest =
        "---\r\nname: release\r\ndescription: >\r\n  发布前\r\n  校验版本\r\n---\r\nOnly on demand";
    skills::install(&scout.home, "release", manifest)?;
    let command = [
        "bot",
        "mcp",
        "add",
        "scout-builds",
        "--",
        "private-build-command",
    ];
    tools::execute(&scout, &command.map(String::from))?;
    assert_eq!(skills::names(&scout.home)?, ["release"]);
    desk.add_crew("Team", vec![1, 3])?;
    desk.group(1, "@everyone 核对发布", &dir.path().canonicalize()?)?;
    let (first, own) = launch(&rx)?;
    let (_, other) = launch(&rx)?;
    assert!(own.prompt.contains("skills/release/SKILL.md"));
    assert!(own.prompt.contains("发布前 校验版本"));
    assert!(own.prompt.contains("scout-builds"));
    assert!(!other.prompt.contains("scout-builds"));
    assert!(!own.prompt.contains("private-build-command"));
    assert!(!own.prompt.contains("Only on demand"));
    assert!(!other.prompt.contains("skills/release/SKILL.md"));
    assert!(!other.prompt.contains("校验版本"));
    assert!(twin.home.join("skills").is_dir());
    assert!(skills::names(&twin.home)?.is_empty());
    assert_eq!(own.root, other.root);
    assert_eq!(own.profile, other.profile);
    assert_eq!(own.agent, other.agent);
    desk.job_event(first, report("worker_done", "ok"))?;
    skills::install(&scout.home, "review", "# Review\nRead this when needed")?;
    let desk = Desk::init(desk.db, desk.base, desk.tx)?;
    desk.change(Change::Run(1, "新任务".into(), dir.path().canonicalize()?))?;
    let (_, next) = launch(&rx)?;
    assert!(next.prompt.contains("skills/release/SKILL.md"));
    assert!(next.prompt.contains("skills/review/SKILL.md"));
    assert!(!next.prompt.contains("Read this when needed"));
    assert!(next.prompt.contains("bot skill install"));
    assert!(next.prompt.contains("scout-builds"));
    Ok(())
}

#[test]
fn skill_install_reserves_one_directory_and_rejects_untrusted_input() -> Result<()> {
    let (_dir, desk, _rx) = fixture()?;
    let home = desk.bot(1)?.home;
    for name in [
        "",
        ".",
        "..",
        ".hidden",
        "../outside",
        "a/b",
        "a\\b",
        "a\n",
        &"z".repeat(65),
    ] {
        assert!(skills::install(&home, name, "body").is_err());
    }
    for invalid in [
        "",
        "a\x1bb",
        "api_key=mock-secret-value",
        &"x".repeat(skills::MAX_SKILL_BYTES + 1),
    ] {
        assert!(skills::install(&home, "safe", invalid).is_err());
    }
    let root = home.join("skills");
    assert!(std::fs::read_dir(&root)?.next().is_none());
    std::fs::create_dir(root.join("unfinished"))?;
    assert!(skills::install(&home, "unfinished", "overwrite").is_err());
    assert!(!root.join("unfinished/SKILL.md").exists());
    skills::install(&home, "发布-1", "original")?;
    assert!(skills::install(&home, "发布-1", "replacement").is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("发布-1/SKILL.md"))?,
        "original"
    );
    assert_eq!(skills::names(&home)?, ["发布-1"]);
    Ok(())
}

#[test]
fn skill_index_is_bounded_and_ignores_unusable_entries_and_private_bodies() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = desk.bot(1)?.home.join("skills");
    for (name, body) in [
        (
            "alpha",
            "---\ndescription: api_key=mock-secret-value\n---\nPRIVATE BODY",
        ),
        ("beta", "---\ndescription: [[[\n---\nPRIVATE BODY"),
        ("broken", ""),
        ("hidden name", "PRIVATE BODY"),
    ] {
        let path = root.join(name);
        std::fs::create_dir(&path)?;
        std::fs::write(path.join("SKILL.md"), body)?;
    }
    for n in 0..64 {
        let path = root.join(format!("skill-{n}"));
        std::fs::create_dir(&path)?;
        std::fs::write(
            path.join("SKILL.md"),
            format!(
                "---\ndescription: {}\n---\nPRIVATE BODY",
                "发布".repeat(100)
            ),
        )?;
    }
    desk.change(Change::Run(1, "测试".into(), dir.path().canonicalize()?))?;
    let (_, job) = launch(&rx)?;
    assert!(job.prompt.contains("skills/alpha/SKILL.md"));
    assert!(job.prompt.contains("skills/beta/SKILL.md"));
    assert!(!job.prompt.contains("mock-secret-value"));
    assert!(!job.prompt.contains("PRIVATE BODY"));
    assert!(!job.prompt.contains("skills/broken/"));
    assert!(!job.prompt.contains("hidden name"));
    assert!(job.prompt.contains("其余技能"));
    assert!(job.prompt.len() < 16 * 1024);
    Ok(())
}

#[cfg(unix)]
#[test]
fn skill_links_cannot_expose_another_bot_or_redirect_an_install() -> Result<()> {
    use std::{fs, os::unix::fs::symlink};
    let (dir, desk, rx) = fixture()?;
    let home = desk.bot(1)?.home;
    let other = desk.bot(2)?.home;
    skills::install(
        &other,
        "private",
        "---\ndescription: private-description\n---\nbody",
    )?;
    let root = home.join("skills");
    let outside = other.join("skills/private");
    symlink(&outside, root.join("linked-dir"))?;
    fs::create_dir(root.join("linked-file"))?;
    symlink(outside.join("SKILL.md"), root.join("linked-file/SKILL.md"))?;
    fs::create_dir(root.join("hard-link"))?;
    fs::hard_link(outside.join("SKILL.md"), root.join("hard-link/SKILL.md"))?;
    assert!(skills::names(&home)?.is_empty());
    assert!(skills::install(&home, "linked-dir", "replacement").is_err());
    desk.change(Change::Run(1, "核对".into(), dir.path().canonicalize()?))?;
    let (_, launch) = launch(&rx)?;
    assert!(!launch.prompt.contains("private-description"));
    fs::rename(&root, home.join("old-skills"))?;
    symlink(other.join("skills"), &root)?;
    assert!(skills::install(&home, "escaped", "body").is_err());
    assert!(!other.join("skills/escaped").exists());
    assert!(memory::prompt(&desk.bot(1)?, 1, "测试").is_err());
    Ok(())
}

#[test]
fn project_is_unique_worktrees_do_not_create_bots_and_shared_bots_outlive_projects() -> Result<()> {
    let (dir, desk, _rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    let tree = root.join("branch");
    std::fs::create_dir(&tree)?;
    desk.db.execute(
        "INSERT INTO project(workspace,parent,root,seen) VALUES(1,?1,?2,2)",
        rusqlite::params![root.to_string_lossy(), tree.to_string_lossy()],
    )?;
    desk.ensure_projects()?;
    desk.ensure_projects()?;
    let data = desk.snapshot()?;
    assert_eq!(data.bots.len(), 3);
    let bot = data.project(&root).context("缺少项目助手")?;
    assert!(bot.home.starts_with(desk.base.join("1/projects/1")));
    assert!(desk.change(Change::Archive(bot.id)).is_err());
    assert!(desk.add_crew("Ship", vec![bot.id, 1]).is_err());
    assert!(
        desk.change(Change::Run(bot.id, "错项目".into(), tree))
            .is_err()
    );
    desk.project(1, Some(("claude".into(), 0, None)))?;
    assert_eq!(desk.bot(bot.id)?.agent, "claude");
    desk.db.execute(
        "DELETE FROM project WHERE root=?1",
        [root.to_string_lossy()],
    )?;
    assert_eq!(desk.bots()?.len(), 2);
    assert!(desk.worker(bot.id).is_err());
    Ok(())
}

#[test]
fn serial_across_projects_despite_workspace_switch_and_waiting_for_approval() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    let other = root.join("other");
    std::fs::create_dir(&other)?;
    desk.db.execute(
        "INSERT INTO project(workspace,root,seen) VALUES(1,?1,2)",
        [other.to_string_lossy()],
    )?;
    desk.change(Change::Run(1, "一".into(), root.clone()))?;
    let (first, _) = launch(&rx)?;
    desk.job_event(first, jobs::Event::Started(81))?;
    desk.job_event(first, report("approval", "确认"))?;
    desk.change(Change::Run(1, "二".into(), other.clone()))?;
    desk.change(Change::Run(1, "三".into(), root.clone()))?;
    desk.change(Change::Run(2, "平行".into(), root.clone()))?;
    let (_, parallel) = launch(&rx)?;
    assert_eq!(parallel.agent, "claude");
    assert!(rx.try_recv().is_err());
    let jobs = desk.jobs()?;
    assert_eq!(jobs[1].position, 2);
    assert_eq!(jobs[2].position, 1);
    desk.db.execute_batch(
        "INSERT INTO workspace(name) VALUES('第二'); UPDATE desktop SET workspace=2;",
    )?;
    assert!(desk.bots()?.is_empty());
    assert!(desk.jobs()?.is_empty());
    desk.add("Scout", &root, "codex", 0)?;
    assert!(
        desk.change(Change::Run(3, "错误".into(), root.clone()))
            .is_err()
    );
    assert!(desk.change(Change::Cancel(first)).is_err());
    desk.job_event(first, report("approval_resolved", ""))?;
    desk.job_event(first, report("worker_done", "完成"))?;
    let (second, launch2) = launch(&rx)?;
    assert_eq!(launch2.root, other);
    assert!(rx.try_recv().is_err());
    desk.job_event(second, report("worker_done", "完成"))?;
    let (_, launch3) = launch(&rx)?;
    assert_eq!(launch3.root, root);
    assert!(desk.jobs()?.is_empty());
    Ok(())
}

#[test]
fn project_plan_resolves_dependencies_retries_and_collects_reports() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.ensure_projects()?;
    let bot = desk.snapshot()?.project(&root).context("缺少项目助手")?.id;
    desk.change(Change::Run(bot, "实现并测试".into(), root.clone()))?;
    let (parent, plan) = launch(&rx)?;
    assert!(plan.prompt.contains("STARS_PLAN"));
    desk.job_event(parent, jobs::Event::Started(88))?;
    desk.job_event(parent,report("worker_done",r#"STARS_PLAN [{"id":"a","prompt":"实现","bot":1},{"id":"b","prompt":"测试","bot":2,"after":["a"]}]"#))?;
    let (first, _) = launch(&rx)?;
    assert!(rx.try_recv().is_err());
    let tasks = desk.jobs()?;
    assert_eq!(tasks[0].state, "blocked");
    assert_eq!(tasks[0].dependencies, [first]);
    assert_eq!(tasks[2].state, "planning");
    desk.change(Change::Run(bot, "现在怎么样".into(), root))?;
    assert!(rx.try_recv().is_err());
    assert_eq!(desk.jobs()?[0].state, "queued");
    desk.job_event(first, jobs::Event::Failed("失败".into()))?;
    assert!(rx.try_recv().is_err());
    desk.change(Change::Retry(first))?;
    let (retry, _) = launch(&rx)?;
    assert_ne!(retry, first);
    assert!(!desk.job_event(first, jobs::Event::Exited(1))?);
    desk.job_event(retry, report("worker_done", "已实现"))?;
    let (second, task) = launch(&rx)?;
    assert!(task.prompt.contains("已实现"));
    desk.job_event(second, report("worker_done", "测试通过"))?;
    let (chat, prompt) = launch(&rx)?;
    assert!(prompt.prompt.contains("测试通过"));
    desk.job_event(chat, report("worker_done", "已完成"))?;
    let result = desk
        .jobs()?
        .into_iter()
        .find(|j| j.id == parent)
        .context("缺少父任务")?;
    assert_eq!(result.state, "done");
    assert!(result.detail.contains("已实现") && result.detail.contains("测试通过"));
    Ok(())
}

#[test]
fn invalid_plan_is_atomic_and_unknown_assistant_waits_for_assignment() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.ensure_projects()?;
    let bot = desk.snapshot()?.project(&root).context("缺少项目助手")?.id;
    for plan in [
        r#"STARS_PLAN [{"id":"a","prompt":"A","bot":1,"after":["b"]},{"id":"b","prompt":"B","bot":2,"after":["a"]}]"#,
        r#"STARS_PLAN [{"id":"a","prompt":"A","bot":1},{"id":"b","prompt":"B","bot":2,"after":["c"]}]"#,
    ] {
        desk.change(Change::Run(bot, "规划".into(), root.clone()))?;
        let (id, _) = launch(&rx)?;
        desk.job_event(id, jobs::Event::Started(id + 20))?;
        desk.job_event(id, report("worker_done", plan))?;
        assert_eq!(desk.jobs()?[0].state, "failed");
        assert!(!desk.jobs()?.iter().any(|j| j.parent.is_some()));
        assert!(rx.try_recv().is_err());
    }
    desk.change(Change::Run(bot, "规划".into(), root))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(97))?;
    desk.job_event(
        id,
        report(
            "worker_done",
            r#"STARS_PLAN [{"id":"a","prompt":"A","bot":999}]"#,
        ),
    )?;
    let task = desk.jobs()?.remove(0);
    assert_eq!(task.state, "unassigned");
    assert!(desk.change(Change::Assign(task.id, bot)).is_err());
    desk.change(Change::Assign(task.id, 1))?;
    assert_eq!(launch(&rx)?.0, task.id);
    Ok(())
}

#[test]
fn tickets_survive_restart_and_respect_cancellation_and_priority() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    for goal in ["启动", "取消", "普通", "优先"] {
        desk.change(Change::Run(1, goal.into(), root.clone()))?;
    }
    let (first, _) = launch(&rx)?;
    desk.change(Change::Cancel(2))?;
    desk.change(Change::Prioritize(4))?;
    assert_eq!(desk.jobs()?[0].position, 1);
    let desk = Desk::init(desk.db, desk.base, desk.tx)?;
    let (id, job) = launch(&rx)?;
    assert_eq!(id, 4);
    assert!(job.prompt.contains("优先"));
    assert!(!desk.job_event(first, report("worker_done", "迟交"))?);
    assert!(rx.try_recv().is_err());
    desk.job_event(id, jobs::Event::Started(50))?;
    desk.change(Change::Cancel(id))?;
    assert!(matches!(rx.try_recv()?, Command::Close(Some(50))));
    assert!(rx.try_recv().is_err());
    desk.job_event(id, jobs::Event::Exited(130))?;
    assert_eq!(launch(&rx)?.0, 3);
    Ok(())
}

#[test]
fn run_and_race_workers_share_a_bot_ticket_and_keep_their_own_worktrees() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    let mut trees = Vec::new();
    for (index, owner) in [Owner::Run(90), Owner::Race(91)].into_iter().enumerate() {
        let tree = root.join(format!("checkout-{index}"));
        std::fs::create_dir(&tree)?;
        desk.db.execute(
            "INSERT INTO project(root,parent,workspace,seen) VALUES(?1,?2,1,2)",
            rusqlite::params![tree.to_string_lossy(), root.to_string_lossy()],
        )?;
        trees.push(tree.clone());
        let task = Launch {
            owner,
            root: tree,
            agent: "bot-1".into(),
            profile: 999,
            parent: None,
            prompt: "验证".into(),
        };
        let Command::Bots(Request::Delegate(project, bot, task)) = route(&root, task) else {
            bail!("应交给助手")
        };
        desk.delegate(&project, bot, task)?;
    }
    let (first, job) = launch(&rx)?;
    assert_eq!(job.root, trees[0]);
    assert_eq!(job.profile, 0);
    assert_eq!(job.agent, "codex");
    assert_eq!(desk.jobs()?[0].position, 1);
    assert!(rx.try_recv().is_err());
    desk.job_event(first, jobs::Event::Started(99))?;
    assert!(matches!(
        rx.try_recv()?,
        Command::Runs(crate::runs::Request::Job(90, jobs::Event::Started(99)))
    ));
    desk.job_event(first, report("question", "确认目标"))?;
    assert!(matches!(
        rx.try_recv()?,
        Command::Runs(crate::runs::Request::Job(90, jobs::Event::Message(_)))
    ));
    desk.delegate_answer(jobs::Reply {
        owner: Owner::Run(90),
        session: 99,
        text: "继续检查".into(),
        question: "确认目标".into(),
    })?;
    assert!(
        matches!(rx.try_recv()?,Command::Reply(jobs::Reply{owner:Owner::Bot(id),session:99,..}) if id==first)
    );
    assert!(
        matches!(rx.try_recv()?,Command::Runs(crate::runs::Request::Job(90,jobs::Event::Message(m))) if m.title=="bot_answered")
    );
    desk.job_event(first, report("worker_done", "a"))?;
    assert!(matches!(
        rx.try_recv()?,
        Command::Runs(crate::runs::Request::Job(90, jobs::Event::Message(_)))
    ));
    let (next, job) = launch(&rx)?;
    assert_eq!(job.root, trees[1]);
    desk.job_event(next, jobs::Event::Started(100))?;
    assert!(matches!(
        rx.try_recv()?,
        Command::Race(crate::race::Request::Job(91, jobs::Event::Started(100)))
    ));
    assert!(desk.jobs()?.iter().all(|j| j.root == root));
    Ok(())
}

#[test]
fn resumed_session_holds_single_worker_slot_until_exit() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.db.execute(
        "INSERT INTO session(root,agent) VALUES(?1,'codex')",
        [root.to_string_lossy()],
    )?;
    desk.db.execute(
        "INSERT INTO bot_resume(bot,session) VALUES(1,?1)",
        [desk.db.last_insert_rowid()],
    )?;
    desk.change(Change::Run(1, "排队".into(), root))?;
    assert!(rx.try_recv().is_err());
    assert!(desk.busy(1)?);
    desk.db.execute("DELETE FROM bot_resume", [])?;
    desk.pump()?;
    assert_eq!(launch(&rx)?.1.agent, "codex");
    Ok(())
}

#[test]
fn automation_queues_when_busy_and_keeps_fire_project_after_switch() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.add_plan(1, "* * * * *", "执行日报", "", &root)?;
    let due = desk.deadline()?.unwrap();
    desk.change(Change::Run(1, "先检查".into(), root.clone()))?;
    let (first, _) = launch(&rx)?;
    desk.db.execute_batch(
        "INSERT INTO workspace(name) VALUES('第二'); UPDATE desktop SET workspace=2;",
    )?;
    desk.advance(due, false)?;
    assert!(rx.try_recv().is_err());
    desk.job_event(first, report("worker_done", "完成"))?;
    let (_, task) = launch(&rx)?;
    assert!(task.prompt.contains("执行日报"));
    assert_eq!(task.root, root);
    Ok(())
}

#[test]
fn dependent_writers_share_checkout_serially() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.ensure_projects()?;
    let bot = desk.snapshot()?.project(&root).context("缺少项目助手")?.id;
    desk.change(Change::Run(bot, "开发".into(), root.clone()))?;
    let (id, _) = launch(&rx)?;
    desk.job_event(id, jobs::Event::Started(91))?;
    desk.job_event(id,report("worker_done",r#"STARS_PLAN [{"id":"a","bot":1,"write":true,"prompt":"A"},{"id":"b","bot":2,"write":true,"prompt":"B"},{"id":"review","bot":2,"prompt":"Review","after":["a","b"]}]"#))?;
    let (first, a) = launch(&rx)?;
    assert_eq!(a.root, root);
    assert!(rx.try_recv().is_err());
    desk.job_event(first, report("worker_done", "结果一"))?;
    let (second, b) = launch(&rx)?;
    assert_eq!(b.root, root);
    desk.job_event(second, report("worker_done", "结果二"))?;
    let (_, review) = launch(&rx)?;
    assert_eq!(review.root, root);
    assert!(review.prompt.contains("结果一") && review.prompt.contains("结果二"));
    Ok(())
}

#[test]
fn project_parallel_writers_start_in_pinned_worktrees_and_report_paths() -> Result<()> {
    use std::{env, process::Command as Child};
    let Some(dir) = env::var_os("STARS_PLAN_TEST_ROOT") else {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let output = Child::new(env::current_exe()?)
            .env("STARS_PLAN_TEST_ROOT", &root)
            .env("STARS_DATA_DIR", root.join("state"))
            .args([
                "--exact",
                "bots::tests::project_parallel_writers_start_in_pinned_worktrees_and_report_paths",
                "--nocapture",
            ])
            .output()?;
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Ok(());
    };
    let root = PathBuf::from(dir).join("project");
    std::fs::create_dir(&root)?;
    crate::projects::run(crate::projects::git(&root).args(["init", "-q"]))?;
    crate::projects::run(crate::projects::git(&root).args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-qm",
        "test",
    ]))?;
    let store = Store::open()?;
    store.visit(&root)?;
    let (tx, rx) = mpsc::sync_channel(12);
    let (desk, _lock) = Desk::open(tx)?;
    desk.add("Scout", &root, "codex", 0)?;
    desk.add("Atlas", &root, "claude", 0)?;
    let bot = desk.snapshot()?.project(&root).context("缺少项目助手")?.id;
    desk.change(Change::Run(bot, "开发".into(), root.clone()))?;
    let (parent, _) = launch(&rx)?;
    desk.job_event(parent, jobs::Event::Started(91))?;
    desk.job_event(parent,report("worker_done",r#"STARS_PLAN [{"id":"a","bot":2,"write":true,"prompt":"A"},{"id":"b","bot":3,"write":true,"prompt":"B"}]"#))?;
    let mut tasks = Vec::new();
    let head = |path: &std::path::Path| {
        crate::projects::run(crate::projects::git(path).args(["rev-parse", "HEAD"]))
    };
    while tasks.len() < 2 {
        match rx.recv_timeout(Duration::from_secs(10))? {
            Command::Bots(Request::Prepared(job, result)) => {
                let tree = result.map_err(anyhow::Error::msg)?;
                desk.prepared(job, Ok(tree))?;
            }
            Command::Launch(task) => {
                assert_ne!(task.root, root);
                assert_eq!(head(&task.root)?, head(&root)?);
                tasks.push(task);
            }
            _ => bail!("未预期命令"),
        }
    }
    assert_ne!(tasks[0].root, tasks[1].root);
    for task in &tasks {
        let Owner::Bot(job) = task.owner else {
            bail!("缺少任务 ID")
        };
        desk.job_event(job, report("worker_done", "完成"))?;
    }
    let summary = desk
        .jobs()?
        .into_iter()
        .find(|j| j.id == parent)
        .context("缺少父任务")?;
    for task in tasks {
        assert!(summary.detail.contains(&task.root.display().to_string()));
    }
    Ok(())
}

#[test]
fn delayed_project_setup_follows_id_not_active_workspace_or_reused_path() -> Result<()> {
    let (dir, desk, _rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    let other = root.join("other");
    desk.db.execute(
        "INSERT INTO project(workspace,root,seen) VALUES(1,?1,2)",
        [other.to_string_lossy()],
    )?;
    let other_id = desk.db.last_insert_rowid();
    desk.db.execute_batch(r#"
        CREATE TABLE IF NOT EXISTS host_config(id INTEGER PRIMARY KEY,workspace INTEGER,name TEXT,spec TEXT);
        INSERT INTO host_config(id,workspace,name,spec) VALUES(7,1,'remote','{"kind":"Ssh"}');
        INSERT INTO profile(id,label) VALUES(6,'work');
        INSERT INTO workspace(name) VALUES('第二');
        UPDATE desktop SET workspace=2;
    "#)?;
    let (ui, _rx) = async_channel::unbounded();
    let request = || Request::Project {
        id: 1,
        agent: "claude".into(),
        profile: 0,
        host: Some(7),
    };
    desk.handle(request(), &ui)?;
    assert!(desk.bots()?.is_empty());
    desk.db.execute("UPDATE desktop SET workspace=1", [])?;
    desk.ensure_projects()?;
    let data = desk.snapshot()?;
    let created = data.project(&root).context("缺少项目助手")?;
    assert_eq!(created.agent, "claude");
    assert_eq!(created.host, Some(7));
    assert!(created.home.starts_with(desk.base.join("1/projects/1")));
    let defaults = data.project(&other).context("缺少默认助手")?;
    desk.db.execute("UPDATE desktop SET workspace=2", [])?;
    desk.handle(
        Request::Project {
            id: other_id,
            agent: "claude".into(),
            profile: 6,
            host: None,
        },
        &ui,
    )?;
    let updated = desk.worker(defaults.id)?;
    assert_eq!(updated.agent, "claude");
    assert_eq!(updated.profile, 6);
    desk.db.execute("DELETE FROM project WHERE id=1", [])?;
    desk.db.execute(
        "INSERT INTO project(workspace,root,seen) VALUES(2,?1,3)",
        [root.to_string_lossy()],
    )?;
    desk.ensure_projects()?;
    desk.handle(request(), &ui)?;
    let data = desk.snapshot()?;
    let replacement = data.project(&root).context("缺少新项目助手")?;
    assert_eq!(replacement.workspace, 2);
    assert_eq!(replacement.agent, "codex");
    assert_eq!(replacement.host, None);
    Ok(())
}

#[test]
fn run_controls_pause_or_cancel_only_queued_work_and_manual_acceptance_releases_slot() -> Result<()>
{
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.run(1, "先运行", &root, "手动")?;
    let (first, _) = launch(&rx)?;
    let tree = root.join("tree");
    std::fs::create_dir(&tree)?;
    desk.db.execute(
        "INSERT INTO project(root,parent,workspace,seen) VALUES(?1,?2,1,2)",
        rusqlite::params![tree.to_string_lossy(), root.to_string_lossy()],
    )?;
    for attempt in [98, 99] {
        desk.delegate(
            &root,
            1,
            Launch {
                owner: Owner::Run(attempt),
                root: tree.clone(),
                agent: "bot-1".into(),
                profile: 0,
                parent: None,
                prompt: "审核".into(),
            },
        )?;
    }
    desk.run_control(&[98, 99], RunControl::Pause)?;
    desk.job_event(first, report("worker_done", "完成"))?;
    assert!(rx.try_recv().is_err());
    assert_eq!(desk.jobs()?[0].label(), "已暂停");
    desk.run_control(&[98], RunControl::Resume)?;
    let (next, _) = launch(&rx)?;
    desk.job_event(next, jobs::Event::Started(97))?;
    assert!(matches!(rx.try_recv()?, Command::Runs(_)));
    desk.run_control(&[98, 99], RunControl::Cancel)?;
    desk.run(1, "继续", &root, "手动")?;
    assert!(rx.try_recv().is_err());
    desk.run_control(&[98], RunControl::Complete("人工确认".into()))?;
    assert_eq!(launch(&rx)?.1.root, root);
    assert_eq!(desk.jobs()?[1].state, "cancelled");
    assert_eq!(desk.jobs()?[2].detail, "人工确认");
    Ok(())
}

#[test]
fn transitive_file_inputs_must_stay_on_the_original_environment() -> Result<()> {
    let (dir, desk, rx) = fixture()?;
    let root = dir.path().canonicalize()?;
    desk.ensure_projects()?;
    desk.db
        .execute("UPDATE bot_config SET host=7 WHERE id=2", [])?;
    let coordinator = desk.snapshot()?.project(&root).context("缺少项目助手")?.id;
    desk.run(coordinator, "开发", &root, "手动")?;
    let (parent, _) = launch(&rx)?;
    desk.job_event(parent, jobs::Event::Started(91))?;
    desk.job_event(
        parent,
        report(
            "worker_done",
            r#"STARS_PLAN [
        {"id":"a","bot":1,"write":true,"prompt":"修改代码"},
        {"id":"b","bot":1,"prompt":"审查","after":["a"]},
        {"id":"c","bot":2,"prompt":"验证","after":["b"]}
    ]"#,
        ),
    )?;
    let (first, _) = launch(&rx)?;
    desk.job_event(first, report("worker_done", "已修改"))?;
    let (second, _) = launch(&rx)?;
    desk.job_event(second, report("worker_done", "已审查"))?;
    assert!(rx.try_recv().is_err());
    let third = desk.jobs()?.remove(0);
    assert_eq!(third.state, "unassigned");
    assert_eq!(third.bot, 0);
    assert!(desk.assign(third.id, 2).is_err());
    desk.assign(third.id, 1)?;
    assert_eq!(launch(&rx)?.0, third.id);
    Ok(())
}
