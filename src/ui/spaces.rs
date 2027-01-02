//! Desktop navigation for the active workspace. The catalog comes from the
//! engine, so rendering and dropdown construction never open the database.
use super::*;
use crate::store::workspace::{Action as Change, Catalog, ProjectDetails, Setup, View};
use dropdown::Choice;
mod project;
use project::ProjectEditor;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Picker {
    Workspaces,
    Project(usize),
    Host,
    Agent,
    Profile,
}

#[derive(Clone)]
pub(super) enum Form {
    Create,
    Rename(i64),
    Delete(i64),
    Manage,
    Add(PathBuf),
    EditProject(PathBuf),
}
impl Form {
    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::Create => "新建工作区",
            Self::Rename(_) => "重命名工作区",
            Self::Delete(_) => "删除工作区",
            Self::Manage => "管理工作区",
            Self::Add(_) => "添加项目",
            Self::EditProject(_) => "编辑项目",
        }
    }
    pub(super) fn project(&self) -> bool {
        matches!(self, Self::Add(_) | Self::EditProject(_))
    }
    pub(super) fn editable(&self) -> bool {
        !matches!(self, Self::Manage | Self::Delete(_))
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Select(i64),
    ChooseLogo,
    ResetLogo,
    Fold(u8),
    Pin(PathBuf, bool),
    NewSession(PathBuf),
    Host(Option<i64>),
    Agent(usize),
    Profile(i64),
    Form(Form),
    Reveal(PathBuf),
}

fn act(a: Action) -> Act {
    Act::Space(a)
}
fn form(f: Form) -> Act {
    act(Action::Form(f))
}

pub(super) enum ProjectPage {
    Home,
    Task(i64),
    NewSession,
}

#[derive(Default)]
pub(super) struct State {
    pub catalog: Catalog,
    logos: HashMap<i64, Arc<Image>>,
    project_editor: ProjectEditor,
    pub project_drafts: HashMap<i64, bots::ProjectDraft>,
    pub sections: u8,
    pub pending: Option<(PathBuf, ProjectPage)>,
    pub(super) restore: Option<View>,
    pub agent: usize,
    pub host: Option<i64>,
    pub profile: i64,
    // Retain conversation drafts across switches without keeping all terminal textures alive.
    parked: HashMap<i64, chat::Feed>,
}

impl State {
    pub(super) fn project_name(&self, path: &Path) -> String {
        self.catalog
            .projects
            .get(path)
            .map(|p| &p.details.name)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| name(path))
    }
    pub(super) fn space_name(&self, id: i64) -> String {
        self.catalog
            .spaces
            .iter()
            .find(|s| s.id == id)
            .filter(|s| s.name != "我的工作区")
            .map_or_else(|| "我的工作区".ui_text().to_string(), |s| s.name.clone())
    }
    pub(super) fn title(&self) -> String {
        self.space_name(self.catalog.active)
    }
    pub(super) fn open(&self, section: u8) -> bool {
        self.sections & section == 0
    }
}

