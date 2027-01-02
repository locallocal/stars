//! Engine updates are applied on the GPUI thread in channel order.
use super::*;
impl Workspace {
    pub(super) fn update(&mut self, mut event: Update, window: &mut Window, cx: &mut Cx) {
        let catalog = &self.workspace.catalog;
        if catalog.active != 0 {
            match &mut event {
                Update::Runs(crate::runs::Event::Snapshot(runs)) => {
                    runs.retain(|r| catalog.projects.contains_key(&r.root))
                }
                Update::Bots(crate::bots::Event::Snapshot(data))
                    if data
                        .bots
                        .first()
                        .is_some_and(|b| b.workspace != catalog.active) =>
                {
                    return;
                }
                Update::Frame(id, _)
                    if self.library.current != Some(*id)
                        && !self.library.items.iter().any(|s| s.id == *id) =>
                {
                    return;
                }
                _ => (),
            }
        }
        self.observe_notification(&event, cx);
        match event {
            Update::RunPreviewError(id, e) => {
                if self.run_preview.as_ref().is_some_and(|p| p.0 == id) {
                    self.close_run_preview();
                    self.error = Some(e);
                }
            }
            Update::Hosts(e) => self.hosts_event(e, cx),
            Update::Remote(e) => self.remote = e,
            Update::Runs(e) => self.runs_event(e, cx),
            Update::Bots(e) => self.bots_event(e, cx),
            Update::Race(e) => self.race_event(e, cx),
            Update::Issues(e) => self.issues_event(e),
            Update::Profiles(p, id) => {
                self.profiles = p;
                self.profile = id;
                if let Some(Dialog::Budget(target) | Dialog::DeleteProfile(target)) =
                    self.dialog.active
                    && !self.profiles.iter().any(|account| account.id == target)
                {
                    self.dismiss_dialog();
                }
            }
            Update::Limits(l) => self.limits = l,
            Update::Buckets(b) => self.replace_buckets(b),
            Update::Notes(root, notes) => {
                if self.root() == Some(root) {
                    self.inspector.notes = notes;
                    self.note_updated();
                }
            }
            Update::Address(root, address) => {
                if self.root() == Some(root) {
                    self.inspector.address = address.unwrap_or_default();
                }
            }
            Update::Picked(root, text) => self.receive_pick(root, text),
            Update::Sent(id, text) => {
                let f = self.session_feed(id);
                f.sending = false;
                if f.editor.text == text {
                    f.editor = Default::default();
                }
                f.add_prompt(text);
            }
            Update::Messages(id, messages) => {
                let f = self.session_feed(id);
                f.receive(messages);
            }
            Update::Hook(id, m) => {
                self.session_feed(id).hook(m);
            }
            Update::Seed(id, text) => self.seed_draft(id, text),
            Update::Symbols(id, q, items) => {
                if let Some(f) = self.library.feeds.get_mut(&id)
                    && f.editor.mention() == Some(q.as_str())
                {
                    f.symbols = items;
                }
            }

            Update::Workspace(data) => self.sync_workspace(*data, cx),
            Update::Library(roots, sessions) => self.sync_library(roots, sessions, cx),
            Update::Detected(list, paths, discovery) => {
                let refresh_default = matches!(self.dialog.active, Some(Dialog::Quick))
                    && !self.dialog.quick_search
                    && self.dialog.index == self.quick_default();
                self.launcher.available = list;
                self.launcher.launchers = paths;
                self.launcher.discovery = discovery;
                if refresh_default {
                    self.dialog.index = self.quick_default();
                }
            }
            Update::Project(project, select) => self.show_project(project, select, cx),
            Update::CheckPreview(root) => {
                if self.project.as_ref().is_some_and(|p| p.root == root) {
                    self.refresh_readonly_preview(cx);
                }
            }
            Update::Preview(root, path, diff, contents) => {
                self.show_preview(root, path, diff, contents, cx)
            }
            Update::Started(s) => {
                self.busy = false;
                let id = s.id;
                self.library.items.retain(|old| old.id != id);
                self.library.items.push(s);
                self.library.feeds.entry(id).or_default().restart();
                self.obs.visible = false;
                if self.deck != Some(Deck::Settings) {
                    self.deck = None;
                }
                self.switch(Some(id));
            }
            Update::Frame(id, f) => self.receive_frame(id, f, cx),
            Update::Metrics(id, m) => {
                if let Some(s) = self.library.items.iter_mut().find(|s| s.id == id) {
                    s.metrics = m;
                }
            }
            Update::Exited(id, code) => {
                if let Some(feed) = self.library.feeds.get_mut(&id) {
                    feed.sending = false;
                }
                if let Some(s) = self.library.items.iter_mut().find(|s| s.id == id) {
                    s.pid = None;
                    s.exit = Some(code);
                }
                self.sync_children(cx);
            }
            Update::Guard(target, ports, unknown, running) => {
                self.close_checked(target, ports, unknown, running)
            }
            Update::Health(sample) => self.track_health(sample),
            Update::Unavailable(e) => {
                self.disconnected = true;
                if self.bot_editor_locked() {
                    self.bot_created(Err(e.clone()));
                }
                self.operation_failed(e);
            }
            Update::Error(e) => self.operation_failed(e),
            Update::Quit => {
                self.remember_layout();
                for (_, handle) in self.panes.windows.drain() {
                    let _ = handle.update(cx, |_, w, _| w.remove_window());
                }
                window.remove_window();
            }
        }
    }
    fn seed_draft(&mut self, id: i64, text: String) {
        if !self.library.items.iter().any(|s| s.id == id) {
            return;
        }
        if self.run_preview.as_ref().is_some_and(|p| p.0 == id) && self.deck == Some(Deck::Runs) {
            self.library
                .feeds
                .entry(id)
                .or_default()
                .editor
                .append(&text);
            self.error = Some(tr!("元素与截图已加入 #{0} 的对话草稿", id));
        } else if self.library.current == Some(id) {
            self.stage_feedback(&text);
        } else {
            self.library
                .feeds
                .entry(id)
                .or_default()
                .editor
                .append(&text);
        }
    }

