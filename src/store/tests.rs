use super::*;
use crate::ledger::Bucket;
use crate::session::{Link, Metrics, Quota};
use chrono::Local;

#[test]
fn desktop_selection_survives_reopen_and_is_cleared_on_removal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("state.sqlite3");
    let foreground = dir.path().join("main");
    let job = dir.path().join("worker");
    {
        let db = Store::init(Connection::open(&file)?)?;
        db.select_project(&foreground)?;
        db.visit(&job)?;
    }
    let db = Store::init(Connection::open(&file)?)?;
    db.remove_project(&job)?;
    assert_eq!(db.selected_project()?, Some(foreground.clone()));
    db.remove_project(&foreground)?;
    assert_eq!(db.selected_project()?, None);
    Ok(())
}

#[test]
fn launcher_overrides_survive_reopen_and_reset_independently() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("state.sqlite3");
    let open = || Store::init(Connection::open(&file)?);
    let codex = dir.path().join("CLI 目录/codex");
    let claude = dir.path().join("claude");
    {
        let db = open()?;
        db.set_launcher("codex", Some(Path::new("/old/codex")))?;
        db.set_launcher("codex", Some(&codex))?;
        db.set_launcher("claude", Some(&claude))?;
    }
    {
        let db = open()?;
        assert_eq!(db.launchers()?["codex"], codex);
        db.set_launcher("codex", None)?;
    }
    let paths = open()?.launchers()?;
    assert_eq!(paths.len(), 1);
    assert_eq!(paths["claude"], claude);
    Ok(())
}

#[test]
fn retired_presets_remain_in_history_but_cannot_be_relaunched() -> Result<()> {
    let db = Store::memory()?;
    let root = Path::new("/work");
    db.visit(root)?;
    for id in ["agy", "gemini", "shell"] {
        db.create(root, id, &Link::default())?;
    }
    let visible = db.launchable_sessions()?;
    assert_eq!(
        visible.iter().map(|s| s.agent.as_str()).collect::<Vec<_>>(),
        ["agy", "shell"]
    );
    assert_eq!(db.sessions()?[1].agent, "gemini");
    Ok(())
}

#[test]
fn session_view_and_metrics_survive_reopening() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("state.sqlite3");
    let db = Store::init(Connection::open(&file)?)?;
    let root = Path::new("/work");
    db.visit(root)?;
    let id = db.create(root, "codex", &Link::default())?;
    let run = db.begin_run(id)?;
    let sample = Metrics {
        tokens: 1024,
        transcript: Some("/work/session.jsonl".into()),
        ..Default::default()
    };
    db.record(run, &mut Metrics::default(), &sample, None)?;
    db.set_view(id, true)?;
    drop(db);
    let reopened = Store::init(Connection::open(&file)?)?;
    let restored = reopened.sessions()?.remove(0);
    assert!(restored.link.chat && restored.pid.is_none());
    assert_eq!(restored.metrics, sample);
    assert_eq!(reopened.profiles()?.len(), 1);
    Ok(())
}

#[test]
fn a_failed_link_or_launch_leaves_no_partial_rows() -> Result<()> {
    let db = Store::memory()?;
    let root = Path::new("/work");
    db.visit(root)?;
    let link = Link {
        profile: 42,
        ..Link::default()
    };
    assert!(db.create(root, "codex", &link).is_err());
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM session", [], |r| r.get::<_, i64>(0))?,
        0
    );
    let id = db.create(root, "codex", &Link::default())?;
    db.begin_run(id)?;
    assert!(db.begin_run(id + 1).is_err());
    assert_eq!(db.buckets()?.len(), 1);
    Ok(())
}

#[test]
fn rejected_sample_or_project_deletion_rolls_back_all_changes() -> Result<()> {
    let db = Store::memory()?;
    let root = Path::new("/project");
    db.visit(root)?;
    let id = db.create(root, "codex", &Link::default())?;
    let run = db.begin_run(id)?;
    db.0.execute_batch(
        "CREATE TRIGGER block_sample BEFORE INSERT ON usage_minute
         BEGIN SELECT RAISE(ABORT,'sample'); END;
         CREATE TRIGGER block_project BEFORE DELETE ON project
         BEGIN SELECT RAISE(ABORT,'project'); END;",
    )?;
    let mut checkpoint = Metrics::default();
    let sample = Metrics {
        input: 9,
        tokens: 9,
        ..Default::default()
    };
    assert!(db.record(run, &mut checkpoint, &sample, Some(1)).is_err());
    assert_eq!(checkpoint, Metrics::default());
    assert_eq!(db.sessions()?[0].metrics, Metrics::default());
    assert!(db.buckets()?[0].exit.is_none());
    db.0.execute_batch("DROP TRIGGER block_sample;")?;
    db.record(run, &mut checkpoint, &sample, Some(0))?;
    assert!(db.remove_project(root).is_err());
    assert_eq!(db.sessions()?[0].metrics.tokens, 9);
    assert_eq!(db.buckets()?[0].tokens(), 9);
    Ok(())
}

#[test]
fn restores_metadata_without_starting_children() -> Result<()> {
    let db = Store::memory()?;
    let root = Path::new("/project");
    db.visit(root)?;
    for i in 0..100 {
        let id = db.create(root, "codex", &Link::default())?;
        sessions::write_metrics(
            &db.0,
            id,
            &Metrics {
                tokens: i,
                ..Default::default()
            },
        )?;
    }
    let history = db.sessions()?;
    assert!(history.iter().all(|s| s.pid.is_none()));
    assert_eq!(history[99].metrics.tokens, 99);
    db.remove_project(root)?;
    assert!(db.sessions()?.is_empty());
    Ok(())
}