impl Workspace {
    pub(super) fn session_feed(&mut self, id: i64) -> &mut chat::Feed {
        if let Some(feed) = self.workspace.parked.get_mut(&id) {
            return feed;
        }
        self.library.feeds.entry(id).or_default()
    }
    pub(super) fn resume_feeds(&mut self, sessions: &[Session]) {
        if self.workspace.parked.is_empty() {
            return;
        }
        for s in sessions {
            if let Some(feed) = self.workspace.parked.remove(&s.id) {
                self.library.feeds.insert(s.id, feed);
            }
        }
    }
    fn space_view(&self) -> View {
        let page = match self.deck {
            Some(Deck::ProjectHome | Deck::ProjectAgent) => "project",
            Some(Deck::Bots) => "assistants",
            Some(Deck::Hosts) => "hosts",
            _ if self.library.current.is_some() => "session",
            _ => "environment",
        };
        View {
            session: self.library.current,
            collapsed: self.layout.collapsed_projects.clone(),
            sections: self.workspace.sections,
            page: page.into(),
        }
    }
    pub(super) fn save_space_view(&self) {
        let id = self.workspace.catalog.active;
        if id != 0 && self.panes.parent.is_none() {
            let _ = self
                .tx
                .try_send(Cmd::Workspace(Change::Save(id, self.space_view())));
        }
    }
    pub(super) fn sync_workspace(&mut self, mut next: Catalog, cx: &mut Cx) {
        let old = self.workspace.catalog.active;
        if old != next.active {
            if old != 0 {
                self.save_project_draft();
                self.dismiss_dialog();
                self.dropdown = None;
                self.workspace.pending = None;
                self.switch(None);
                // Session ids are globally unique. Keep live transcripts and unsent edits only.
                for session in self.library.items.drain(..) {
                    if let Some(mut feed) = self.library.feeds.remove(&session.id) {
                        if session.pid.is_none() {
                            feed.restart();
                        }
                        if session.pid.is_some() || !feed.editor.text.is_empty() {
                            self.workspace.parked.insert(session.id, feed);
                        }
                    }
                }
                self.library = Default::default();
                self.clear_notices();
                self.inspector.reset_project();
                self.project = None;
                self.roots.clear();
                self.route_deck(None);
                self.bots = Default::default();
                self.hosts = Default::default();
                self.obs = Default::default();
                self.buckets.clear();
                self.launcher.loading_project = false;
                self.busy = false;
                self.layout.reset_navigation();
                self.layout.peek.close();
                for (_, handle) in self.panes.windows.drain() {
                    let _ = handle.update(cx, |_, w, _| w.remove_window());
                }
                self.panes = Default::default();
            }
            self.layout.collapsed_projects = std::mem::take(&mut next.view.collapsed);
            self.workspace.sections = next.view.sections;
            self.workspace.restore = Some(std::mem::take(&mut next.view));
        }
        self.workspace.sync_logos(&next);
        self.workspace.catalog = next;
        self.refresh_workspace_menu();
    }

    pub(super) fn inspect_project(&mut self, root: PathBuf, page: ProjectPage) {
        self.dismiss_dialog();
        self.layout.collapsed_projects.remove(&root);
        self.workspace.pending = Some((root.clone(), page));
        self.busy = true;
        self.send(Cmd::Inspect(root));
    }

    pub(super) fn restore_space_view(&mut self, changed: bool, cx: &mut Cx) {
        if let Some((root, page)) = self.workspace.pending.take() {
            self.workspace.restore = None;
            self.bots.close_task();
            self.collapse_project_chat();
            self.route_deck(Some(Deck::ProjectHome));
            self.obs.visible = false;
            if self.project.as_ref().is_some_and(|p| p.root == root) {
                match page {
                    ProjectPage::Home => (),
                    ProjectPage::NewSession => self.open_dialog(Dialog::Quick, cx),
                    ProjectPage::Task(id) => self.bots_action(bots::Action::SelectTask(id), cx),
                }
            }
        } else if let Some(view) = self.workspace.restore.take() {
            if let Some(id) = view.session
                && self
                    .library
                    .items
                    .iter()
                    .any(|s| s.id == id && Some(&s.root) == self.project.as_ref().map(|p| &p.root))
            {
                self.switch(Some(id));
            }
            self.deck = match view.page.as_str() {
                "assistants" => Some(Deck::Bots),
                "hosts" => Some(Deck::Hosts),
                "session" if self.library.current.is_some() => None,
                "environment" => None,
                _ => Some(Deck::ProjectHome),
            };
        } else if changed
            && self.library.current.is_none()
            && self.deck.is_none()
            && self.dialog.active.is_none()
        {
            self.deck = Some(Deck::ProjectHome);
        }
    }

