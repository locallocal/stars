use super::*;
use super::{
    adoption::prepare_pr,
    verification::score,
    worktree::{git_text, head},
};
use crate::jobs::Owner;
use anyhow::bail;
use std::fs;
use std::time::Duration;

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
    let store = Store::memory()?;
    store.select_project(&root)?;
    let db = store.0;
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
fn failed_candidate_does_not_launch_a_solo_race() -> Result<()> {
    let f = setup()?;
    let root = &f.summary.root;
    let (tx, rx) = mpsc::sync_channel(4);
    let start = |second: &str| {
        create(
            &f.db,
            &tx,
            root.clone(),
            vec!["codex".into(), second.into()],
            "inspect".into(),
            0,
            None,
        )
    };
    assert!(start("shell").is_err());
    let occupied = format!("wt/race-{}-claude", f.summary.id + 1);
    git_text(root, &["branch", &occupied])?;
    let id = start("claude")?;
    let candidates = entries(&f.db, id)?;
    assert_eq!(candidates.len(), 2);
    assert!(candidates[0].has_worktree());
    assert!(!candidates[1].has_worktree());
    assert!(candidates.iter().all(|entry| !entry.active));
    assert!(rx.try_recv().is_err());
    assert_eq!(git_text(root, &["rev-parse", &occupied])?, f.summary.base);
    Ok(())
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
fn previously_registered_worktrees_remain_reviewable_after_switching_data_roots() -> Result<()> {
    let f = setup()?;
    let root = &f.summary.root;
    let entry = &f.agents[0];
    let previous = root
        .with_file_name("previous data")
        .join(entry.path.strip_prefix(Store::directory()?)?);
    fs::create_dir_all(previous.parent().unwrap())?;
    let sibling = root.with_file_name(format!(
        "demo repo-wt-race-{}-{}",
        f.summary.id, entry.agent
    ));
    let relocate = |entry: &Entry, destination: PathBuf| -> Result<Entry> {
        crate::projects::run(
            crate::projects::git(root)
                .args(["worktree", "move", "--"])
                .arg(&entry.path)
                .arg(&destination),
        )?;
        Ok(Entry {
            path: destination,
            ..entry.clone()
        })
    };
    let historical = relocate(entry, previous)?;
    assert!(worktree::check_entry(&f.summary, entry).is_err());
    assert_eq!(
        worktree::check_entry(&f.summary, &historical)?,
        f.summary.base
    );
    let legacy = relocate(&historical, sibling)?;
    assert_eq!(worktree::check_entry(&f.summary, &legacy)?, f.summary.base);
    let unexpected = relocate(&legacy, root.with_file_name("unexpected"))?;
    assert!(worktree::check_entry(&f.summary, &unexpected).is_err());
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
fn wide_and_long_candidate_shows_every_row_and_rechecks_the_tail() -> Result<()> {
    let f = setup()?;
    let e = &f.agents[0];
    let file = e.path.join("code.txt");
    let body = format!("{}{}tail\n", "x\n".repeat(50_001), "界".repeat(15_000));
    fs::write(&file, &body)?;
    let patch = inspect(&f.summary, e)?;
    let review = patch.review;
    assert!(review.problem.is_empty());
    assert_eq!((review.added, review.deleted), (50_002, 1));
    assert!(
        std::str::from_utf8(&patch.raw)?
            .lines()
            .eq(review.lines.iter().map(String::as_str))
    );
    assert_eq!(review.widest, Some(review.lines.len() - 1));
    assert!(review.lines.last().unwrap().ends_with("界tail"));
    let approved = Approval {
        race: f.summary.id,
        entry: e.id,
        method: Method::Squash,
        revision: review.revision,
        repo: None,
    };
    fs::write(&file, body.replace("tail", "edit"))?;
    let error = adopt(&f.db, &approved).unwrap_err();
    assert!(error.to_string().contains("差异已变化"));
    assert_eq!(head(&f.summary.root)?, f.summary.base);
    Ok(())
}

#[test]
fn candidate_byte_limits_reject_the_whole_preview() -> Result<()> {
    let f = setup()?;
    let e = &f.agents[0];
    let file = e.path.join("code.txt");
    fs::write(&file, vec![b'x'; crate::projects::MAX_BYTES + 1])?;
    let err = inspect(&f.summary, e).err().unwrap();
    assert!(err.to_string().contains("512 KiB"));
    let text = "x".repeat(400 * 1024);
    fs::write(file, &text)?;
    fs::write(e.path.join("other.txt"), &text)?;
    let err = inspect(&f.summary, e).err().unwrap();
    assert!(err.to_string().contains("768 KiB"));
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
