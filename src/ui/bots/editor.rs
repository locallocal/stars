//! Creation shares the workspace's IME-aware field editor. Environment and account
//! selections are local to the form and never switch the active workspace.
use super::*;

mod view;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::ui) enum Picker {
    Host,
    Account,
    TaskBot,
    TaskSource,
    MentionAssistant,
    CiteTask,
    TaskActions(i64),
    Assign(i64),
}

#[derive(Clone)]
pub(in crate::ui) enum Edit {
    Template(Option<usize>),
    Agent(&'static str),
    Host(Option<i64>),
    Profile(i64),
    Programs,
}

#[derive(Default)]
pub(super) struct Creator {
    host: Option<i64>,
    pub(super) editing: Option<i64>,
    pub(super) avatar: avatar::Draft,
    agent: Option<&'static str>,
    profile: i64,
    template: Option<usize>,
    suggested_name: String,
    configuring: bool,
    saving: bool,
    error: Option<(String, String)>,
}

fn create_dialog() -> Dialog {
    Dialog::Field(
        "新建助手".ui_text().to_string(),
        Field::Bots(Action::Create),
    )
}

fn edit(action: Edit) -> Act {
    Act::Bots(Action::Edit(action))
}

pub(super) use crate::extensions::locale::diagnostic as message;

impl Workspace {
    pub(in crate::ui) fn bot_name_caret(&self) -> Bounds<Pixels> {
        self.dialog.form.viewport.caret.get()
    }

    pub(in crate::ui) fn reveal_bot_name(&self) {
        self.dialog.form.viewport.reveal.set(true);
    }

    pub(in crate::ui) fn bot_editor_open(&self) -> bool {
        matches!(
            self.dialog.active,
            Some(Dialog::Field(_, Field::Bots(Action::Create)))
        )
    }

    pub(in crate::ui) fn bot_editor_locked(&self) -> bool {
        self.bot_editor_open() && self.bots.creator.saving
    }

    pub(in crate::ui) fn bot_confirming(&self) -> bool {
        matches!(self.deck, Some(Deck::Bots | Deck::ProjectHome))
            && (self.bots.pending.is_some()
                || self.bots.tools.is_some()
                || self.bots.avatars.open())
    }

    pub(in crate::ui) fn dismiss_bot_panel(&mut self) -> bool {
        if self.bots.creator.configuring && matches!(self.dialog.active, Some(Dialog::Programs)) {
            self.bots.creator.configuring = false;
            self.dialog.active = Some(create_dialog());
            self.send(Cmd::Detect);
            return true;
        }
        if !self.bot_editor_open() {
            return false;
        }
        if self.bots.creator.saving {
            return true;
        }
        self.bots.creator = Creator::default();
        false
    }

    pub(in crate::ui) fn edit_bot_name(&mut self, value: &str) {
        if self.bots.creator.saving || self.bots.creator.editing.is_some() {
            return;
        }
        // Keep one extra character so a long paste is rejected, never saved as a truncated name.
        if self.dialog.form.insert_limited(value, 25, false) {
            self.dropdown = None;
            self.reveal_bot_name();
        }
    }

    fn agent_available_for_bot(&self, id: &str) -> bool {
        if self.bots.creator.host.is_some() {
            crate::hosts::managed_agent(id)
        } else {
            self.launcher.available.contains(&id)
        }
    }

    fn bot_agent(&self) -> Option<&'static str> {
        if let Some(agent) = self.bots.creator.agent {
            return self.agent_available_for_bot(agent).then_some(agent);
        }
        AGENTS
            .iter()
            .filter(|p| self.agent_available_for_bot(p.id))
            .min_by_key(|p| p.id != self.settings.prefs.default_agent)
            .map(|p| p.id)
    }

    pub(super) fn configure_bot(&mut self, id: i64) {
        let Some(bot) = self.bots.data.bot(id) else {
            return;
        };
        self.bots.creator = Creator {
            host: bot.host,
            profile: bot.profile,
            editing: Some(id),
            agent: AGENTS.iter().find(|p| p.id == bot.agent).map(|p| p.id),
            ..Default::default()
        };
        self.dialog.active = Some(create_dialog());
        self.dialog.form = Default::default();
        self.dialog.form_scroll = ScrollHandle::new();
        self.marked.clear();
        self.send(Cmd::Detect);
    }

    pub(super) fn start_bot_editor(&mut self) {
        if self.bots.creator.saving {
            return;
        }
        self.bots.notice = None;
        self.bots.recent = None;
        self.bots.creator = Creator {
            profile: self.profile,
            ..Default::default()
        };
        self.bots.creator.agent = self.bot_agent();
        self.dialog.active = Some(create_dialog());
        self.dialog.form = Default::default();
        self.dialog.form_scroll = ScrollHandle::new();
        self.marked.clear();
        self.send(Cmd::Detect);
    }

