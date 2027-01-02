use super::*;

fn toggle(set: &mut HashSet<i64>, id: i64) {
    if !set.remove(&id) {
        set.insert(id);
    }
}

impl Workspace {
    fn bot_submit(&mut self, c: Change) {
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
                if self.deck == Some(Deck::ProjectBot) {
                    let scroll = &self.bots.project_scroll;
                    if scroll.max_offset().height + scroll.offset().y <= px(10.) {
                        scroll.scroll_to_bottom();
                    }
                }
                if self.bots.target.is_some_and(|id| data.bot(id).is_none()) {
                    self.bots.target = None;
                    self.bots.rule.clear();
                    self.bots.filter.clear();
                }
                self.bots.members.retain(|&id| data.bot(id).is_some());
                if let Some(panel) = &self.bots.tools
                    && self.bots.data.bot(panel.id).map(|b| (&b.home, &b.agent))
                        != data.bot(panel.id).map(|b| (&b.home, &b.agent))
                {
                    self.bots.tools = None;
                }
                self.bots.receive(data, &self.workspace);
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
                        Some(Deck::Bots) => !b.is_project(),
                        Some(Deck::ProjectBot) => self.project_root().as_ref() == Some(&b.root),
                        _ => false,
                    }
                {
                    let bot = if b.is_project() {
                        "项目 Bot".ui_text().to_string()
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
            Action::ImportIssue(_) => {
                if let Some(root) = self.project_root() {
                    self.bots.pending = Some(Change::External(value, root));
                } else {
                    self.bots.notice = Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                }
            }
            Action::Run(id) => {
                if let Some(root) = self.assignment_root() {
                    self.bots.pending = Some(Change::Run(id, value, root));
                } else {
                    self.bots.notice = Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                }
            }
            Action::Message(id) => {
                if let Some(bot) = self.bots.data.bot(id).filter(|b| b.is_project()) {
                    let root = bot.root.clone();
                    if !value.trim().is_empty() && self.project_root().as_ref() == Some(&root) {
                        self.workspace.project_drafts.remove(&id);
                        self.bots.project_scroll.scroll_to_bottom();
                        self.bot_submit(Change::Run(id, value, root));
                    } else {
                        self.workspace.project_drafts.insert(id, value);
                    }
                }
            }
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
            Action::NewCrew => {
                let ids = self.bots.members.iter().copied().collect();
                self.bot_submit(Change::Crew(value, ids));
                self.bots.members.clear();
            }
            Action::SendGroup(id, _) => self.bot_validate_group(id, value),
            Action::Cron => self.bots.rule = value.trim().to_owned(),
            Action::Rrule => {
                self.bots.rule = format!("RRULE:{}", value.trim().trim_start_matches("RRULE:"))
            }
            Action::Filter => self.bots.filter = value.trim().to_owned(),
            Action::Goal(bot, rule, filter) => {
                let Some(root) = self.assignment_root() else {
                    self.bots.notice = Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                    return;
                };
                self.bots.pending = Some(Change::Schedule {
                    root,
                    bot,
                    goal: value,
                    rule,
                    filter,
                })
            }
            _ => (),
        }
        cx.notify();
    }

    fn bot_validate_group(&mut self, id: i64, value: String) {
        if let Some(crew) = self.bots.data.crews.iter().find(|c| c.id == id) {
            match crew.targets(&self.bots.data.bots, &value) {
                Ok(_) => {
                    if let Some(root) = self.assignment_root() {
                        self.bots.pending = Some(Change::Group(id, value, root));
                    } else {
                        self.bots.notice =
                            Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                    }
                }
                Err(e) => {
                    let error = e.to_string();
                    let title = [
                        "群组成员已改变，请刷新",
                        "请在 @成员 后写明任务",
                        "@ 的助手不在本组",
                        "请使用 @everyone 或 @成员 开头，随后写明任务",
                    ]
                    .into_iter()
                    .find(|&title| title == error)
                    .map_or_else(|| error.into(), UiText::ui_text);
                    self.field(
                        &title,
                        &value,
                        Field::Bots(Action::SendGroup(id, String::new())),
                    );
                }
            }
        } else {
            self.bots.notice = Some(("群组已解散，请刷新".ui_text().to_string(), RED));
        }
    }

    fn bot_new_crew(&mut self) {
        if self.bots.members.len() < 2 {
            self.bots.notice = Some(("请先勾选至少两名成员".ui_text().to_string(), GOLD));
        } else {
            self.field(
                &"创建助手群组 · 输入群组名称".ui_text(),
                "",
                Field::Bots(Action::NewCrew),
            );
        }
    }

    fn bot_cron(&mut self) {
        let selected = self.bots.selected_rule();
        let start = if selected.split_whitespace().count() == 5 {
            selected.to_owned()
        } else {
            "0 9 * * 1-5".into()
        };
        self.field(
            &"Cron · 分 时 日 月 星期".ui_text(),
            &start,
            Field::Bots(Action::Cron),
        );
    }

    fn bot_rrule(&mut self) {
        let selected = self
            .bots
            .selected_rule()
            .strip_prefix("RRULE:")
            .unwrap_or("FREQ=WEEKLY;BYDAY=MO,WE,FR;BYHOUR=9;BYMINUTE=0")
            .to_owned();
        self.field(
            &"RRULE · 本地时间".ui_text(),
            &selected,
            Field::Bots(Action::Rrule),
        );
    }

