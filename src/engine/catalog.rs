//! Assemble desktop snapshots from persisted records and current live data.
use super::{Core, Update};
use crate::agents::{SearchPath, executable, is_program, programs};
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, path::PathBuf};

impl Core {
    pub(super) fn detect(&self) -> Result<()> {
        let paths = self.db.launchers()?;
        let result = SearchPath::new().detect(&paths);
        let available = programs()
            .map(|p| p.id)
            .filter(|id| result.resolved.contains_key(id))
            .collect();
        self.send(Update::Detected(available, paths, result));
        Ok(())
    }
    pub(super) fn library(&self) -> Result<()> {
        let mut sessions = self.db.launchable_sessions()?;
        for s in &mut sessions {
            if let Some(l) = self.live.get(&s.id) {
                s.pid = Some(l.pty.pid());
                s.metrics = l.stats.snapshot();
            }
        }
        self.send(Update::Workspace(Box::new(self.db.catalog()?)));
        self.send(Update::Library(self.db.roots()?, sessions));
        Ok(())
    }
    pub(super) fn profiles(&self) -> Result<()> {
        self.send(Update::Profiles(
            self.db.profiles()?,
            self.db.selected_profile(),
        ));
        self.send(Update::Limits(self.db.limits()?));
        Ok(())
    }

    pub(super) fn configure(&self, id: &str, path: Option<PathBuf>) -> Result<()> {
        ensure!(is_program(id), "未知的启动程序");
        if let Some(p) = &path {
            ensure!(executable(p), "所选文件无法执行，请检查路径与执行权限");
        }
        self.db.set_launcher(id, path.as_deref())?;
        self.detect()
    }

    pub(super) fn dashboard(&self) -> Result<()> {
        let mut data = self.db.buckets()?;
        let active: BTreeSet<_> = self.live.values().map(|l| l.run).collect();
        let now = chrono::Local::now().timestamp();
        for row in &mut data {
            if active.contains(&row.run) {
                row.stop = now;
            }
        }
        self.send(Update::Buckets(data));
        self.send(Update::Limits(self.db.limits()?));
        Ok(())
    }
}
