//! Session navigation, pane selection and preview restoration.
use super::*;
#[derive(Default)]
pub(super) struct State {
    pub(super) items: Vec<Session>,
    pub(super) current: Option<i64>,
    pub(super) frames: HashMap<i64, Arc<Frame>>,
    pub(super) feeds: HashMap<i64, chat::Feed>,
}

impl State {
    pub(super) fn frame(&self) -> &Frame {
        static EMPTY: std::sync::LazyLock<Frame> = std::sync::LazyLock::new(Frame::default);
        self.current
            .and_then(|id| self.frames.get(&id))
            .map_or(&EMPTY, Arc::as_ref)
    }

    // Exit codes are live events, not part of the database snapshot.
    pub(super) fn replace(&mut self, mut incoming: Vec<Session>) {
        let exits: HashMap<_, _> = self.items.iter().map(|s| (s.id, s.exit)).collect();
        for session in &mut incoming {
            if let Some(&exit) = exits.get(&session.id) {
                session.exit = exit;
            }
        }
        let ids: HashSet<_> = incoming.iter().map(|s| s.id).collect();
        self.frames.retain(|id, _| ids.contains(id));
        self.feeds.retain(|id, _| ids.contains(id));
        self.items = incoming;
    }
    pub(super) fn active(&self) -> Option<&Session> {
        self.items.iter().find(|s| Some(s.id) == self.current)
    }
    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.items.iter().filter(|s| s.pid.is_some()).count()
    }

    pub(super) fn next_running(&self) -> Option<i64> {
        let ids = self
            .items
            .iter()
            .filter(|s| s.pid.is_some() && !s.bot_managed())
            .map(|s| s.id);
        let first = ids.clone().next();
        ids.skip_while(|id| Some(*id) != self.current)
            .nth(1)
            .or(first)
    }
}

impl Workspace {
    pub(super) fn root(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| p.root.clone())
    }
    pub(super) fn switch(&mut self, id: Option<i64>) {
        if self
            .inspector
            .preview
            .as_ref()
            .is_some_and(inspector::Preview::dirty)
        {
            self.inspector.park_preview();
        }
        if self.panes.multi()
            && let Some(old) = self.library.current
            && let Some(mut p) = self.inspector.preview.take()
        {
            p.end_drag();
            p.cancel_open();
            self.inspector
                .pinned
                .insert(old, (p, self.inspector.preview_scroll.clone()));
        }
        self.inspector.preview = None;
        self.inspector.pending = None;
        self.terminal.selection = None;
        self.terminal.selected_text = None;
        self.marked.clear();
        if let Some(feed) = self.feed() {
            feed.clear_selection();
        }
        self.panes.select(self.library.current, id);
        self.library.current = id;
        self.inspector
            .pinned
            .retain(|id, _| self.panes.contains(*id));
        self.restore_view();
        self.split = false;
        self.chat_focus = true;
        self.terminal.last_size.set((0, 0));
        self.send(Cmd::Select(id));
    }
    pub(super) fn restore_view(&mut self) {
        if self.deck != Some(Deck::ProjectHome)
            && let Some(id) = self.library.current
            && self.inspector.preview.is_none()
            && self
                .library
                .active()
                .is_some_and(|s| Some(&s.root) == self.root().as_ref())
            && let Some((p, scroll)) = self.inspector.pinned.remove(&id)
        {
            if !p.diff
                && let Some(root) = self.root()
                && self.inspector.restore_draft(&root, &p.path)
            {
                return;
            }
            self.inspector.preview = Some(p);
            self.inspector.preview_scroll = scroll;
        }
    }
    pub(super) fn activate(&mut self, id: i64) {
        if let Some(s) = self.library.items.iter().find(|s| s.id == id).cloned() {
            if Some(&s.root) != self.root().as_ref() {
                self.busy = true;
                self.send(Cmd::Inspect(s.root.clone()));
            }
            if s.pid.is_some() {
                self.switch(Some(id));
            } else {
                self.busy = true;
                self.send(Cmd::Start(s.root, s.agent, Some(id), s.link));
            }
        }
    }
}
