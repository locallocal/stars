use super::*;

impl Workspace {
    pub(in crate::ui) fn hosts_event(&mut self, event: Event, cx: &mut Cx) {
        let h = &mut self.hosts;
        match event {
            Event::Snapshot(fleet) => {
                h.watching
                    .retain(|id| fleet.configs.iter().any(|c| c.id == *id));
                h.samples.retain(|id, _| h.watching.contains(id));
                h.failures.retain(|id, _| h.watching.contains(id));
                h.fleet = fleet;
                if h.selected.is_some_and(|id| h.get(id).is_none()) {
                    h.selected = None;
                    h.pending = None;
                }
            }
            Event::Added(id) => {
                h.selected = Some(id);
                h.draft = None;
                h.notice = Some(("目标已保存，选择程序后可连接".ui_text().to_string(), GREEN));
            }
            Event::Watching(id, enabled) => {
                if enabled {
                    h.watching.insert(id);
                } else {
                    h.watching.remove(&id);
                    h.samples.remove(&id);
                    h.failures.remove(&id);
                }
            }
            Event::Sample(id, result) if h.watching.contains(&id) => match result {
                Ok(sample) => {
                    h.failures.remove(&id);
                    let samples = h.samples.entry(id).or_default();
                    if samples.len() >= 24 {
                        samples.remove(0);
                    }
                    samples.push(sample);
                }
                Err(e) => {
                    h.failures.insert(id, e);
                }
            },
            Event::Sample(..) => (),
            Event::Error(msg) => h.notice = Some((msg, RED)),
        }
        cx.notify();
    }

    fn confirm_host_change(&mut self, pending: Option<Pending>) {
        if let Some(change) = pending
            && let Some(cfg) = self.hosts.get(change.id())
        {
            match change {
                Pending::Launch(id, agent) => {
                    if self.root().as_ref() != Some(&cfg.root) {
                        self.send(Cmd::Inspect(cfg.root.clone()));
                    }
                    self.send(Cmd::OpenHost(id, agent.into()));
                }
                Pending::Watch(id) => self.send(Cmd::Hosts(Request::Watch(id, true))),
                Pending::Remove(id) => {
                    if self.host_active(Some(id)).next().is_some() {
                        self.hosts.notice =
                            Some(("请先关闭这个目标的活动终端".ui_text().to_string(), GOLD));
                    } else {
                        self.send(Cmd::Hosts(Request::Remove(id)));
                    }
                }
            }
        }
    }

    pub(in crate::ui) fn hosts_action(&mut self, a: Action, cx: &mut Cx) {
        self.hosts.notice = None;
        let pending = self.hosts.pending.take();
        match a {
            Action::Select(id) => {
                self.deck = Some(Deck::Hosts);
                self.obs.visible = false;
                self.hosts.selected = id;
                self.hosts.draft = None;
                self.send(Cmd::Hosts(Request::Refresh));
            }
            Action::Refresh => self.send(Cmd::Hosts(Request::Refresh)),
            Action::New => self.host_add_draft(),
            Action::Duplicate(id) => self.host_copy_draft(id),
            Action::Kind(kind) => self.host_change_kind(kind),
            Action::Bind(path) => {
                if let Some(d) = &mut self.hosts.draft {
                    d.root = path
                }
            }
            Action::Edit(field) => self.host_edit(field),
            Action::Network => {
                if let Some(d) = &mut self.hosts.draft {
                    d.network = !d.network
                }
            }
            Action::Save => self.host_save_draft(),
            Action::Close => self.hosts.draft = None,
            Action::Launch(id, agent) => self.hosts.pending = Some(Pending::Launch(id, agent)),
            Action::Watch(id) => {
                if self.hosts.watching.contains(&id) {
                    self.send(Cmd::Hosts(Request::Watch(id, false)))
                } else {
                    self.hosts.pending = Some(Pending::Watch(id));
                }
            }
            Action::Remove(id) => self.hosts.pending = Some(Pending::Remove(id)),
            Action::Confirm => self.confirm_host_change(pending),
            Action::Cancel | Action::Dismiss => (),
        }
        cx.notify();
    }
}