    fn sync_library(&mut self, roots: Vec<PathBuf>, sessions: Vec<Session>, cx: &mut Cx) {
        self.resume_feeds(&sessions);
        self.library.replace(sessions);
        self.sync_children(cx);
        self.panes.retain(&self.library.items);
        if !self.layout.collapsed_projects.is_empty() && self.roots != roots {
            self.layout
                .collapsed_projects
                .retain(|root| roots.contains(root));
        }
        self.roots = roots;
        if self.roots.is_empty()
            && self
                .workspace
                .restore
                .as_ref()
                .is_some_and(|v| matches!(v.page.as_str(), "assistants" | "hosts"))
        {
            self.restore_space_view(false);
        }
        let removed = self
            .project
            .as_ref()
            .is_some_and(|p| !self.roots.contains(&p.root));
        if removed {
            self.deck = None;
            self.project = None;
            self.inspector.reset_project();
        }
        if self.library.current.is_some() && self.library.active().is_none() {
            self.select_remaining_pane();
        }
        if removed
            && self.library.current.is_none()
            && let Some(next) = self.roots.first()
        {
            self.send(Cmd::Inspect(next.clone()));
        }
        self.inspector
            .pinned
            .retain(|id, _| self.panes.contains(*id));
    }

    fn show_project(&mut self, project: Arc<Snapshot>, select: bool, cx: &mut Cx) {
        let changed = self.root().as_ref() != Some(&project.root);
        if !select && changed {
            return;
        }
        if select {
            self.launcher.loading_project = false;
            self.busy = false;
            if changed {
                if self.library.active().is_none_or(|s| s.root != project.root) {
                    self.switch(None);
                }
                self.inspector.reset_project();
            }
        }
        if changed {
            self.runs = Default::default();
            self.race = Default::default();
            self.issues = Default::default();
            if self.run_preview.is_some() {
                self.close_run_preview();
            }
        }
        self.project = Some(project);
        if select {
            self.restore_space_view(changed);
            self.restore_view();
        } else {
            self.refresh_readonly_preview(cx);
        }
        self.rebuild_tree();
    }

    fn show_preview(
        &mut self,
        root: PathBuf,
        path: String,
        diff: bool,
        contents: String,
        cx: &mut Cx,
    ) {
        if self.project.as_ref().is_some_and(|p| p.root == root)
            && self.inspector.accept_preview(path, diff, &contents)
            && let Some(preview) = &self.inspector.preview
        {
            preview.highlight(cx);
            self.locate_note();
            self.marked.clear();
        }
    }

    fn close_checked(
        &mut self,
        target: Option<i64>,
        ports: Vec<u16>,
        unknown: bool,
        running: usize,
    ) {
        self.checking = false;
        // The visible library excludes live sessions in other workspaces.
        if (running == 0 || (target.is_none() && !self.settings.prefs.confirm_quit))
            && ports.is_empty()
            && !unknown
        {
            self.send(Cmd::Close(target));
        } else {
            self.dialog.active = Some(Dialog::Confirm {
                target,
                ports,
                unknown,
                running,
            });
        }
    }

    fn receive_pick(&mut self, root: PathBuf, text: String) {
        if self.project.as_ref().is_none_or(|p| p.root != root) {
            return;
        }
        self.inspector.picked = Some(text);
        if !self.insert_browser_selection() {
            self.open_tab(InspectorTab::Browser);
        }
    }

    fn receive_frame(&mut self, id: i64, f: Arc<Frame>, cx: &mut Cx) {
        if let Some(handle) = self.panes.windows.get(&id) {
            let _ = handle.update(cx, |child, _, cx| {
                child.library.frames.insert(id, f.clone());
                cx.notify();
            });
        }
        self.library.frames.insert(id, f);
    }

    fn track_health(&mut self, sample: engine::HealthSample) {
        if self.obs.visible && self.last_report.elapsed().as_secs() >= 4 {
            self.last_report = std::time::Instant::now();
            self.send(Cmd::Dashboard);
        }
        observatory::record_sample(Rc::make_mut(&mut self.health), sample);
    }
}
