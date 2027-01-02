//! Snapshot only owned data. A linked checkout must stay at the path recorded
//! by Git and by the session/race tables, even after the database moves.
use super::{Location, UNAVAILABLE};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, MAIN_DB, OpenFlags, params};
use std::{fs, path::Path};

const DB: &str = "workspaces.sqlite3";
const MANAGED: [&str; 6] = [
    "preferences.json",
    "extensions.json",
    "accounts",
    "workspaces",
    "recipes",
    "sandbox",
];

impl Location {
    pub(crate) fn activate_pending() -> Result<()> {
        if let Some(location) = Self::configured()? {
            location.activate()?;
        }
        Ok(())
    }

    pub(super) fn activate(mut self) -> Result<()> {
        let Some(target) = self.pending.as_ref() else {
            return Ok(());
        };
        let _source = crate::cli::lock_data(&self.current)?;
        ensure!(Self::load(&self.base)? == self, UNAVAILABLE);
        ensure!(target.canonicalize()? == *target, UNAVAILABLE);
        self.validate(target)?;
        let _destination = crate::cli::lock_data(target)?;
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let stage = builder.prefix(".stars-").tempdir_in(target)?;
        self.snapshot(stage.path(), target)?;

        // The locator is the commit point. If copying fails, the private stage
        // is discarded and all processes continue to resolve the original root.
        ensure!(target.canonicalize()? == *target, UNAVAILABLE);
        let files = fs::read_dir(stage.path())?.collect::<std::io::Result<Vec<_>>>()?;
        for entry in files {
            let dest = target.join(entry.file_name());
            ensure!(
                matches!(dest.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
                UNAVAILABLE
            );
            fs::rename(entry.path(), dest)?;
        }
        self.current = target.to_owned();
        self.pending = None;
        self.save()
    }

    fn snapshot(&self, stage: &Path, target: &Path) -> Result<()> {
        for name in MANAGED {
            let path = self.current.join(name);
            if path.try_exists()? {
                let kind = path.symlink_metadata()?.file_type();
                ensure!(
                    if name.ends_with(".json") {
                        kind.is_file()
                    } else {
                        kind.is_dir()
                    },
                    UNAVAILABLE
                );
                copy_item(&path, &stage.join(name), name == "workspaces")?;
            }
        }

        // SQLite's backup API includes committed WAL pages, without carrying
        // over volatile -shm, -wal or IPC state from the previous process.
        let source = self.current.join(DB);
        ensure!(source.symlink_metadata()?.is_file(), UNAVAILABLE);
        let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let copy = stage.join(DB);
        db.backup(MAIN_DB, &copy, None)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&copy, fs::Permissions::from_mode(0o600))?;
        }
        // Only managed CLI homes move. Project roots, linked worktrees and
        // external CLI transcripts retain their absolute paths.
        let snapshot = Connection::open(copy)?;
        for scope in ["accounts", "workspaces"] {
            let prefix =
                |dir: &Path| format!("{}{}", dir.join(scope).display(), std::path::MAIN_SEPARATOR);
            snapshot.execute(
                "UPDATE session SET transcript_path = ?2 || substr(transcript_path, length(?1)+1)
                 WHERE instr(transcript_path, ?1) = 1",
                params![prefix(&self.current), prefix(target)],
            )?;
        }
        Ok(())
    }
}

fn copy_item(src: &Path, dest: &Path, bot_root: bool) -> Result<()> {
    let kind = src.symlink_metadata()?.file_type();
    if kind.is_dir() {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            if bot_root && entry.file_name() == "scheduler.lock" {
                continue;
            }
            copy_item(&entry.path(), &dest.join(entry.file_name()), false)?;
        }
    } else if kind.is_file() {
        fs::copy(src, dest).context("无法复制应用数据")?;
    } else if kind.is_symlink() {
        // Copy the link itself, never traverse external paths or cycles.
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(src)?, dest)?;
        #[cfg(windows)]
        anyhow::bail!("应用数据目录包含无法复制的链接");
    }
    Ok(())
}
