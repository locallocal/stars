//! Schedule automatic checks for the selected desktop project on the engine tick.
use super::{Core, Update, project::Scan};
use crate::{
    notes,
    projects::{self, Snapshot},
};
use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

// PTY output and saves bring checks forward. Quiet projects still need to
// pick up changes from external editors and Git operations.
const CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Refresh {
    selected: Option<Arc<Snapshot>>,
    paused: bool,
    watch_notes: bool,
    dirty: bool,
    started: Option<Instant>,
    next: Option<Instant>,
}

impl Refresh {
    pub(super) fn select(&mut self, project: Arc<Snapshot>, now: Instant) {
        self.selected = Some(project);
        self.watch_notes = false;
        self.dirty = false;
        self.next = Some(now + CHECK_INTERVAL);
    }

    pub(super) fn forget(&mut self, root: &Path) {
        if self.selected.as_ref().is_some_and(|s| s.root == root) {
            self.selected = None;
        }
    }

    pub(super) fn mark(&mut self, root: &Path) {
        if !self.dirty && self.selected.as_ref().is_some_and(|s| s.root == root) {
            self.dirty = true;
        }
    }

    pub(super) fn window_active(
        &mut self,
        active: bool,
        jobs: &mpsc::Sender<Scan>,
        now: Instant,
    ) -> Result<()> {
        let resumed = self.paused && active;
        self.paused = !active;
        if resumed {
            self.dirty = true;
            self.next = Some(now);
            self.poll(jobs, now)?;
        }
        Ok(())
    }

    pub(super) fn poll(&mut self, jobs: &mpsc::Sender<Scan>, now: Instant) -> Result<()> {
        // Activity skips the normal idle delay, but keeps the extra backoff
        // on slow repositories even if an agent continuously prints output.
        let deadline = if self.dirty {
            now + CHECK_INTERVAL
        } else {
            now
        };
        if !self.paused
            && self.started.is_none()
            && self.next.is_some_and(|due| deadline >= due)
            && let Some(base) = &self.selected
        {
            jobs.send(Scan::Refresh(base.clone()))?;
            self.started = Some(now);
            self.dirty = false;
        }
        Ok(())
    }

    fn finish(&mut self, base: &Arc<Snapshot>, now: Instant) -> bool {
        let Some(started) = self.started.take() else {
            return false;
        };
        // A manual refresh or an A → B → A switch supersedes even a result
        // for the same path. Preserve activity received during the scan.
        if !self.selected.as_ref().is_some_and(|s| Arc::ptr_eq(s, base)) {
            return false;
        }
        let cost = now.saturating_duration_since(started);
        let interval = cost
            .saturating_mul(10)
            .clamp(CHECK_INTERVAL, Duration::from_secs(30));
        self.next = Some(now + interval);
        true
    }
}

// Compare on the scanner thread. Reuse the original Arc for an unchanged tree.
pub(super) fn snapshot(base: &Arc<Snapshot>) -> Option<Arc<Snapshot>> {
    if base.root.canonicalize().ok()? != base.root {
        return None;
    }
    let current = projects::inspect(&base.root).ok()?;
    if current.root != base.root {
        return None;
    }
    Some(if current == **base {
        base.clone()
    } else {
        Arc::new(current)
    })
}

impl Core {
    pub(super) fn refreshed(&mut self, base: Arc<Snapshot>, snapshot: Option<Arc<Snapshot>>) {
        if !self.refresh.finish(&base, Instant::now()) {
            return;
        }
        let Some(s) = snapshot else { return };
        if Arc::ptr_eq(&base, &s) {
            // Identical Git line counts can still hide different file contents.
            let _ = self.ui.try_send(Update::CheckPreview(s.root.clone()));
        } else {
            self.refresh.selected = Some(s.clone());
            self.send(Update::Project(s.clone(), false));
        }
        if self.refresh.watch_notes
            && let Ok(notes) = notes::refresh(&self.db.0, &s)
        {
            self.publish_notes(s.root.clone(), notes);
        }
    }

    pub(super) fn publish_notes(&mut self, root: PathBuf, notes: Vec<notes::Note>) {
        if self
            .refresh
            .selected
            .as_ref()
            .is_some_and(|s| s.root == root)
        {
            self.refresh.watch_notes = notes.iter().any(|n| n.sent && !n.resolved);
        }
        self.send(Update::Notes(root, notes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_coalesce_and_only_follow_the_selected_project() -> Result<()> {
        let (jobs, scans) = mpsc::channel();
        let mut refresh = Refresh::default();
        let now = Instant::now();
        let project = Arc::new(Snapshot {
            root: "work".into(),
            ..Default::default()
        });
        refresh.poll(&jobs, now)?;
        refresh.select(project.clone(), now);
        refresh.mark(Path::new("other"));
        refresh.poll(&jobs, now)?;
        assert!(scans.try_recv().is_err());

        refresh.mark(&project.root);
        refresh.poll(&jobs, now)?;
        refresh.mark(&project.root);
        refresh.poll(&jobs, now)?;
        assert!(matches!(scans.try_recv()?, Scan::Refresh(s) if Arc::ptr_eq(&s, &project)));
        assert!(scans.try_recv().is_err());
        assert!(refresh.finish(&project, now));
        refresh.poll(&jobs, now)?;
        assert!(matches!(scans.try_recv()?, Scan::Refresh(_)));

        // A fresh selection of the same directory invalidates the older scan.
        refresh.select(Arc::new((*project).clone()), now);
        assert!(!refresh.finish(&project, now));
        refresh.poll(&jobs, now)?;
        assert!(scans.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn quiet_checks_pause_resume_and_back_off_for_slow_scans() -> Result<()> {
        let (jobs, scans) = mpsc::channel();
        let mut refresh = Refresh::default();
        let now = Instant::now();
        let project = Arc::new(Snapshot::default());
        refresh.select(project.clone(), now);
        refresh.window_active(false, &jobs, now)?;
        let later = now + CHECK_INTERVAL;
        refresh.poll(&jobs, later)?;
        assert!(scans.try_recv().is_err());
        refresh.window_active(true, &jobs, later)?;
        assert!(matches!(scans.try_recv()?, Scan::Refresh(_)));
        let end = later + Duration::from_secs(1);
        assert!(refresh.finish(&project, end));
        refresh.mark(&project.root);
        refresh.poll(&jobs, end)?;
        assert!(scans.try_recv().is_err());
        refresh.poll(&jobs, end + CHECK_INTERVAL)?;
        assert!(matches!(scans.try_recv()?, Scan::Refresh(_)));
        Ok(())
    }
}