    pub(super) fn space_action(&mut self, action: Action, cx: &mut Cx) {
        match action {
            Action::ChooseLogo => self.change_project_logo(false, cx),
            Action::ResetLogo => self.change_project_logo(true, cx),
            Action::Form(form) => {
                self.workspace.project_editor = ProjectEditor::default();
                let value = match &form {
                    Form::Rename(id) => self.workspace.space_name(*id),
                    Form::EditProject(root) => {
                        self.workspace.project_editor = ProjectEditor::new(
                            self.workspace
                                .catalog
                                .projects
                                .get(root)
                                .map(|p| &p.details),
                            self.workspace.project_logo(root).cloned(),
                        );
                        self.workspace.project_name(root)
                    }
                    Form::Add(root) => {
                        self.workspace.agent = self.quick_default();
                        self.workspace.host = None;
                        self.workspace.profile = self.profile;
                        name(root)
                    }
                    _ => String::new(),
                };
                self.open_dialog(Dialog::Space(form), cx);
                self.dialog.form.insert_limited(&value, 4096, false);
            }
            Action::Host(host) => {
                self.workspace.host = host;
                if host.is_some() {
                    self.workspace.profile = 0;
                    if !crate::hosts::managed_agent(AGENTS[self.workspace.agent].id) {
                        self.workspace.agent =
                            AGENTS.iter().position(|p| p.id == "codex").unwrap_or(0);
                    }
                }
            }
            Action::Agent(index) => self.workspace.agent = index,
            Action::Profile(id) => self.workspace.profile = id,
            Action::Select(id) if id != self.workspace.catalog.active => {
                self.send(Cmd::Workspace(Change::Switch(id, self.space_view())));
            }
            Action::Select(_) => (),
            Action::Pin(path, pin) => self.send(Cmd::Workspace(Change::Pin(path, pin))),
            Action::NewSession(root) => {
                if self.project.as_ref().is_some_and(|p| p.root == root)
                    && !self.launcher.loading_project
                {
                    self.open_dialog(Dialog::Quick, cx);
                } else if self.roots.contains(&root) {
                    self.inspect_project(root, ProjectPage::NewSession);
                }
            }
            Action::Fold(section) => self.workspace.sections ^= section,
            Action::Reveal(path) => cx.reveal_path(&path),
        }
    }

    pub(super) fn submit_space(&mut self, form: Form) {
        let change = if let Form::Add(root) | Form::EditProject(root) = &form {
            let Some(details) = self.workspace.project_editor.details(&self.dialog.form) else {
                return;
            };
            if let Err(error) = details.validate() {
                self.error = Some(crate::extensions::locale::diagnostic(&error.to_string()));
                return;
            }
            if matches!(form, Form::EditProject(_)) {
                Change::EditProject(root.clone(), details)
            } else {
                self.workspace.pending = Some((root.clone(), ProjectPage::Home));
                self.workspace.sections &= !1;
                self.busy = true;
                Change::Add(
                    root.clone(),
                    Setup {
                        details,
                        agent: AGENTS[self.workspace.agent].id.into(),
                        profile: self.workspace.profile,
                        host: self.workspace.host,
                    },
                )
            }
        } else {
            let name = self.dialog.form.text.trim().to_owned();
            if form.editable()
                && let Err(e) = crate::store::workspace::valid_name(&name)
            {
                self.error = Some(crate::extensions::locale::diagnostic(&e.to_string()));
                return;
            }
            match form {
                Form::Create => Change::Create(name, self.space_view()),
                Form::Rename(id) => Change::Rename(id, name),
                Form::Delete(id) => Change::Delete(id),
                _ => return,
            }
        };
        self.dismiss_dialog();
        self.send(Cmd::Workspace(change));
    }

