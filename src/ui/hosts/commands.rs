use super::*;

impl State {
    fn set_draft(&mut self, draft: Option<Draft>) {
        self.input.blur();
        self.picker = None;
        self.invalid = None;
        self.form_scroll = ScrollHandle::new();
        self.mapping = None;
        self.draft = draft;
    }

    fn invalid_field(&self, draft: &Draft) -> Option<(Edit, &'static str)> {
        if !(1..=40).contains(&draft.name.chars().count()) {
            return Some((Edit::Name, "请输入 1–40 个字的名称"));
        }
        if self
            .fleet
            .configs
            .iter()
            .any(|cfg| Some(cfg.id) != self.mapping && cfg.name.eq_ignore_ascii_case(&draft.name))
        {
            return Some((Edit::Name, "工作区中已有同名环境"));
        }
        for &field in input::fields(draft) {
            if field.text(draft).is_empty() {
                return Some((field, "请填写此项"));
            }
        }
        if !draft.root.as_os_str().is_empty()
            && draft.kind.remote()
            && !reconnect(draft.kind, &draft.session)
            && !draft.directory.starts_with('/')
        {
            return Some((Edit::Directory, "请输入以 / 开头的远端绝对路径"));
        }
        None
    }
}

impl Workspace {
    fn host_add_draft(&mut self) {
        if self.hosts.draft.is_none() {
            let root = self
                .root()
                .or_else(|| self.roots.first().cloned())
                .unwrap_or_default();
            self.hosts.set_draft(Some(Draft {
                root,
                ..Default::default()
            }));
        }
        self.host_edit(Edit::Name);
    }

    fn host_copy_draft(&mut self, id: i64) {
        if let Some(cfg) = self.hosts.get(id) {
            let mut draft = location(cfg, self.root().unwrap_or_default());
            draft.name = tr!("{0} 副本", draft.name);
            self.hosts.set_draft(Some(draft));
            self.host_edit(Edit::Name);
        }
    }

    fn host_map_draft(&mut self, id: i64) {
        let Some(root) = self.root().or_else(|| self.roots.first().cloned()) else {
            self.hosts.notice = Some(("请先打开一个项目".ui_text().to_string(), GOLD));
            return;
        };
        if let Some(cfg) = self.hosts.get(id) {
            let draft = location(cfg, root);
            let first = if cfg.kind == Kind::Starsd {
                Edit::Session
            } else {
                Edit::Directory
            };
            self.hosts.set_draft(Some(draft));
            self.hosts.mapping = Some(id);
            self.host_edit(first);
        }
    }

    fn host_change_kind(&mut self, kind: Kind) {
        let Some(d) = &mut self.hosts.draft else {
            return;
        };
        self.hosts.invalid = None;
        self.hosts.input.blur();
        self.marked.clear();
        if d.kind != kind && !(d.kind.remote() && kind.remote()) {
            d.target.clear();
            d.directory.clear();
        }
        if kind != Kind::Starsd {
            d.session.clear();
        }
        if kind != Kind::Docker {
            d.network = false;
        }
        d.kind = kind;
    }

    fn host_save_draft(&mut self) {
        let Some(mut draft) = self.hosts.draft.clone() else {
            return;
        };
        for value in [
            &mut draft.name,
            &mut draft.target,
            &mut draft.directory,
            &mut draft.session,
        ] {
            *value = value.trim().to_owned();
        }
        if reconnect(draft.kind, &draft.session) {
            draft.directory.clear();
        }
        if let Some((field, message)) = self.hosts.invalid_field(&draft) {
            self.hosts.invalid = Some((field, message));
            self.host_edit(field);
            return;
        }
        if !draft.root.as_os_str().is_empty() && !self.roots.contains(&draft.root) {
            self.hosts.notice = Some(("请重新选择已打开的项目".ui_text().to_string(), RED));
            return;
        }
        // Filesystem checks, launcher fingerprinting and storage stay on the fleet worker.
        self.hosts.input.blur();
        let request = match self.hosts.mapping {
            Some(id) => Request::Bind(id, draft),
            None => Request::Add(self.workspace.catalog.active, draft),
        };
        self.send(Cmd::Hosts(request));
    }

    pub(in crate::ui) fn hosts_event(&mut self, event: Event, cx: &mut Cx) {
        let h = &mut self.hosts;
        match event {
            Event::Snapshot(fleet) => {
                if self.workspace.catalog.active != 0
                    && fleet.workspace != self.workspace.catalog.active
                {
                    return;
                }
                h.watching
                    .retain(|id| fleet.configs.iter().any(|c| c.id == *id));
                h.samples.retain(|id, _| h.watching.contains(id));
                h.failures.retain(|id, _| h.watching.contains(id));
                h.detected
                    .retain(|id, _| fleet.configs.iter().any(|c| c.id == *id));
                h.scanning
                    .retain(|id| fleet.configs.iter().any(|c| c.id == *id));
                h.fleet = fleet;
                if h.selected.is_some_and(|id| h.get(id).is_none()) {
                    h.selected = None;
                    h.pending = None;
                    h.review = None;
                }
            }
            Event::Detected(id, result) => {
                if !h.scanning.remove(&id) || h.get(id).is_none() {
                    return;
                }
                match result {
                    Ok(found) => {
                        h.detected.insert(id, found);
                    }
                    Err(e) => {
                        h.detected.remove(&id);
                        if h.selected == Some(id) {
                            h.notice = Some((crate::extensions::locale::diagnostic(&e), GOLD));
                        }
                    }
                }
            }
            Event::Added(workspace, id) => {
                if workspace != self.workspace.catalog.active {
                    return;
                }
                h.selected = Some(id);
                h.set_draft(None);
                h.notice = Some(("环境已保存，选择程序后可连接".ui_text().to_string(), GREEN));
            }
            Event::Watching(id, enabled) => {
                if enabled && h.get(id).is_some() {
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
                    h.failures
                        .insert(id, crate::extensions::locale::diagnostic(&e));
                }
            },
            Event::Sample(..) => (),
            Event::Error(msg) => {
                let text = crate::extensions::locale::diagnostic(&msg);
                h.notice = Some((text, RED));
            }
        }
        cx.notify();
    }

