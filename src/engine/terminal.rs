//! Terminal I/O, viewport tracking and frame coalescing.
use super::{Core, Live, Ui, Update};
use crate::{
    jobs, pty,
    terminal_settings::{CellSize, TerminalSettings},
    vt::Input,
};
use anyhow::Result;
use std::{collections::BTreeSet, sync::Arc};

pub(super) struct Views {
    pub(super) active: Option<i64>,
    pub(super) size: (u16, u16),
    pub(super) settings: TerminalSettings,
    pub(super) cell: CellSize,
    visible: BTreeSet<i64>,
    changed: BTreeSet<i64>,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            active: None,
            size: (90, 32),
            settings: TerminalSettings::default(),
            cell: CellSize::default(),
            visible: BTreeSet::new(),
            changed: BTreeSet::new(),
        }
    }
}

impl Views {
    pub(super) fn select(&mut self, id: Option<i64>) {
        self.active = id;
        self.changed.extend(id);
    }

    pub(super) fn show(&mut self, ids: Vec<i64>) {
        let next = ids.into_iter().collect::<BTreeSet<_>>();
        self.changed.extend(next.difference(&self.visible).copied());
        self.visible = next;
    }

    pub(super) fn is_visible(&self, id: i64) -> bool {
        self.active == Some(id) || self.visible.contains(&id)
    }

    pub(super) fn dirty(&self) -> bool {
        !self.changed.is_empty()
    }

    fn take_changed(&mut self) -> impl Iterator<Item = i64> + '_ {
        std::mem::take(&mut self.changed)
            .into_iter()
            .filter(|&id| self.is_visible(id))
    }
}

impl Live {
    fn resize_grid(&mut self, dimensions: (u16, u16), cell: CellSize) -> Result<()> {
        let reply = self.vt.resize(dimensions.0, dimensions.1, cell)?;
        self.pty.resize(pty::size(dimensions, cell))?;
        self.size = dimensions;
        if !reply.is_empty() {
            self.pty.write(&reply)?;
        }
        Ok(())
    }

    fn output(&mut self, ui: &Ui, id: i64, bytes: &[u8]) -> Vec<u8> {
        #[cfg(unix)]
        if !self.clients.is_empty() {
            let shared: Arc<[u8]> = Arc::from(bytes);
            self.clients.retain(|c| c.try_send(shared.clone()).is_ok());
        }
        self.stats.feed(bytes);
        // FinalTerm status reaches the sidebar independently of transcript polling.
        let metrics = self.stats.snapshot();
        if metrics.status != self.last.status || metrics.exit_code != self.last.exit_code {
            self.last.status.clone_from(&metrics.status);
            self.last.exit_code = metrics.exit_code;
            let _ = ui.send_blocking(Update::Metrics(id, metrics));
        }
        self.vt.feed(bytes)
    }
}

impl Core {
    pub(super) fn set_terminal_settings(
        &mut self,
        mut settings: TerminalSettings,
        cell: CellSize,
    ) -> Result<()> {
        settings.normalize();
        let resized = self.views.cell != cell;
        self.views.cell = cell;
        self.views.settings = settings;
        // A lower history limit could discard output. Only new VTs adopt it.
        // Apply geometry to every running session, including hidden panes.
        let mut result = Ok(());
        for (&id, live) in &mut self.live {
            live.vt
                .set_scroll_on_input(self.views.settings.scroll_on_input);
            if resized {
                self.views.changed.insert(id);
                // A process racing with exit mustn't block the other sessions.
                result = result.and(live.resize_grid(live.size, cell));
            }
        }
        result
    }

    pub(super) fn publish_frames(&mut self) -> Result<()> {
        for id in self.views.take_changed() {
            if let Some(live) = self.live.get_mut(&id) {
                let _ = self
                    .ui
                    .send_blocking(Update::Frame(id, Arc::new(live.vt.frame()?)));
            }
        }
        Ok(())
    }

    pub(super) fn set_size(&mut self, id: i64, cols: u16, rows: u16) -> Result<()> {
        let size = (cols.clamp(10, 600), rows.clamp(2, 300));
        if self.views.active == Some(id) {
            self.views.size = size;
        }
        self.resize(id, size.0, size.1)
    }

    pub(super) fn resize(&mut self, id: i64, cols: u16, rows: u16) -> Result<()> {
        if let Some(l) = self.live.get_mut(&id) {
            if l.size != (cols, rows) {
                l.resize_grid((cols, rows), self.views.cell)?;
            }
            self.views.changed.insert(id);
        }
        Ok(())
    }

    pub(super) fn input(&mut self, id: i64, input: Input) -> Result<()> {
        if let Some(l) = self.live.get_mut(&id) {
            if !matches!(input, Input::Scroll(_) | Input::Mouse(..)) && l.initial.take().is_some() {
                if let Some(owner) = l.owner {
                    self.services.event(
                        owner,
                        jobs::Event::Failed("手动接管，已停止自动输入任务".into()),
                    );
                }
                let _ = self.ui.send_blocking(Update::Error(
                    "会话已手动接管，已取消待发送的首条任务".into(),
                ));
            }
            let bytes = l.vt.input(input)?;
            if !bytes.is_empty() {
                l.pty.write(&bytes)?;
            }
            self.views.changed.insert(id);
        }
        Ok(())
    }

    pub(super) fn stream(&mut self, id: i64, generation: u64, event: pty::Event) -> Result<()> {
        let Some(l) = self
            .live
            .get_mut(&id)
            .filter(|l| l.generation == generation)
        else {
            return Ok(());
        };
        match event {
            pty::Event::Output(bytes) => {
                let reply = l.output(&self.ui, id, &bytes);
                if self.views.is_visible(id) {
                    self.views.changed.insert(id);
                }
                if self.views.active == Some(id) {
                    self.refresh = Some(l.root.clone());
                }
                if !reply.is_empty() {
                    l.pty.write(&reply)?;
                }
            }
            pty::Event::Record(row) => l.stats.record(&row),
            pty::Event::Delivered(text) => {
                let notes = l.outbox.take().and_then(|pending| pending.notes);
                self.send(Update::Sent(id, text));
                if let Some(request) = notes {
                    self.notes(request)?;
                }
            }
            pty::Event::Error(e) => {
                if l.outbox.take().is_some()
                    && let Some(owner) = l.owner
                {
                    self.services.event(owner, jobs::Event::Failed(e.clone()));
                }
                self.error(e);
            }
            pty::Event::Exit(code) => self.exited(id, code)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Views;
    #[test]
    fn coalesce_dirty_frames_and_skip_hidden_sessions() {
        let mut views = Views::default();
        views.select(Some(1));
        views.show(vec![2, 2, 3]);
        views.show(vec![2, 4]);
        views.changed.insert(1);
        assert_eq!(views.take_changed().collect::<Vec<_>>(), [1, 2, 4]);
        assert!(!views.dirty());
        views.show(vec![2, 4]);
        assert!(!views.dirty());
        views.show(vec![2, 3]);
        assert_eq!(views.take_changed().collect::<Vec<_>>(), [3]);
    }
}