#[test]
fn cumulative_samples_do_not_double_count_or_erase_closed_runs() -> Result<()> {
    let db = Store::memory()?;
    let root = Path::new("/a");
    db.visit(root)?;
    let p = db.add_profile("Work")?;
    db.select_profile(p)?;
    db.budget(p, "100 500")?;
    let parent = db.create(
        root,
        "codex",
        &Link {
            profile: p,
            ..Default::default()
        },
    )?;
    let run = db.begin_run(parent)?;
    let mut old = Metrics::default();
    let mut sample = Metrics {
        model: "demo".into(),
        input: 50,
        output: 20,
        cost_usd: Some(0.7),
        ..Default::default()
    };
    for _ in 0..2 {
        db.record(run, &mut old, &sample, None)?
    }
    sample.output = 45;
    sample.cost_usd = Some(0.9);
    sample.seven_day = Some(Quota {
        used_pct: 33.,
        resets_at: Local::now().timestamp() + 1000,
    });
    db.record(run, &mut old, &sample, Some(0))?;
    let b = db.buckets()?;
    assert_eq!(b.iter().map(Bucket::tokens).sum::<u64>(), 95);
    assert!((b.iter().filter_map(|b| b.cost).sum::<f64>() - 0.9).abs() < 0.0001);
    let l = db.limits()?.remove(0);
    assert_eq!(l.five.unwrap().used_pct, 95.);
    assert_eq!(l.week.unwrap().used_pct, 33.);
    assert_eq!(l.local, [true, false]);
    assert_eq!(db.selected_profile(), p);
    let child = db.create(
        root,
        "claude",
        &Link {
            profile: p,
            parent: Some(parent),
            kind: "review".into(),
            chat: true,
        },
    )?;
    db.set_view(child, false)?;
    assert_eq!(db.sessions()?[1].link.parent, Some(parent));
    db.delete(parent)?;
    assert_eq!(db.sessions()?[0].link.parent, None);
    assert!(!db.buckets()?.is_empty());
    db.remove_project(root)?;
    assert!(db.buckets()?.is_empty());
    Ok(())
}

fn bot_fixture(db: &Store) -> Result<()> {
    db.visit(Path::new("/work"))?;
    db.0.execute_batch(
        "CREATE TABLE bot_config(id INTEGER PRIMARY KEY,root TEXT,agent TEXT,profile INTEGER,archived INTEGER);
         CREATE TABLE bot_job(id INTEGER PRIMARY KEY,bot INTEGER,state TEXT,session INTEGER);
         INSERT INTO bot_config VALUES(7,'/work','codex',0,0),(8,'/work','codex',0,0);
         INSERT INTO bot_job VALUES(42,7,'launching',NULL),(51,8,'launching',NULL);",
    )?;
    Ok(())
}

#[test]
fn bot_session_uses_stable_identity_before_job_acknowledgement_and_after_restart() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("store.sqlite3");
    let db = Store::init(Connection::open(&file)?)?;
    bot_fixture(&db)?;
    let root = Path::new("/work");
    let link = Link {
        kind: "bot".into(),
        ..Default::default()
    };
    assert!(db.create(root, "codex", &link).is_err());
    assert!(db.job_bot_id(7, root, "codex", 0).is_err());
    assert!(db.job_bot_id(42, Path::new("/other"), "codex", 0).is_err());
    assert!(db.job_bot_id(42, root, "claude", 0).is_err());
    assert!(db.job_bot_id(42, root, "codex", 4).is_err());
    let mut sessions = Vec::new();
    for (job, bot) in [(42, 7), (51, 8)] {
        assert_eq!(db.job_bot_id(job, root, "codex", 0)?, bot);
        let session = db.create_bot_session(root, "codex", &link, bot)?;
        assert_eq!(db.session_bot_id(session)?, bot);
        sessions.push((session, bot));
    }
    db.0.execute("DELETE FROM bot_job", [])?;
    drop(db);
    let db = Store::init(Connection::open(&file)?)?;
    for (session, bot) in sessions {
        assert_eq!(db.session_bot_id(session)?, bot);
        db.delete(session)?;
        assert!(db.session_bot_id(session).is_err());
    }
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM session_bot", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    Ok(())
}

#[test]
fn historical_binding_requires_a_unique_job_and_matching_session_details() -> Result<()> {
    let db = Store::memory()?;
    bot_fixture(&db)?;
    let session = db.create(Path::new("/work"), "codex", &Link::default())?;
    db.0.execute(
        "UPDATE bot_job SET state='done',session=?1 WHERE id=42",
        [session],
    )?;
    assert!(
        db.session_bot_id(session).is_err(),
        "plain session cannot claim a job"
    );
    assert!(db.job_bot_id(42, Path::new("/work"), "codex", 0).is_err());
    db.0.execute("UPDATE session_detail SET kind='bot'", [])?;
    db.0.execute("UPDATE bot_job SET session=?1 WHERE id=51", [session])?;
    assert!(db.session_bot_id(session).is_err(), "ambiguous job");
    db.0.execute("DELETE FROM bot_job WHERE id=51", [])?;
    assert_eq!(db.session_bot_id(session)?, 7);
    db.0.execute("DELETE FROM bot_job", [])?;
    assert_eq!(db.session_bot_id(session)?, 7);
    for change in ["agent='claude'", "profile=2", "root='/other'", "archived=1"] {
        let tx = db.0.unchecked_transaction()?;
        tx.execute(&format!("UPDATE bot_config SET {change} WHERE id=7"), [])?;
        assert!(db.session_bot_id(session).is_err(), "{change}");
        tx.rollback()?;
    }
    db.0.execute("DELETE FROM session_bot", [])?;
    assert!(db.session_bot_id(session).is_err(), "missing binding");
    Ok(())
}
