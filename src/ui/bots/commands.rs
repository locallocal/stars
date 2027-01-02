use super::*;

fn toggle(set: &mut HashSet<i64>, id: i64) {
    if !set.remove(&id) {
        set.insert(id);
    }
}

impl Workspace {
    pub(super) fn bot_submit(&mut self, c: Change) {
        self.bots.notice = None;
        self.send(Cmd::Bots(Request::Change(c)));
    }

    pub(in crate::ui) fn bots_event(&mut self, e: Event, cx: &mut Cx) {
        let workspace = self.workspace.catalog.active;
        match e {
            Event::Created(Ok(bot)) if workspace != 0 && bot.workspace != workspace => return,
            Event::Created(result) => self.bot_created(result),
            Event::Snapshot(data) => {
                if workspace != 0 && data.bots.first().is_some_and(|b| b.workspace != workspace) {
                    // A scheduler refresh can finish just after switching workspaces.
                    return;
                }
                if self.on_project() {
                    let scroll = &self.bots.project_scroll;
                    if scroll.max_offset().height + scroll.offset().y <= px(10.) {
                        scroll.scroll_to_bottom();
                    }
                }
                if let Some(panel) = &self.bots.tools
                    && self.bots.data.bot(panel.id).map(|b| (&b.home, &b.agent))
                        != data.bot(panel.id).map(|b| (&b.home, &b.agent))
                {
                    self.bots.tools = None;
                }
                self.bots.receive(data);
            }
            Event::Notice(msg) => {
                self.bots.notice = Some((bot_notice(&msg), GREEN));
            }
            Event::Saved(id, doc, msg) => {
                self.bots.notice = Some((bot_notice(&msg), GREEN));
                self.bots.unsaved.remove(&(id, doc));
            }
            Event::Error(msg) => self.bots.notice = Some((editor::message(&msg), RED)),
            Event::Stopped(reason) => {
                self.bots.stopped = Some(editor::message(&reason));
                self.bot_created(Err(reason));
            }
            Event::Document(id, doc, body) => {
                if self.dialog.active.is_none()
                    && let Some(b) = self.bots.data.bot(id)
                    && match self.deck {
                        Some(Deck::Bots) => self.bots.detail == Some(id) && !self.bot_confirming(),
                        Some(Deck::ProjectHome) => self.root().as_ref() == Some(&b.root),
                        _ => false,
                    }
                {
                    let bot = if b.is_project() {
                        "项目管理 Bot".ui_text().to_string()
                    } else {
                        b.name.clone()
                    };
                    self.field(
                        &tr!("@{0} · 编辑 {1}", bot, document_label(doc)),
                        &body,
                        Field::Bots(Action::Write(id, doc, body.clone())),
                    );
                }
            }
        }
        cx.notify();
    }