    pub(super) fn space_choices(&self, picker: Picker) -> Vec<Choice> {
        let state = &self.workspace;
        let choice =
            |title: &'static str, action| Choice::new(title.ui_text().to_string(), false, action);
        match picker {
            Picker::Workspaces => {
                let mut rows = state
                    .catalog
                    .spaces
                    .iter()
                    .map(|s| {
                        let mut title = format!("{}   ·   {}", state.space_name(s.id), s.projects);
                        if s.attention != 0 {
                            title.push_str(&format!("    ● {}", s.attention));
                        }
                        Choice::new(
                            title,
                            s.id == state.catalog.active,
                            act(Action::Select(s.id)),
                        )
                    })
                    .collect::<Vec<_>>();
                let mut add = choice("新建工作区", form(Form::Create));
                add.icon = Some("plus");
                let mut manage = choice("管理工作区", form(Form::Manage));
                manage.icon = Some("settings");
                rows.extend([add, manage]);
                rows
            }
            Picker::Project(index) => {
                let Some(root) = self.roots.get(index) else {
                    return vec![];
                };
                let pinned = state.catalog.projects.get(root).is_some_and(|p| p.pinned);
                let mut rows = vec![
                    choice("新建会话", act(Action::NewSession(root.clone()))),
                    choice("编辑项目", form(Form::EditProject(root.clone()))),
                ];
                if let Some(bot) = self.bots.project_bot(root) {
                    rows.push(choice(
                        "配置项目管理 Bot",
                        Act::Bots(bots::Action::Configure(bot.id)),
                    ));
                }
                rows.extend([
                    choice("在文件管理器中打开", act(Action::Reveal(root.clone()))),
                    choice(
                        if pinned {
                            "取消固定"
                        } else {
                            "固定项目"
                        },
                        act(Action::Pin(root.clone(), !pinned)),
                    ),
                    choice("移除项目", Act::Modal(Dialog::Remove(root.clone()))),
                ]);
                rows
            }
            Picker::Agent => AGENTS
                .iter()
                .enumerate()
                .filter(|(_, p)| state.host.is_none() || crate::hosts::managed_agent(p.id))
                .map(|(i, p)| {
                    let mut item =
                        Choice::new(p.name.into(), i == state.agent, act(Action::Agent(i)));
                    if state.host.is_none() && !self.launcher.available.contains(&p.id) {
                        item.status = Some(("x", MUTED, "未安装".ui_text().to_string()));
                    }
                    item
                })
                .collect(),
            Picker::Host => {
                let mut rows = vec![Choice::new(
                    "本机".ui_text().to_string(),
                    state.host.is_none(),
                    act(Action::Host(None)),
                )];
                rows.extend(
                    self.hosts
                        .configs()
                        .iter()
                        .filter(|h| h.managed())
                        .map(|h| {
                            Choice::new(
                                h.name.clone(),
                                state.host == Some(h.id),
                                act(Action::Host(Some(h.id))),
                            )
                        }),
                );
                rows
            }
            Picker::Profile => self
                .profiles
                .iter()
                .filter(|p| state.host.is_none() || p.id == 0)
                .map(|p| {
                    Choice::new(
                        self.profile_label(p.id),
                        state.profile == p.id,
                        act(Action::Profile(p.id)),
                    )
                })
                .collect(),
        }
    }

