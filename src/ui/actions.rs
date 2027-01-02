//! User intents shared by keyboard shortcuts, menus and pointer handlers.
use super::*;

#[derive(Clone)]
pub(super) enum Act {
    Space(spaces::Action),
    Settings(settings::Action),
    Remote(crate::remote::Request),
    JumpFilter,
    Deck(Option<Deck>),
    Hosts(hosts::Action),
    Extensions(extensions::Action),
    Runs(runs::Action),
    Race(race::Action),
    Bots(bots::Action),
    Issues(issues::Action),
    Pane(panes::Action),
    Note(notes::Action),
    Obs(observatory::Action),
    Dropdown(dropdown::Kind, Rc<Cell<Bounds<Pixels>>>),
    Dashboard,
    Chat(chat::Action),
    Account(i64),
    DeleteProfile(i64),
    Tab(InspectorTab),
    Browser(String),
    HideBrowser,
    Child(&'static str, &'static str),
    History(i64),
    Open,
    Inspect(PathBuf),
    ToggleProject(PathBuf),
    Remove(PathBuf),
    Refresh,
    New,
    Start(&'static str),
    Session(i64),
    Close(Option<i64>),
    End(Option<i64>),
    Keep(Option<i64>),
    Cycle,
    ShowProjects,
    ToggleSide,
    ToggleRail,
    ToggleDrawer,
    Modal(Dialog),
    Dismiss,
    Submit,
    Acknowledge,
    File(String, bool),
    EditFile(inspector::FileAction),
    Directory(String),
    Back,
    Copy,
    ScrollEnd,
    Detect,
    Pick(&'static str),
    Reset(&'static str),
    ConfirmPaste,
}

pub(super) enum PathTarget {
    Project,
    Program(&'static str),
    DataDirectory,
}

impl Workspace {
    pub(super) fn choose_path(&mut self, target: PathTarget, cx: &mut Cx) {
        let program = matches!(target, PathTarget::Program(_));
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: program,
            directories: !program,
            multiple: false,
            prompt: Some(
                match target {
                    PathTarget::Program(_) => "选择可执行程序",
                    PathTarget::DataDirectory => "选择应用数据目录",
                    _ => "打开项目",
                }
                .ui_text(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            let result = result.await;
            let _ = weak.update(cx, |w, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            match target {
                                PathTarget::Project => {
                                    if w.roots.contains(&path) {
                                        w.busy = true;
                                        w.workspace.pending = Some(Deck::ProjectBot);
                                        w.send(Cmd::Inspect(path));
                                    } else {
                                        w.space_action(
                                            spaces::Action::Form(spaces::Form::Add(path)),
                                            cx,
                                        );
                                    }
                                }
                                PathTarget::DataDirectory => w.review_data_directory(path),
                                PathTarget::Program(id) => w.send(Cmd::Configure(id, Some(path))),
                            }
                        }
                    }
                    Ok(Err(e)) => w.error = Some(e.to_string()),
                    _ => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_agent(&mut self, agent: &str, cx: &mut Cx) {
        if let Some(root) = self.root() {
            self.dialog.active = None;
            self.busy = true;
            self.send(Cmd::Start(
                root,
                agent.into(),
                None,
                Link {
                    profile: self.profile,
                    ..Default::default()
                },
            ));
        } else {
            self.open_project_picker(cx);
        }
    }

    fn open_project_picker(&mut self, cx: &mut Cx) {
        if !matches!(self.dialog.active, Some(Dialog::Quick)) {
            self.dismiss_dialog();
        }
        self.choose_path(PathTarget::Project, cx);
    }
    pub(super) fn apply(&mut self, action: Act, window: &mut Window, cx: &mut Cx) {
        use Act::*;
        if !matches!(action, Submit) {
            self.save_project_draft();
        }
        self.layout.peek.close();
        self.error = None;
        self.focus.focus(window);
        if !matches!(action, Dropdown(..)) {
            self.dropdown = None;
        }
        if matches!(
            action,
            Session(_)
                | History(_)
                | New
                | Cycle
                | Inspect(_)
                | Tab(_)
                | File(_, _)
                | Dashboard
                | Pane(_)
                | Chat(_)
        ) {
            if self.deck == Some(super::Deck::Settings) {
                self.leave_settings();
            }
            self.deck = None;
            if !matches!(action, Dashboard) {
                self.obs.visible = false;
            }
        }
        match action {
            Space(a) => self.space_action(a, cx),
            Settings(a) => self.settings_action(a, cx),
            Deck(d) => {
                if matches!(
                    d,
                    Some(
                        super::Deck::Runs
                            | super::Deck::Race
                            | super::Deck::ProjectBot
                            | super::Deck::Tasks
                            | super::Deck::Issues
                    )
                ) && self.project.is_none()
                {
                    self.open_project_picker(cx);
                    return;
                }
                self.dialog.active = None;
                self.route_deck(d);
                self.obs.visible = false;
            }
            Hosts(a) => {
                if !matches!(a, hosts::Action::SelectLauncher(_)) {
                    self.dialog.active = None;
                }
                self.hosts_action(a, cx);
            }
            Extensions(a) => self.extensions_action(a, cx),
            Remote(r) => self.send(Cmd::Remote(r)),
            JumpFilter => {
                self.dialog.jump_filter = (self.dialog.jump_filter + 1) % launcher::FILTERS.len();
                self.dialog.index = 0;
            }
            Runs(a) => self.runs_action(a, cx),
            Race(a) => self.race_action(a, cx),
            Bots(a) => {
                if !matches!(a, bots::Action::Edit(_)) {
                    self.dialog.active = None;
                }
                self.bots_action(a, cx);
            }
            Issues(a) => self.issues_action(a, cx),
            Pane(a) => self.pane_action(a, window, cx),
            Note(a) => self.note_action(a, window, cx),
            Chat(a) => self.chat_action(a, window, cx),
            Obs(a) => self.obs_action(a, cx),
            Dropdown(kind, bounds) => self.toggle_dropdown(kind, bounds.get()),
            Dashboard => {
                self.dialog.active = None;
                self.obs.toggle();
                if self.obs.visible {
                    self.last_report = std::time::Instant::now();
                    self.send(Cmd::Dashboard);
                }
            }
            Account(id) => {
                if self.profiles.iter().any(|p| p.id == id) {
                    self.send(Cmd::Profile(id));
                }
            }
            DeleteProfile(id) => {
                if id > 0
                    && matches!(self.dialog.active, Some(Dialog::DeleteProfile(p)) if p == id)
                    && self.profiles.iter().any(|p| p.id == id)
                {
                    self.dismiss_dialog();
                    self.send(Cmd::DeleteProfile(id));
                }
            }
            Tab(tab) => {
                self.dialog.active = None;
                self.open_tab(tab);
            }
            Browser(target) => {
                if let Some(root) = self.root() {
                    self.dialog.active = None;
                    self.send(Cmd::Browser(root, target));
                }
            }
            HideBrowser => self.send(Cmd::HideBrowser),
            Child(kind, agent) => self.child_session(kind, agent),
            History(id) => self.history(id),
            Open => self.open_project_picker(cx),
            Inspect(path) => {
                self.dismiss_dialog();
                self.layout.collapsed_projects.remove(&path);
                if self.workspace.project_root(&path) == path {
                    self.workspace.pending = Some(super::Deck::ProjectBot);
                }
                self.busy = true;
                self.send(Cmd::Inspect(path));
            }
            ToggleProject(root) => {
                if !self.layout.collapsed_projects.remove(&root) {
                    self.layout.collapsed_projects.insert(root);
                }
            }
            Remove(root) => {
                self.dialog.active = None;
                self.send(Cmd::Forget(root));
            }
            Refresh => {
                if let Some(root) = self.root() {
                    self.busy = true;
                    self.send(Cmd::Inspect(root));
                    if let Some(p) = &self.inspector.preview {
                        self.apply(File(p.path.clone(), p.diff), window, cx);
                    }
                }
            }
            New => {
                self.dialog.active = None;
                self.switch(None);
                self.send(Cmd::Detect);
            }
            Pick(id) => self.choose_path(PathTarget::Program(id), cx),
            Reset(id) => self.send(Cmd::Configure(id, None)),
            Start(agent) => self.start_agent(agent, cx),
            Session(id) => {
                self.dialog.active = None;
                self.reclaim(id, cx);
                self.activate(id);
            }
            Close(target) => self.request_close(target, cx),
            End(target) => {
                self.dialog.active = None;
                self.send(Cmd::Close(target));
            }
            Keep(target) => {
                self.dialog.active = None;
                if target.is_none() {
                    window.minimize_window();
                } else if target == self.library.current {
                    self.switch(None);
                }
            }
            Cycle => {
                if let Some(id) = self.library.next_running() {
                    self.activate(id);
                } else {
                    self.switch(None);
                }
            }
            ShowProjects => {
                self.obs.visible = false;
                self.workspace.sections &= !1;
                self.layout.reset_navigation();
                if matches!(self.deck, Some(super::Deck::Bots | super::Deck::Hosts)) {
                    let show_bot = self.library.current.is_none() && self.project.is_some();
                    self.route_deck(show_bot.then_some(super::Deck::ProjectBot));
                }
                self.toggle_sidebar(layout::SidebarMode::Full, window);
            }
            ToggleSide => self.toggle_sidebar(layout::SidebarMode::Immersive, window),
            ToggleRail => self.toggle_sidebar(layout::SidebarMode::Rail, window),
            ToggleDrawer => {
                self.layout.drawer = Some(!self.layout.drawer.unwrap_or(!self.layout.compact));
                self.remember_layout();
            }
            Modal(d) => self.open_dialog(d, cx),
            Dismiss if self.dismiss_bot_panel() => (),
            Dismiss => self.dismiss_dialog(),
            Submit => self.submit_dialog(window, cx),
            Acknowledge => (),
            EditFile(action) => self.file_action(action, cx),
            File(path, diff) => {
                if let Some(root) = self.root() {
                    self.marked.clear();
                    if !diff && self.inspector.restore_draft(&root, &path) {
                        cx.notify();
                        return;
                    }
                    self.inspector.pending = Some((path.clone(), diff));
                    self.send(Cmd::Preview(root, path, diff));
                }
            }
            Directory(path) => {
                if !self.inspector.expanded.remove(&path) {
                    self.inspector.expanded.insert(path);
                }
                self.rebuild_tree();
            }
            Back => self.file_action(inspector::FileAction::Cancel, cx),
            Copy => {
                let text = if let Some(p) = &self.inspector.preview {
                    Some(p.copy_text())
                } else {
                    self.terminal.selection.take().map(|(a, b)| {
                        self.terminal
                            .selected_text
                            .take()
                            .unwrap_or_else(|| self.library.frame().copy(a, b))
                    })
                };
                if let Some(t) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                }
            }
            ScrollEnd => self.input(Input::Scroll(1_000_000)),
            Detect => self.send(Cmd::Detect),
            ConfirmPaste => {
                if let Some(Dialog::Paste(id, text)) = self.dialog.active.take() {
                    self.send(Cmd::Input(id, Input::Paste(text)));
                }
            }
        }
        cx.notify();
    }
}