    pub(in crate::ui) fn bots_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog.active = None;
        match a {
            Action::Run(id) => {
                if let Some(root) = self.root() {
                    self.bots.pending = Some(Change::Run(id, value, root));
                } else {
                    self.bots.notice = Some(("请先打开项目".ui_text().to_string(), GOLD));
                }
            }
            Action::Message(id) => self.submit_project_message(id, value),
            Action::Search => {
                self.bots.board.query = value.trim().to_owned();
                self.bots.board.reset_view();
            }
            Action::Write(bot, doc, original) => {
                self.bots.unsaved.insert((bot, doc), value.clone());
                self.bot_submit(Change::Save {
                    bot,
                    doc,
                    original,
                    text: value,
                });
            }
            Action::Reply(id) => self.bots.pending = Some(Change::Reply(id, value)),
            _ => (),
        }
        cx.notify();
    }

    pub(in crate::ui) fn open_bot_job(&mut self, id: i64, cx: &mut Cx) {
        let Some(job) = self.bots.data.jobs.iter().find(|job| job.id == id) else {
            self.bots_action(Action::Home, cx);
            return;
        };
        if self.root().as_ref() == Some(&job.root) {
            self.bots_action(Action::SelectTask(id), cx);
        } else {
            self.inspect_project(job.root.clone(), spaces::ProjectPage::Task(id));
        }
    }

    pub(in crate::ui) fn bots_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if !matches!(a, Confirm) {
            self.bots.pending = None;
        }
        if !matches!(a, Tools(_) | ToolFolder(_) | AddTool) {
            self.bots.tools = None;
        }
        if !matches!(a, Avatar(_)) {
            self.bots.avatars.dismiss();
        }
        match a {
            Home | Detail(_) => {
                self.route_deck(Some(Deck::Bots));
                self.bots.close_detail();
                if let Detail(id) = a
                    && self.bots.data.bot(id).is_some_and(|b| !b.is_project())
                {
                    self.bots.detail = Some(id);
                }
                self.obs.visible = false;
            }
            Avatar(action) => self.avatar_action(action, cx),
            Refresh => {
                self.send(Cmd::Bots(Request::Refresh));
                self.send(Cmd::Detect);
            }
            Dismiss => {
                self.bots.notice = None;
                self.bots.recent = None;
            }
            New => {
                if self.deck != Some(Deck::Bots) {
                    self.route_deck(Some(Deck::Bots));
                    self.obs.visible = false;
                }
                self.bots.close_detail();
                self.start_bot_editor()
            }
            Configure(id) => self.configure_bot(id),
            TaskFilter(tab) => {
                self.bots.board.tab = tab;
                self.bots.board.reset_view();
            }
            ToggleTaskFilters => self.bots.board.extended = !self.bots.board.extended,
            TaskBot(id) => {
                self.bots.board.bot = id;
                self.bots.board.reset_view();
            }
            TaskSource(source) => {
                self.bots.board.source = source;
                self.bots.board.reset_view();
            }
            ClearFilters => self.bots.board = Default::default(),
            ShowMore if self.deck == Some(Deck::Bots) => self.bots.queue_more += 32,
            ShowMore => self.bots.board.more += 32,
            CloseTask => self.bots.close_task(),
            SelectTask(id) => {
                self.route_deck(Some(Deck::ProjectHome));
                self.obs.visible = false;
                // Coordinator turns belong to the project conversation, not the task board.
                if let Some(bot) = self.home_coordinator()
                    && self
                        .bots
                        .project_jobs(&bot.root)
                        .any(|j| j.id == id && j.bot == bot.id)
                {
                    let bot_id = bot.id;
                    self.bots.close_task();
                    self.expand_project_chat(bot_id);
                } else {
                    self.collapse_project_chat();
                    self.bots.select_task(id);
                }
            }
            Search => {
                self.open_dialog(Dialog::TaskSearch, cx);
                self.dialog.form.insert(&self.bots.board.query);
                self.dialog.form.all = !self.bots.board.query.is_empty();
            }
            ClearSearch => {
                self.bots.board.query.clear();
                self.bots.board.reset_view();
            }
            NewTask(value) => {
                if self.deck != Some(Deck::ProjectHome) {
                    self.route_deck(Some(Deck::ProjectHome));
                    self.obs.visible = false;
                }
                self.bots.board = Default::default();
                if self.root().is_some() {
                    self.field(&"新建任务".ui_text(), &value, Field::Bots(Run(0)));
                } else {
                    self.bots.notice = Some(("请先打开项目".ui_text().to_string(), GOLD));
                }
            }
            Message(id) => self.begin_project_message(id),
            Chat(edit) => self.edit_project_chat(edit, cx),
            CiteTask(id) => self.edit_project_chat(project::Chat::Cite(id), cx),
            Edit(edit) => self.edit_bot(edit, cx),
            Tools(id) => self.show_bot_tools(id, cx),
            ToolFolder(folder) => self.open_bot_tool_folder(folder, cx),
            AddTool => self.add_bot_tool(cx),
            Run(id) => {
                if self.root().is_none() {
                    self.bots.notice = Some(("请先打开项目".ui_text().to_string(), GOLD));
                } else if let Some(b) = self.bots.data.bot(id) {
                    self.field(
                        &tr!("发送给 @{0} · 填写任务", b.name),
                        &b.goal.clone(),
                        Field::Bots(Run(id)),
                    );
                }
            }
            Read(id, doc) => self.send(Cmd::Bots(Request::Read(id, doc))),
            Reply(id) => self.field(&"回答助手的问题".ui_text(), "", Field::Bots(Reply(id))),
            Apply(change) => self.bot_submit(change),
            Ask(change) => self.bots.pending = Some(change),
            Confirm => {
                if let Some(change) = self.bots.pending.take() {
                    if let Change::Reply(job, _) = &change {
                        self.confirmed_project_reply(*job);
                    }
                    self.bot_submit(change)
                }
            }
            Cancel => (),
            Copy(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                self.bots.notice = Some(("已复制到剪贴板".ui_text().to_string(), GREEN));
            }
            ExpandJob(id) => toggle(&mut self.bots.expanded_jobs, id),
            Create | Write(..) => (),
        }
        cx.notify();
    }
}