    pub(super) fn project_setup(&self, root: &Path, cx: &Cx) -> Div {
        let state = &self.workspace;
        let host = self
            .hosts
            .configs()
            .iter()
            .find(|h| Some(h.id) == state.host);
        let field = |id: &'static str, title: &'static str, value: String, picker| {
            row()
                .flex_none()
                .gap(px(10.))
                .child(label(title, SUB, Role::Body).w(px(108.)))
                .child(
                    self.dropdown_button(id, dropdown::Kind::Space(picker), cx)
                        .flex_1()
                        .min_w_0()
                        .child(fitted_label(value, MAIN, Role::Body))
                        .child(icon("down", SUB, 12.)),
                )
        };
        col()
            .gap(px(10.))
            .flex_none()
            .child(label(root.display().to_string(), SUB, Role::Code).whitespace_normal())
            .child(
                row()
                    .gap(px(8.))
                    .child(label("工作区", SUB, Role::Body))
                    .child(label(state.title(), MAIN, Role::Body).truncate()),
            )
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(label("项目管理 Bot", GOLD, Role::Emphasis))
            .child(field(
                "setup-host",
                "运行环境",
                host.map_or_else(|| "本机".ui_text().to_string(), |h| h.name.clone()),
                Picker::Host,
            ))
            .child(field(
                "setup-agent",
                "Agent",
                AGENTS[state.agent].name.into(),
                Picker::Agent,
            ))
            .child(field(
                "setup-account",
                "账号",
                self.profile_label(state.profile),
                Picker::Profile,
            ))
            .when(host.is_some_and(|h| h.kind.remote()), |d| {
                d.child(deck_text("请在运行环境中配置项目目录映射后再执行任务", SUB))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{AGENTS, Action, Catalog, Change, Cmd, Form, Path, Update, act, form, px};
    use crate::{
        store::workspace::Space,
        ui::tests::{act as apply, fixture},
    };
    use gpui::{Modifiers, TestAppContext, size};

    fn catalog(active: i64) -> Catalog {
        Catalog {
            active,
            spaces: vec![Space {
                id: 1,
                name: "我的工作区".into(),
                projects: 1,
                attention: 0,
            }],
            ..Default::default()
        }
    }

    #[gpui::test]
    fn dropdown_and_project_form_target_the_current_workspace(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        cx.simulate_resize(size(px(1300.), px(860.)));
        view.update(cx, |w, cx| {
            w.sync_workspace(catalog(1), cx);
            cx.notify();
        });
        cx.run_until_parked();
        let point = cx.debug_bounds("workspace-switch").unwrap().center();
        cx.simulate_click(point, Modifiers::none());
        let point = cx.debug_bounds("space-pick-1").unwrap().center();
        cx.simulate_click(point, Modifiers::none());
        cx.simulate_input("Team");
        cx.simulate_keystrokes("enter");
        assert!(rx.try_iter().any(|cmd|matches!(cmd,Cmd::Workspace(Change::Create(n,v)) if n=="Team" && v.session==Some(7))));
        apply(&view, cx, form(Form::Add("/one/Stars".into())));
        cx.simulate_keystrokes("tab");
        cx.simulate_input("负责集成测试");
        apply(
            &view,
            cx,
            act(Action::Agent(
                AGENTS.iter().position(|p| p.id == "claude").unwrap(),
            )),
        );
        cx.simulate_keystrokes("enter");
        assert!(rx.try_iter().any(|cmd|matches!(cmd,Cmd::Workspace(Change::Add(root,setup)) if root==Path::new("/one/Stars") && setup.details.name=="Stars" && setup.details.description=="负责集成测试" && setup.agent=="claude" && setup.profile==0 && setup.host.is_none())));
    }

    #[gpui::test]
    fn switching_hides_old_sessions_and_restores_drafts_and_navigation(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.update(|win, app| {
            view.update(app, |w, cx| {
                w.sync_workspace(catalog(1), cx);
                w.layout.collapsed_projects.insert("/test".into());
                w.workspace.sections = 2;
                let mut original = catalog(1);
                original.view = w.space_view();
                let sessions = w.library.items.clone();
                let project = w.project.clone().unwrap();
                w.library
                    .feeds
                    .get_mut(&7)
                    .unwrap()
                    .editor
                    .insert("pending");
                w.update(Update::Workspace(Box::new(catalog(2))), win, cx);
                w.update(Update::Library(vec![], vec![]), win, cx);
                assert!(
                    w.library.current.is_none()
                        && w.library.feeds.is_empty()
                        && w.project.is_none()
                );
                assert!(w.workspace.open(2) && w.layout.collapsed_projects.is_empty());
                w.update(Update::Sent(7, "earlier".into()), win, cx);
                assert!(w.library.feeds.is_empty());
                w.update(Update::Workspace(Box::new(original)), win, cx);
                w.update(Update::Library(vec!["/test".into()], sessions), win, cx);
                w.update(Update::Project(project, true), win, cx);
                assert_eq!(w.library.current, Some(7));
                assert_eq!(w.library.feeds[&7].editor.text, "pending");
                assert!(
                    !w.workspace.open(2)
                        && w.layout.collapsed_projects.contains(Path::new("/test"))
                );
            })
        });
    }
}
