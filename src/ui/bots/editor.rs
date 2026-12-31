//! Creation shares the workspace's IME-aware field editor. Project and account
//! selections are local to the form and never switch the active workspace.
use super::*;
use crate::ui::actions::PathTarget;
mod view;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::ui) enum Picker {
    Project,
    Account,
}

#[derive(Clone)]
pub(in crate::ui) enum Edit {
    Template(Option<usize>),
    Agent(&'static str),
    Pick(Picker),
    Browse,
    Root(PathBuf),
    Profile(i64),
    Programs,
}

#[derive(Default)]
pub(super) struct Creator {
    viewport: Rc<single_line::Viewport>,
    root: Option<PathBuf>,
    agent: Option<&'static str>,
    profile: i64,
    template: Option<usize>,
    suggested_name: String,
    picker: Option<Picker>,
    configuring: bool,
    saving: bool,
    error: Option<(String, String)>,
}

fn create_dialog() -> Dialog {
    Dialog::Field(
        "新建星使".ui_text().to_string(),
        Field::Bots(Action::Create),
    )
}

fn edit(action: Edit) -> Act {
    Act::Bots(Action::Edit(action))
}

pub(super) fn message(text: &str) -> String {
    // Lookup only static scheduler diagnostics, not filenames or returned details.
    let (key, rest) = text.split_once(": ").unwrap_or((text, ""));
    let Some(localized) = crate::extensions::locale::translate(key) else {
        return text.to_owned();
    };
    if rest.is_empty() {
        localized
    } else {
        format!("{localized} · {rest}")
    }
}

impl Workspace {
    pub(in crate::ui) fn bot_name_caret(&self) -> Bounds<Pixels> {
        self.bots.creator.viewport.caret.get()
    }

    pub(in crate::ui) fn reveal_bot_name(&self) {
        self.bots.creator.viewport.reveal.set(true);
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
        self.deck == Some(Deck::Bots) && self.bots.pending.is_some()
    }

    pub(in crate::ui) fn close_bot_picker(&mut self) -> bool {
        self.bot_editor_open() && self.bots.creator.picker.take().is_some()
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
        if self.bots.creator.saving {
            return;
        }
        let room = if self.dialog.form.all {
            25
        } else {
            25usize.saturating_sub(self.dialog.form.text.chars().count())
        };
        // Keep one extra character so a long paste is rejected, never saved as a truncated name.
        let clean: String = value
            .chars()
            .filter(|c| !c.is_control())
            .take(room)
            .collect();
        if !clean.is_empty() {
            self.dialog.form.insert(&clean);
            self.bots.creator.picker = None;
            self.reveal_bot_name();
        }
    }

    pub(in crate::ui) fn set_bot_root(&mut self, path: PathBuf) {
        if self.bot_editor_open() && !self.bots.creator.saving {
            self.bots.creator.root = Some(path);
            self.bots.creator.error = None;
        }
    }

    fn bot_agent(&self) -> Option<&'static str> {
        self.bots
            .creator
            .agent
            .filter(|id| self.launcher.available.contains(id))
            .or_else(|| {
                AGENTS
                    .iter()
                    .filter(|p| self.launcher.available.contains(&p.id))
                    .min_by_key(|p| p.id != self.settings.prefs.default_agent)
                    .map(|p| p.id)
            })
    }

    pub(super) fn start_bot_editor(&mut self, index: Option<usize>) {
        if self.bots.creator.saving {
            return;
        }
        self.bots.notice = None;
        self.bots.recent = None;
        self.bots.creator = Creator {
            profile: self.profile,
            root: self.root().or_else(|| self.roots.first().cloned()),
            ..Default::default()
        };
        self.bots.creator.agent = self.bot_agent();
        self.dialog.active = Some(create_dialog());
        self.dialog.form = Default::default();
        self.dialog.form_scroll = ScrollHandle::new();
        self.marked.clear();
        self.choose_template(index);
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
        let last = form.picker.take();
        form.error = None;
        match action {
            Edit::Template(index) => self.choose_template(index),
            Edit::Agent(id) => form.agent = Some(id),
            Edit::Pick(pick) => form.picker = (last != Some(pick)).then_some(pick),
            Edit::Root(root) => self.set_bot_root(root),
            Edit::Browse => self.choose_path(PathTarget::BotProject, cx),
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
        let name = crate::bots::validate_name(&self.dialog.form.text)
            .map_err(|e| message(&e.to_string()))?;
        if self
            .bots
            .data
            .bots
            .iter()
            .any(|b| b.name.eq_ignore_ascii_case(name))
        {
            return Err("星使名称已存在".ui_text().to_string());
        }
        let root = c
            .root
            .clone()
            .ok_or_else(|| "请先打开项目或工作树".ui_text().to_string())?;
        let agent = self
            .bot_agent()
            .ok_or_else(|| "请先配置可用的 Agent".ui_text().to_string())?;
        if c.profile != 0 && !self.profiles.iter().any(|p| p.id == c.profile) {
            return Err("账号不存在".ui_text().to_string());
        }
        let template = c.template.map(|i| &TEMPLATES[i]);
        Ok(Change::Create {
            name: name.to_owned(),
            root,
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
        if self.bots.creator.saving || !self.marked.is_empty() {
            return;
        }
        self.bots.creator.picker = None;
        let change = match self.bot_request() {
            Ok(change) => change,
            Err(e) => {
                self.bots.creator.error = Some((self.dialog.form.text.clone(), e));
                return;
            }
        };
        self.bots.creator.saving = true;
        self.bots.creator.error = None;
        if let Err(err) = self.tx.try_send(Cmd::Bots(Request::Change(change))) {
            let message = match err {
                std::sync::mpsc::TrySendError::Full(_) => "后台忙，请重试",
                std::sync::mpsc::TrySendError::Disconnected(_) => {
                    self.disconnected = true;
                    "后台已停止，请重新打开工作台"
                }
            };
            self.bot_created(Err(message.into()));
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
                    self.bots.page = Page::Team;
                    self.bots.templates_open = false;
                }
                self.bots.recent = Some(bot.id);
                self.bots.team_scroll.set_offset(Point::default());
                self.bots.notice = Some((tr!("已创建 @{0}", bot.name), GREEN));
                if self.bots.data.bot(bot.id).is_none() {
                    self.bots.data.bots.insert(0, bot);
                }
            }
        }
    }
}
