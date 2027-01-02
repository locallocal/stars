//! Dialog input, validation and submission to the owning tool.
mod budget;
mod launcher;
mod orbit;
mod quick;
mod view;
use super::*;

#[derive(Default)]
pub(super) struct State {
    pub(super) jump_filter: usize,
    pub(super) query: String,
    pub(super) index: usize,
    pub(super) quick_search: bool,
    pub(super) quick_caret: Rc<Cell<Bounds<Pixels>>>,
    pub(super) quick_hovered: bool,
    origin: Option<quick::Selection>,
    pub(super) active: Option<Dialog>,
    pub(super) form: chat::Editor,
    pub(super) budget: budget::BudgetEditor,
    pub(super) form_scroll: ScrollHandle,
}

#[derive(Clone)]
pub(super) enum Field {
    Settings(settings::pages::Action),
    Extensions(extensions::Action),
    Runs(runs::Action),
    Bots(bots::Action),
    Race(race::Action),
}
#[derive(Clone)]
pub(super) enum Dialog {
    Space(spaces::Form),
    FileChanges(Option<PathBuf>),
    Field(String, Field),
    Note,
    AddProfile,
    DeleteProfile(i64),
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
        running: usize,
    },
    Paste(i64, String),
}

impl Dialog {
    fn title(&self) -> SharedString {
        match self {
            // Field titles are already localized at the call site and may
            // contain user data. Never use them as language-pack keys.
            Dialog::Field(title, _) => return title.clone().into(),
            Dialog::Space(f) => f.title(),
            Dialog::Note => "批注",
            Dialog::FileChanges(_) => "有未保存的更改",
            Dialog::AddProfile => "新建独立账号",
            Dialog::DeleteProfile(_) => "删除独立账号",
            Dialog::Budget(_) => "本地 Token 预算",
            Dialog::Address => "预览本地服务或项目文件",
            Dialog::Quick => "快速启动 Agent",
            Dialog::Branch(kind) => match *kind {
                "review" => "发起跨 Agent 审查",
                "fork" => "新建分支会话",
                _ => "会话交接",
            },
            Dialog::Trees => "切换工作树",
            Dialog::Create => "新建工作树",
            Dialog::Jump => "快速搜索",
            Dialog::Programs => "配置 CLI 程序",
            Dialog::Info => "Stars   ·   v1.0 GA",
            Dialog::Metrics => "会话用量与状态",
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
        match d {
            Dialog::Budget(id) => {
                let Some(profile) = self.profiles.iter().find(|p| p.id == id) else {
                    return;
                };
                self.dialog.budget = budget::BudgetEditor::new(profile);
            }
            Dialog::DeleteProfile(id) if id <= 0 || !self.profiles.iter().any(|p| p.id == id) => {
                return;
            }
            _ => (),
        }
        self.save_launcher(&d);
        self.dialog.jump_filter = 0;
        self.dialog.query.clear();
        self.marked.clear();
        self.dialog.index = 0;
        if d.single_field() {
            self.dialog.form = Default::default();
        }
        if matches!(d, Dialog::Address) {
            self.dialog
                .form
                .insert_limited(&self.inspector.address, 4096, false);
        }
        if matches!(d, Dialog::Branch(_)) && self.library.active().is_none() {
            self.error = Some("请先选择一个会话".ui_text().to_string());
            cx.notify();
            return;
        }
        if matches!(d, Dialog::Quick) {
            self.dialog.quick_hovered = false;
            self.reset_quick_search();
        }
        if matches!(d, Dialog::Quick | Dialog::Programs) {
            self.send(Cmd::Detect);
        }
        self.dialog.active = Some(d);
    }

    pub(super) fn submit_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        use Act::*;
        if self.bot_editor_open() {
            self.submit_bot_creation();
            return;
        }
        match self.dialog.active.clone() {
            Some(Dialog::Field(_, f)) => {
                let value = self.dialog.form.text.clone();
                self.dialog.active = None;
                match f {
                    Field::Settings(a) => self.settings_field(a, value, cx),
                    Field::Extensions(a) => self.extensions_field(a, value, cx),
                    Field::Runs(a) => self.runs_field(a, value, cx),
                    Field::Race(a) => self.race_field(a, value, cx),
                    Field::Bots(a) => self.bots_field(a, value, cx),
                }
            }
            Some(Dialog::Space(f)) => self.submit_space(f),
            Some(Dialog::Note) => self.note_submit(cx),
            Some(Dialog::AddProfile) => {
                self.send(Cmd::AddProfile(self.dialog.form.text.clone()));
                self.dismiss_dialog();
            }
            Some(Dialog::Budget(id)) => {
                if let Some([short, long]) = self.dialog.budget.validate() {
                    self.send(Cmd::Budget(id, short, long));
                    self.dismiss_dialog();
                }
            }
            Some(Dialog::Address) => {
                let url = self.dialog.form.text.clone();
                self.apply(Browser(url), window, cx);
            }
            Some(Dialog::Quick) => {
                if let Some(action) = self.quick_action(self.dialog.index) {
                    self.apply(action, window, cx);
                }
            }
            Some(Dialog::Create) => {
                if self.dialog.form.text.is_empty() {
                    self.error = Some("请输入分支名".ui_text().to_string());
                } else if let Some(path) = self.root() {
                    self.busy = true;
                    let branch = std::mem::take(&mut self.dialog.form).text;
                    self.dismiss_dialog();
                    self.send(Cmd::Create(path, branch));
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
