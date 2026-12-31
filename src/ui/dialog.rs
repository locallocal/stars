//! Dialog input, validation and submission to the owning tool.
mod view;
use super::*;

#[derive(Default)]
pub(super) struct State {
    pub(super) jump_filter: usize,
    pub(super) query: String,
    pub(super) index: usize,
    pub(super) active: Option<Dialog>,
    pub(super) form: chat::Editor,
    pub(super) form_scroll: ScrollHandle,
}

#[derive(Clone)]
pub(super) enum Field {
    Settings(settings::pages::Action),
    Hosts(hosts::Action),
    Extensions(extensions::Action),
    Runs(runs::Action),
    Bots(bots::Action),
    Race(race::Action),
}
#[derive(Clone)]
pub(super) enum Dialog {
    Field(String, Field),
    Note,
    Profiles,
    AddProfile,
    Budget(i64),
    Address,
    Branch(&'static str),
    Quick,
    Trees,
    Create,
    Jump,
    Info,
    Programs,
    Metrics,
    Remove(PathBuf),
    Confirm {
        target: Option<i64>,
        ports: Vec<u16>,
        unknown: bool,
    },
    Paste(i64, String),
}

impl Dialog {
    fn title(&self) -> SharedString {
        match self {
            // Field titles are already localized at the call site and may
            // contain user data. Never use them as language-pack keys.
            Dialog::Field(title, _) => return title.clone().into(),
            Dialog::Note => "批注",
            Dialog::Profiles => "账号与配额",
            Dialog::AddProfile => "新建隔离账号",
            Dialog::Budget(_) => "本地滚动预算",
            Dialog::Address => "预览本地服务或项目文件",
            Dialog::Quick => "快速启动 Agent",
            Dialog::Branch(kind) => match *kind {
                "review" => "发起独立审查",
                "fork" => "分叉会话",
                _ => "阶段交接 · Handoff",
            },
            Dialog::Trees => "切换工作树",
            Dialog::Create => "新建 Git Worktree",
            Dialog::Jump => "快速跳转",
            Dialog::Programs => "配置 CLI 程序",
            Dialog::Info => "Stars   ·   v1.0 GA",
            Dialog::Metrics => "当前会话遥测",
            Dialog::Remove(_) => "移除项目记录",
            Dialog::Confirm { ports, .. } if !ports.is_empty() => "检测到正在监听的服务",
            Dialog::Confirm { .. } => "关闭运行中的会话",
            Dialog::Paste(..) => "确认多行粘贴",
        }
        .ui_text()
    }
}

impl Workspace {
    pub(super) fn open_dialog(&mut self, d: Dialog, cx: &mut Cx) {
        self.dialog.jump_filter = 0;
        self.dialog.query.clear();
        self.marked.clear();
        self.dialog.index = 0;
        if matches!(d, Dialog::Address) {
            self.dialog.query = self.inspector.address.clone();
        }
        if let Dialog::Budget(id) = d
            && let Some(p) = self.profiles.iter().find(|p| p.id == id)
        {
            self.dialog.query = format!("{} {}", p.short, p.long);
        }
        if matches!(d, Dialog::Branch(_)) && self.library.active().is_none() {
            self.error = Some("请先选择一个会话".ui_text().to_string());
            cx.notify();
            return;
        }
        if matches!(d, Dialog::Quick) {
            self.dialog.index = AGENTS
                .iter()
                .position(|p| {
                    p.id == self.settings.prefs.default_agent
                        && self.launcher.available.contains(&p.id)
                })
                .or_else(|| {
                    AGENTS
                        .iter()
                        .position(|p| self.launcher.available.contains(&p.id))
                })
                .unwrap_or(0);
        }
        self.dialog.active = Some(d);
    }

    pub(super) fn submit_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        use Act::*;
        match self.dialog.active.clone() {
            Some(Dialog::Field(_, f)) => {
                let value = self.dialog.form.text.clone();
                self.dialog.active = None;
                match f {
                    Field::Settings(a) => self.settings_field(a, value, cx),
                    Field::Hosts(a) => self.hosts_field(a, value, cx),
                    Field::Extensions(a) => self.extensions_field(a, value, cx),
                    Field::Runs(a) => self.runs_field(a, value, cx),
                    Field::Race(a) => self.race_field(a, value, cx),
                    Field::Bots(a) => self.bots_field(a, value, cx),
                }
            }
            Some(Dialog::Note) => self.note_submit(cx),
            Some(Dialog::AddProfile) => {
                self.send(Cmd::AddProfile(self.dialog.query.clone()));
                self.dialog.active = Some(Dialog::Profiles);
            }
            Some(Dialog::Budget(id)) => {
                self.send(Cmd::Budget(id, self.dialog.query.clone()));
                self.dialog.active = Some(Dialog::Profiles);
            }
            Some(Dialog::Address) => {
                let url = self.dialog.query.clone();
                self.apply(Browser(url), window, cx);
            }
            Some(Dialog::Quick) => {
                let p = AGENTS[self.dialog.index.min(AGENTS.len() - 1)];
                self.apply(
                    if self.launcher.available.contains(&p.id) {
                        Start(p.id)
                    } else {
                        Modal(Dialog::Programs)
                    },
                    window,
                    cx,
                );
            }
            Some(Dialog::Create) => {
                if self.dialog.query.is_empty() {
                    self.error = Some("请输入分支名".ui_text().to_string());
                } else if let Some(path) = self.root() {
                    self.busy = true;
                    self.dialog.active = None;
                    self.send(Cmd::Create(path, self.dialog.query.clone()));
                }
            }
            Some(Dialog::Jump) => {
                if let Some((_, act)) = self.results().get(self.dialog.index) {
                    self.dialog.active = None;
                    self.apply(act.clone(), window, cx);
                }
            }
            _ => (),
        }
    }
}