    pub(in crate::ui) fn bots_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if !matches!(a, Confirm) {
            self.bots.pending = None;
        }
        if !matches!(a, Tools(_) | ToolFolder(_) | AddTool) {
            self.bots.tools = None;
        }
        let importing = matches!(a, ImportIssue(_));
        match a {
            Home | Inbox | Crew | Schedule | History | Queue(_) => {
                self.bots.queue = if let Queue(id) = a { Some(id) } else { None };
                self.route_deck(Some(Deck::Bots));
                self.obs.visible = false;
                self.bots.page = match a {
                    Inbox => Page::Inbox,
                    Crew => Page::Crew,
                    Schedule => Page::Schedule,
                    History | Queue(_) => Page::History,
                    _ => Page::Team,
                };
            }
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
                self.bots.page = Page::Team;
                self.start_bot_editor(None)
            }
            Configure(id) => self.configure_bot(id),
            SelectRoot(path) => self.bots.assigned_root = Some(path),
            TaskFilter(index) => {
                self.bots.board.tab = index;
                self.bots.board.reset_view();
            }
            TaskBot(id) => {
                self.bots.board.bot = id;
                self.bots.board.reset_view();
            }
            TaskSource(source) => {
                self.bots.board.source = source;
                self.bots.board.reset_view();
            }
            ClearFilters => self.bots.board = Default::default(),
            ShowMore => self.bots.board.more += 32,
            SelectTask(id) => {
                if self.deck != Some(Deck::Tasks) {
                    self.bots.board = Default::default();
                    self.bots.board.reveal = Some(id);
                }
                self.bots.board.selected = if self.bots.board.selected == Some(id) {
                    None
                } else {
                    Some(id)
                };
                self.route_deck(Some(Deck::Tasks));
                self.obs.visible = false;
            }
            Search => self.field(
                &"搜索任务".ui_text(),
                &self.bots.board.query.clone(),
                Field::Bots(Search),
            ),
            NewTask(value) | ImportIssue(value) => {
                if self.deck != Some(Deck::Tasks) {
                    self.route_deck(Some(Deck::Tasks));
                    self.obs.visible = false;
                }
                self.bots.board = Default::default();
                if self.project_root().is_some() {
                    let field = if importing {
                        ImportIssue(String::new())
                    } else {
                        Run(0)
                    };
                    self.field(&"新建任务".ui_text(), &value, Field::Bots(field));
                } else {
                    self.bots.notice = Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                }
            }
            Message(id) => self.begin_project_message(id),
            Template(index) => self.start_bot_editor(Some(index)),
            ToggleTemplates => self.bots.templates_open = !self.bots.templates_open,
            Edit(edit) => self.edit_bot(edit, cx),
            Tools(id) => self.show_bot_tools(id, cx),
            ToolFolder(folder) => self.open_bot_tool_folder(folder, cx),
            AddTool => self.add_bot_tool(cx),
            Run(id) => {
                // A quick jump should use the selected project, not an earlier form draft.
                if self.deck != Some(Deck::Bots) {
                    self.bots.assigned_root = None;
                    self.route_deck(Some(Deck::Bots));
                    self.obs.visible = false;
                    self.bots.page = Page::Team;
                }
                if self.assignment_root().is_none() {
                    self.bots.notice = Some(("请先打开项目或工作树".ui_text().to_string(), GOLD));
                } else if let Some(b) = self.bots.data.bot(id) {
                    self.field(
                        &tr!("发送给 @{0} · 填写任务", b.name),
                        &b.goal.clone(),
                        Field::Bots(Run(id)),
                    );
                }
            }
            Read(id, doc) => self.send(Cmd::Bots(Request::Read(id, doc))),
            Member(id) => toggle(&mut self.bots.members, id),
            NewCrew => self.bot_new_crew(),
            SendGroup(id, member) => {
                self.field(
                    &"群组任务 · 以 @everyone 或 @成员 开头".ui_text(),
                    &format!("@{member} "),
                    Field::Bots(SendGroup(id, member)),
                );
            }
            Target(id) => {
                self.bots.page = Page::Schedule;
                self.bots.target = Some(id);
                self.bots.rule = self
                    .bots
                    .data
                    .bot(id)
                    .and_then(template_for)
                    .map_or_else(String::new, |t| t.rule.to_owned());
                self.bots.filter.clear();
            }
            Rule(value) => {
                if self.bots.rule != value {
                    self.bots.filter.clear();
                }
                self.bots.rule = value;
            }
            Cron => self.bot_cron(),
            Rrule => self.bot_rrule(),
            Filter => self.field(
                &"事件筛选词 · 留空匹配全部".ui_text(),
                &self.bots.filter.clone(),
                Field::Bots(Filter),
            ),
            Goal(id, rule, filter) => self.field(
                &"自动化 · 触发后发送的提示词".ui_text(),
                &self
                    .bots
                    .data
                    .bot(id)
                    .map(|b| b.goal.clone())
                    .unwrap_or_default(),
                Field::Bots(Goal(id, rule, filter)),
            ),
            Reply(id) => self.field(&"回答助手的问题".ui_text(), "", Field::Bots(Reply(id))),
            Apply(change) => self.bot_submit(change),
            Ask(change) => self.bots.pending = Some(change),
            Confirm => {
                if let Some(change) = self.bots.pending.take() {
                    self.bot_submit(change)
                }
            }
            Cancel => (),
            Copy(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                self.bots.notice = Some(("已复制到剪贴板".ui_text().to_string(), GREEN));
            }
            Expand(id) => toggle(&mut self.bots.expanded, id),
            ExpandJob(id) => toggle(&mut self.bots.expanded_jobs, id),
            Create | Write(..) => (),
        }
        cx.notify();
    }
}