    fn confirm_host_change(&mut self, pending: Option<Pending>) {
        let review = self.hosts.review.take();
        if let Some(change) = pending
            && let Some(cfg) = self.hosts.get(change.id())
        {
            match change {
                Pending::Launch(id, agent) => {
                    let Some(root) = self.root() else { return };
                    if review.as_ref() != Some(&location(cfg, root.clone())) {
                        self.hosts.notice =
                            Some(("请重新核对项目目录映射".ui_text().to_string(), GOLD));
                        return;
                    }
                    self.send(Cmd::OpenHost(id, agent.into(), root));
                }
                Pending::Detect(id) => {
                    if self.hosts.scanning.insert(id) {
                        self.send(Cmd::Hosts(Request::Detect(id)));
                    }
                }
                Pending::Watch(id) => self.send(Cmd::Hosts(Request::Watch(id, true))),
                Pending::Remove(id) => {
                    if self.host_active(Some(id)).next().is_some() {
                        self.hosts.notice =
                            Some(("请先关闭此环境中的活动终端".ui_text().to_string(), GOLD));
                    } else {
                        self.send(Cmd::Hosts(Request::Remove(id)));
                    }
                }
            }
        }
    }

    fn select_launch_environment(&mut self, target: Option<i64>) {
        if let Some(root) = self.root() {
            self.hosts.launcher.insert(root, target);
        } else {
            self.hosts.unbound_launcher = Some(target);
        }
    }

    pub(in crate::ui) fn hosts_action(&mut self, a: Action, cx: &mut Cx) {
        self.hosts.notice = None;
        self.hosts.picker = None;
        let pending = self.hosts.pending.take();
        match a {
            Action::Select(id) => {
                self.deck = Some(Deck::Hosts);
                self.obs.visible = false;
                self.hosts.selected = id;
                self.hosts.set_draft(None);
                self.send(Cmd::Hosts(Request::Refresh));
            }
            Action::OpenEnvironment(id) => {
                self.hosts.set_draft(None);
                self.hosts.review = None;
                self.hosts.selected = id;
                self.select_launch_environment(id);
                self.deck = None;
                self.obs.visible = false;
                self.switch(None);
                if id.is_none() {
                    self.send(Cmd::Detect);
                }
            }
            Action::Refresh => self.send(Cmd::Hosts(Request::Refresh)),
            Action::New => {
                self.deck = Some(Deck::Hosts);
                self.obs.visible = false;
                self.host_add_draft();
            }
            Action::SelectLauncher(id) => {
                self.select_launch_environment(id);
                if self.environment_visible() {
                    self.hosts.selected = id;
                }
                if id.is_none() {
                    self.send(Cmd::Detect);
                }
            }
            Action::Map(id) => self.host_map_draft(id),
            Action::Duplicate(id) => self.host_copy_draft(id),
            Action::Kind(kind) => self.host_change_kind(kind),
            Action::Bind(path) => {
                if let Some(cfg) = self.hosts.mapping.and_then(|id| self.hosts.get(id))
                    && self.roots.contains(&path)
                {
                    self.hosts.draft = Some(location(cfg, path));
                    self.hosts.input.blur();
                    self.hosts.invalid = None;
                } else if self.roots.contains(&path)
                    && let Some(d) = &mut self.hosts.draft
                {
                    self.hosts.invalid = None;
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
            Action::Close => self.hosts.set_draft(None),
            Action::Launch(id, agent) => {
                self.deck = Some(Deck::Hosts);
                self.obs.visible = false;
                self.hosts.selected = Some(id);
                self.hosts.set_draft(None);
                if let Some(cfg) = self.hosts.get(id)
                    && let Some(root) = self.root()
                {
                    if cfg.kind.remote() && !cfg.mappings.contains_key(&root) {
                        self.host_map_draft(id);
                        self.hosts.notice = Some((
                            "请先在运行环境中设置项目目录映射".ui_text().to_string(),
                            GOLD,
                        ));
                    } else {
                        self.hosts.review = Some(location(cfg, root));
                        self.hosts.pending = Some(Pending::Launch(id, agent));
                    }
                } else {
                    self.hosts.notice =
                        Some(("运行环境不可用，请重新选择环境".ui_text().to_string(), GOLD));
                }
            }
            Action::Detect(id) => {
                if !self.hosts.scanning.contains(&id)
                    && self
                        .hosts
                        .get(id)
                        .is_some_and(|cfg| cfg.kind != Kind::Cloud)
                {
                    self.deck = Some(Deck::Hosts);
                    self.obs.visible = false;
                    self.hosts.selected = Some(id);
                    self.hosts.set_draft(None);
                    self.hosts.pending = Some(Pending::Detect(id));
                }
            }
            Action::Watch(id) => {
                if self.hosts.watching.contains(&id) {
                    self.send(Cmd::Hosts(Request::Watch(id, false)))
                } else {
                    self.hosts.pending = Some(Pending::Watch(id));
                }
            }
            Action::Remove(id) => self.hosts.pending = Some(Pending::Remove(id)),
            Action::Confirm => self.confirm_host_change(pending),
            Action::Cancel | Action::Dismiss => self.hosts.review = None,
        }
        cx.notify();
    }
}
