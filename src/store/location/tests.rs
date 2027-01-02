use super::*;
use crate::{session::Link, store::Store};
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn change_is_deferred_and_can_be_undone_without_touching_either_store() -> Result<()> {
    let root = tempdir()?;
    let base = prepare(&root.path().join("default"))?;
    let new = prepare(&root.path().join("新 目录"))?;
    let original = Location::load(&base)?;
    let next = original.schedule(Some(&new))?;
    assert_eq!(Location::load(&base)?, next);
    assert_eq!(next.current, base);
    assert_eq!(next.pending.as_ref(), Some(&new));
    assert!(original.schedule(None).is_err(), "stale settings window");
    next.schedule(None)?;
    Location::load(&base)?.activate()?;
    assert_eq!(Location::load(&base)?, original);
    assert!(fs::read_dir(new)?.next().is_none());
    Ok(())
}

#[test]
fn startup_copies_committed_wal_and_owned_data_but_preserves_git_paths() -> Result<()> {
    let root = tempdir()?;
    let base = prepare(&root.path().join("default"))?;
    let new = prepare(&root.path().join("新 目录"))?;
    let old_tree = base.join("worktrees/repo-123/feature");
    let transcript = Path::new("accounts/1/codex/chat.jsonl");
    let bot_log = Path::new("workspaces/1/bots/bot-1/.codex/sessions/chat.jsonl");
    let external = root.path().join("external.jsonl");
    let db = Store::init(Connection::open(base.join("workspaces.sqlite3"))?)?;
    let next = Location::load(&base)?.schedule(Some(&new))?;
    // Last-minute changes after the setting was saved must survive the restart.
    db.select_project(&old_tree)?;
    for path in [base.join(transcript), external.clone(), base.join(bot_log)] {
        let id = db.create(&old_tree, "codex", &Link::default())?;
        db.0.execute(
            "UPDATE session SET transcript_path=?1 WHERE id=?2",
            rusqlite::params![path.to_string_lossy(), id],
        )?;
    }
    let managed = [
        "preferences.json",
        "extensions.json",
        "workspaces/1/bots/bot-1/SOUL.md",
        "workspaces/1/bots/bot-1/skills/release/SKILL.md",
        "workspaces/1/bots/bot-1/.codex/config.toml",
        "workspaces/1/bots/bot-1/mcp/servers.json",
        "workspaces/1/bots/bot-1/.codex/sessions/chat.jsonl",
        "recipes/approval",
        "sandbox/3/config",
        "accounts/1/codex/chat.jsonl",
    ];
    let excluded = [
        "control.path",
        "workspaces/scheduler.lock",
        "worktrees/repo-123/feature/.git",
        "notes.txt",
    ];
    for name in managed.into_iter().chain(excluded) {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, name)?;
    }
    assert!(base.join("workspaces.sqlite3-wal").is_file());
    next.activate()?;
    let active = Location::load(&base)?;
    assert_eq!(active.current, new);
    assert_eq!(active.pending, None);
    let copy = Store::init(Connection::open(new.join("workspaces.sqlite3"))?)?;
    assert_eq!(copy.selected_project()?, Some(old_tree));
    let sessions = copy.sessions()?;
    assert_eq!(sessions[0].metrics.transcript, Some(new.join(transcript)));
    assert_eq!(sessions[1].metrics.transcript, Some(external));
    assert_eq!(sessions[2].metrics.transcript, Some(new.join(bot_log)));
    assert_eq!(
        db.sessions()?[0].metrics.transcript,
        Some(base.join(transcript))
    );
    for name in managed {
        assert_eq!(fs::read_to_string(new.join(name))?, name);
        assert_eq!(fs::read_to_string(base.join(name))?, name);
    }
    for name in excluded.into_iter().chain([LOCATOR]) {
        assert!(!new.join(name).exists());
        assert!(base.join(name).is_file());
    }
    Ok(())
}

#[test]
fn refuses_nested_occupied_and_project_locations_and_rechecks_at_startup() -> Result<()> {
    let root = tempdir()?;
    let base = prepare(&root.path().join("default"))?;
    let nonempty = prepare(&root.path().join("other"))?;
    let project = prepare(&root.path().join("repo"))?;
    fs::write(project.join(".git"), "gitdir: elsewhere")?;
    fs::write(nonempty.join("keep"), "user file")?;
    let location = Location::load(&base)?;
    for invalid in [
        base.clone(),
        root.path().canonicalize()?,
        prepare(&base.join("child"))?,
        prepare(&project.join("data"))?,
        nonempty.clone(),
        nonempty.join("keep"),
    ] {
        assert!(location.schedule(Some(&invalid)).is_err(), "{invalid:?}");
    }
    assert!(!base.join(LOCATOR).exists());
    let dest = prepare(&root.path().join("valid"))?;
    let pending = location.schedule(Some(&dest))?;
    fs::write(dest.join("preferences.json"), "other user's file")?;
    assert!(pending.activate().is_err());
    assert_eq!(
        fs::read_to_string(dest.join("preferences.json"))?,
        "other user's file"
    );
    assert_eq!(Location::load(&base)?.current, base);
    Ok(())
}

#[test]
fn busy_roots_and_broken_database_cannot_publish_a_partial_snapshot() -> Result<()> {
    let root = tempdir()?;
    let base = prepare(&root.path().join("default"))?;
    let new = prepare(&root.path().join("new"))?;
    let next = Location::load(&base)?.schedule(Some(&new))?;
    let db = Store::init(Connection::open(base.join("workspaces.sqlite3"))?)?;
    drop(db);
    fs::write(base.join("preferences.json"), "{}")?;
    for dir in [&base, &new] {
        let _busy = crate::cli::lock_data(dir)?;
        assert!(next.clone().activate().is_err());
        assert_eq!(Location::load(&base)?, next);
    }
    fs::write(base.join("workspaces.sqlite3"), "broken")?;
    assert!(next.clone().activate().is_err());
    assert_eq!(Location::load(&base)?, next);
    assert!(!new.join("preferences.json").exists());
    assert!(!new.join("workspaces.sqlite3").exists());
    assert_eq!(fs::read_to_string(base.join("preferences.json"))?, "{}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn replaced_target_and_linked_profile_root_do_not_escape_the_selected_location() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = tempdir()?;
    let base = prepare(&root.path().join("default"))?;
    let new = prepare(&root.path().join("new"))?;
    let outside = prepare(&root.path().join("outside"))?;
    let next = Location::load(&base)?.schedule(Some(&new))?;
    drop(Store::init(Connection::open(
        base.join("workspaces.sqlite3"),
    )?)?);
    fs::remove_dir(&new)?;
    symlink(&outside, &new)?;
    assert!(next.clone().activate().is_err());
    assert!(fs::read_dir(&outside)?.next().is_none());
    fs::remove_file(&new)?;
    prepare(&new)?;
    symlink(&outside, base.join("accounts"))?;
    assert!(next.clone().activate().is_err());
    assert_eq!(Location::load(&base)?, next);
    Ok(())
}