    fn choose_template(&mut self, index: Option<usize>) {
        let creator = &mut self.bots.creator;
        let template = index.and_then(|i| TEMPLATES.get(i));
        let form = &mut self.dialog.form;
        if form.text.is_empty() || form.text == creator.suggested_name {
            *form = Default::default();
            if let Some(t) = template {
                let mut value = t.handle.to_owned();
                let mut i = 2;
                while self
                    .bots
                    .data
                    .bots
                    .iter()
                    .any(|b| b.name.eq_ignore_ascii_case(&value))
                {
                    value = format!("{}-{i}", t.handle);
                    i += 1;
                }
                form.insert(&value);
                form.all = true;
            }
            creator.suggested_name = form.text.clone();
        }
        creator.template = index.filter(|_| template.is_some());
        self.dialog.form_scroll.set_offset(Point::default());
    }

    pub(super) fn edit_bot(&mut self, action: Edit, cx: &mut Cx) {
        if !self.bot_editor_open() || self.bots.creator.saving {
            return;
        }
        let form = &mut self.bots.creator;
        form.error = None;
        match action {
            Edit::Template(index) => self.choose_template(index),
            Edit::Agent(id) => form.agent = Some(id),
            Edit::Host(host) => {
                if form.host != host {
                    form.host = host;
                    form.profile = if host.is_some() { 0 } else { self.profile };
                    form.agent = None;
                    self.bots.creator.agent = self.bot_agent();
                }
            }
            Edit::Profile(id) => form.profile = id,
            Edit::Programs => {
                form.configuring = true;
                self.open_dialog(Dialog::Programs, cx);
            }
        }
    }

    fn bot_request(&self) -> Result<Change, String> {
        let c = &self.bots.creator;
        if let Some(reason) = &self.bots.stopped {
            return Err(reason.clone());
        }
        let host = c.host;
        if let Some(id) = host
            && !self
                .hosts
                .configs()
                .iter()
                .any(|cfg| cfg.id == id && cfg.managed())
        {
            return Err("已移除环境".ui_text().to_string());
        }
        let agent = self
            .bot_agent()
            .ok_or_else(|| "请先配置可用的 Agent".ui_text().to_string())?;
        if c.profile != 0 && !self.profiles.iter().any(|p| p.id == c.profile) {
            return Err("账号不存在".ui_text().to_string());
        }
        if let Some(bot) = c.editing {
            return Ok(Change::Configure {
                bot,
                host,
                agent: agent.into(),
                profile: c.profile,
            });
        }
        let name = crate::bots::validate_name(&self.dialog.form.text)
            .map_err(|e| message(&e.to_string()))?;
        if self
            .bots
            .data
            .bots
            .iter()
            .any(|b| b.name.eq_ignore_ascii_case(name))
        {
            return Err("助手名称已存在".ui_text().to_string());
        }
        let template = c.template.map(|i| &TEMPLATES[i]);
        Ok(Change::Create {
            name: name.to_owned(),
            avatar: c.avatar.value.clone(),
            host,
            agent: agent.into(),
            profile: c.profile,
            template: template.map_or("", |t| t.handle).into(),
            soul: template.map(|t| t.soul.ui_text().to_string()),
            goal: template
                .map(|t| t.goal.ui_text().to_string())
                .unwrap_or_default(),
        })
    }

    pub(in crate::ui) fn submit_bot_creation(&mut self) {
        if self.bots.creator.saving || self.bots.creator.avatar.loading() || !self.marked.is_empty()
        {
            return;
        }
        self.dropdown = None;
        let change = match self.bot_request() {
            Ok(change) => change,
            Err(e) => {
                self.bots.creator.error = Some((self.dialog.form.text.clone(), e));
                return;
            }
        };
        self.bots.creator.saving = true;
        self.bots.creator.error = None;
        let editing = self.bots.creator.editing.is_some();
        if let Err(err) = self.tx.try_send(Cmd::Bots(Request::Change(change))) {
            let message = match err {
                std::sync::mpsc::TrySendError::Full(_) => "后台忙，请重试",
                std::sync::mpsc::TrySendError::Disconnected(_) => {
                    self.disconnected = true;
                    "后台已停止，请重新打开工作台"
                }
            };
            self.bot_created(Err(message.into()));
        } else if editing {
            self.bots.creator = Default::default();
            self.dismiss_dialog();
        }
    }

    pub(in crate::ui) fn bot_created(&mut self, result: Result<Bot, String>) {
        self.bots.creator.saving = false;
        match result {
            Err(e) if self.bot_editor_open() => {
                self.bots.creator.error = Some((self.dialog.form.text.clone(), message(&e)))
            }
            Err(e) => self.bots.notice = Some((message(&e), RED)),
            Ok(bot) => {
                self.bots.creator = Default::default();
                if self.bot_editor_open() {
                    self.dismiss_dialog();
                    self.bots.detail = None;
                }
                self.bots.recent = Some(bot.id);
                self.bots.team_scroll.set_offset(Point::default());
                self.bots.notice = Some((tr!("已创建 @{0}", bot.name), GREEN));
                if self.bots.data.bot(bot.id).is_none() {
                    self.bots.data.bots.insert(0, bot);
                    self.bots.avatars.sync(&self.bots.data.bots);
                }
            }
        }
    }
}
