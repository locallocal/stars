//! Desktop preferences and their transient navigation state. Controls share
//! the main workspace's focus so they never target a background terminal.
use super::*;
use crate::extensions::{
    locale::LANGUAGES,
    themes::{self, THEMES},
};
mod effects;
mod general;
pub(super) mod notifications;
pub(super) mod pages;
mod preferences;
pub(super) mod shortcuts;
mod storage;
#[cfg(test)]
mod tests;
mod view;
use preferences::Preferences;
pub(super) use preferences::restore_recent;
use view::{section, setting_row};

pub(super) fn set_appearance(window: &Window) {
    themes::set_system_light(matches!(
        window.appearance(),
        WindowAppearance::Light | WindowAppearance::VibrantLight
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    General,
    Terminal,
    Agents,
    Accounts,
    Notifications,
    Shortcuts,
    Extensions,
    Remote,
    Privacy,
    About,
}
impl Page {
    const ALL: [Self; 10] = [
        Self::General,
        Self::Terminal,
        Self::Agents,
        Self::Accounts,
        Self::Notifications,
        Self::Shortcuts,
        Self::Extensions,
        Self::Remote,
        Self::Privacy,
        Self::About,
    ];
    fn info(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::General => (
                "通用",
                "settings",
                &[
                    "外观与语言",
                    "配色主题",
                    "跟随系统",
                    "界面语言",
                    "背景效果",
                    "效果强度",
                    "减少动态效果",
                    "字体",
                    "界面字体",
                    "终端字体",
                    "字号",
                    "应用数据目录",
                    "更改目录",
                    "打开目录",
                    "storage folder data directory",
                    "启动与退出",
                    "启动时恢复上次工作区",
                    "有会话运行时，退出前确认",
                    "theme language font appearance background effects motion",
                ],
            ),
            Self::Terminal => (
                "终端与会话",
                "terminal",
                &[
                    "默认 Shell",
                    "光标样式",
                    "选中即复制",
                    "滚动缓冲区",
                    "运行环境",
                    "添加运行环境",
                    "管理运行环境",
                    "SSH 主机",
                    "云沙箱",
                    "terminal cursor scrollback ssh starsd docker hosts",
                ],
            ),
            Self::Agents => (
                "Agent 与 CLI",
                "bots",
                &["默认 Agent", "可执行程序", "启动参数", "路径", "agent cli"],
            ),
            Self::Accounts => (
                "账号与配额",
                "profile",
                &[
                    "本地 Token 预算",
                    "新建独立账号",
                    "删除账号",
                    "token budget account",
                ],
            ),
            Self::Notifications => (
                "通知",
                "bell",
                &["任务完成", "审批提醒", "通知声音", "notification sound"],
            ),
            Self::Shortcuts => (
                "快捷键",
                "keyboard",
                &[
                    "快速搜索",
                    "快速启动 Agent",
                    "用量与监控",
                    "会话交接",
                    "新建会话",
                    "切换活跃会话",
                    "键盘",
                    "shortcut keymap",
                ],
            ),
            Self::Extensions => (
                "扩展",
                "extensions",
                &[
                    "插件市场",
                    "已安装",
                    "导入本地扩展",
                    "扩展权限",
                    "语言包",
                    "extensions plugins marketplace",
                ],
            ),
            Self::Remote => (
                "移动端连接",
                "phone",
                &[
                    "手机",
                    "远程访问服务",
                    "配对新设备",
                    "配对码",
                    "生成配对码",
                    "已配对设备",
                    "设备授权",
                    "管理设备",
                    "消息平台集成",
                    "微信 飞书",
                    "mobile phone remote access pairing device slack wecom feishu",
                ],
            ),
            Self::Privacy => (
                "隐私与安全",
                "shield",
                &["本地数据", "日志", "privacy security"],
            ),
            Self::About => (
                "关于 Stars",
                "info",
                &["版本信息", "检查更新", "开源许可", "about version updates"],
            ),
        }
    }
    fn matches(self, query: &str) -> bool {
        let (title, _, terms) = self.info();
        let contains = |s: &'static str| {
            s.to_lowercase().contains(query) || s.ui_text().to_lowercase().contains(query)
        };
        contains(title)
            || terms.iter().any(|t| contains(t))
            || (self == Self::Agents
                && AGENTS.iter().any(|a| {
                    contains(a.name) || a.commands().iter().any(|command| contains(command))
                }))
            || (self == Self::General
                && (THEMES.iter().any(|(name, _)| contains(name))
                    || background::Kind::ALL
                        .iter()
                        .any(|kind| contains(kind.label()))
                    || LANGUAGES.iter().any(|language| language.matches(query))))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MenuKind {
    Theme(bool),
    Language,
    UiFont,
    TerminalFont,
}
struct Picker {
    kind: MenuKind,
    origin: Point<Pixels>,
    filter: chat::Editor,
    index: usize,
    scroll: ScrollHandle,
}

pub(super) struct State {
    pub prefs: Preferences,
    pub fonts: Vec<String>,
    path: Option<PathBuf>,
    read_only: bool,
    failure: Option<String>,
    page: Page,
    query: chat::Editor,
    pub(super) searching: bool,
    search_index: usize,
    menu: Option<Picker>,
    resetting: bool,
    child: Option<Deck>,
    effects: effects::Slider,
    storage: storage::State,
    general_scroll: ScrollHandle,
    pages: pages::State,
    shortcuts: shortcuts::State,
    notifications: notifications::State,
}
impl State {
    pub(super) fn load(cx: &Cx) -> Self {
        #[cfg(test)]
        let path: Option<PathBuf> = None;
        #[cfg(not(test))]
        let path = preferences::path().ok();
        Self::from_path(cx, path)
    }
    fn from_path(cx: &Cx, path: Option<PathBuf>) -> Self {
        let mut fonts = cx.text_system().all_font_names();
        fonts.retain(|name| !name.starts_with('.') && !name.is_empty());
        fonts.sort_by_cached_key(|name| name.to_lowercase());
        fonts.dedup();
        let (prefs, failure) = match path.as_deref().map(Preferences::load).transpose() {
            Ok(p) => (p.unwrap_or_default(), None),
            Err(_) => {
                // Preserve the original file and avoid enabling log reads on a parse error.
                let mut prefs = Preferences::default();
                prefs.terminal.native_logs = false;
                (
                    prefs,
                    Some(
                        "无法读取 preferences.json。请修复文件并重启 Stars。"
                            .ui_text()
                            .to_string(),
                    ),
                )
            }
        };
        Self {
            prefs,
            fonts,
            path,
            read_only: failure.is_some(),
            failure,
            page: Page::General,
            query: Default::default(),
            searching: false,
            search_index: 0,
            menu: None,
            resetting: false,
            child: None,
            effects: Default::default(),
            storage: storage::State::new(),
            general_scroll: ScrollHandle::new(),
            pages: Default::default(),
            shortcuts: Default::default(),
            notifications: Default::default(),
        }
    }
    pub(super) fn search_editor(&self) -> Option<&chat::Editor> {
        if self.resetting {
            return None;
        }
        self.menu
            .as_ref()
            .map(|m| &m.filter)
            .or_else(|| self.searching.then_some(&self.query))
    }

    fn results(&self) -> Vec<Page> {
        let query = self.query.text.trim().to_lowercase();
        Page::ALL
            .into_iter()
            .filter(|p| p.matches(&query))
            .collect()
    }
    fn clear_transient(&mut self) {
        self.menu = None;
        self.query = Default::default();
        self.searching = false;
        self.search_index = 0;
        self.resetting = false;
        self.shortcuts = Default::default();
        self.effects.clear();
        self.storage.reset_review();
        self.pages = Default::default();
    }
}
#[derive(Clone)]
pub(super) enum Action {
    Open(Page),
    Back,
    Search,
    Cancel,
    Reset,
    ConfirmReset,
    Mode(Option<bool>),
    Select(usize),
    ToggleBackground,
    BackgroundKind(background::Kind),
    ReduceMotion,
    Size { terminal: bool, delta: i8 },
    Restore,
    ConfirmQuit,
    Storage(storage::Action),
    More(pages::Action),
    Shortcut(shortcuts::Action),
    Notification(notifications::Action),
}
pub(super) fn open() -> Act {
    Act::Settings(Action::Open(Page::General))
}
fn act(a: Action) -> Act {
    Act::Settings(a)
}

impl Workspace {
    pub(super) fn route_deck(&mut self, next: Option<Deck>) {
        if next != self.deck && (self.deck == Some(Deck::Bots) || next == Some(Deck::Bots)) {
            self.bots.close_detail();
        }
        if matches!(next, Some(Deck::ProjectHome | Deck::ProjectAgent)) {
            self.inspector.park_preview();
        }
        if self.deck == Some(Deck::Settings) {
            self.leave_settings();
            self.settings.child = next.filter(|d| *d == Deck::Hosts);
        } else if next.is_none()
            && self
                .settings
                .child
                .take()
                .is_some_and(|d| Some(d) == self.deck)
        {
            self.deck = Some(Deck::Settings);
            return;
        } else if next != self.deck {
            self.settings.child = None;
        }
        self.deck = next;
    }
    pub(super) fn leave_settings(&mut self) {
        self.marked.clear();
        self.settings.clear_transient();
        self.settings.child = None;
        self.extensions.reset_view();
    }
    fn update_appearance(
        &mut self,
        cx: &mut Cx,
        mutate: impl FnOnce(&mut crate::extensions::Settings),
    ) {
        let mut next = self.extensions.settings.clone();
        mutate(&mut next);
        if let Err(e) = self.save_extensions(next, cx) {
            self.error = Some(crate::redaction::redact(&format!("{e:#}")));
        }
    }
    pub(super) fn open_settings_page(&mut self, page: Page) {
        self.dialog.active = None;
        self.obs.visible = false;
        self.leave_settings();
        self.settings.page = page;
        self.deck = Some(Deck::Settings);
        if page == Page::Agents {
            self.send(Cmd::Detect);
        }
    }

    pub(super) fn showing_extensions(&self) -> bool {
        self.deck == Some(Deck::Settings)
            && self.settings.page == Page::Extensions
            && self.settings.query.text.is_empty()
    }

    pub(super) fn settings_action(&mut self, action: Action, cx: &mut Cx) {
        use self::Action::*;
        self.settings.effects.clear();
        if !matches!(action, Select(_)) {
            self.settings.menu = None;
        }
        self.marked.clear();
        match action {
            Open(page) => self.open_settings_page(page),
            Back => {
                self.leave_settings();
                self.deck = None;
            }
            Search => {
                self.extensions.blur_search();
                self.settings.searching = true;
                self.settings.shortcuts = Default::default();
            }
            Cancel => {
                self.settings.resetting = false;
            }
            Reset => self.settings.resetting = true,
            ConfirmReset => {
                self.settings.resetting = false;
                if self.settings.read_only {
                    self.error = self.settings.failure.clone();
                    cx.notify();
                    return;
                }
                self.update_appearance(cx, |s| {
                    s.theme = 0;
                    s.choose_language(Some(0));
                    s.custom_theme = None;
                    s.follow_system = false;
                    s.day_theme = None;
                    s.night_theme = None;
                });
                if self.error.is_none() {
                    self.change_prefs(cx, |p| {
                        let d = Preferences::default();
                        p.ui_font = d.ui_font;
                        p.background = d.background;
                        p.ui_size = d.ui_size;
                        p.terminal.font_family = d.terminal.font_family;
                        p.terminal.font_size = d.terminal.font_size;
                        p.restore = d.restore;
                        p.confirm_quit = d.confirm_quit;
                    });
                }
            }
            Mode(light) => self.update_appearance(cx, |s| {
                if let Some(light) = light {
                    s.choose_theme(s.palette_index(light));
                } else {
                    s.follow_system = true;
                    s.custom_theme = None;
                }
            }),
            Select(i) => self.select_preference(i, cx),
            ToggleBackground => {
                self.change_prefs(cx, |p| p.background.enabled = !p.background.enabled)
            }
            BackgroundKind(kind) => self.change_prefs(cx, |p| p.background.kind = kind),
            ReduceMotion => self.change_prefs(cx, |p| {
                p.background.reduced_motion = !p.background.reduced_motion
            }),
            Size { terminal, delta } => self.change_prefs(cx, |p| {
                let n = if terminal {
                    &mut p.terminal.font_size
                } else {
                    &mut p.ui_size
                };
                *n = n.saturating_add_signed(delta);
            }),
            Restore => self.change_prefs(cx, |p| p.restore = !p.restore),
            ConfirmQuit => self.change_prefs(cx, |p| p.confirm_quit = !p.confirm_quit),
            Storage(action) => self.storage_action(action, cx),
            More(a) => self.more_action(a, cx),
            Shortcut(a) => self.shortcut_action(a, cx),
            Notification(a) => self.notification_action(a, cx),
        }
        cx.notify();
    }
    pub(super) fn settings_text(&mut self, text: &str) {
        if self.settings.resetting {
            return;
        }
        if self.showing_extensions() && !self.settings.searching {
            self.extensions.search_text(text);
            return;
        }
        let target = if let Some(menu) = &mut self.settings.menu {
            menu.index = 0;
            menu.scroll.scroll_to_item(0);
            &mut menu.filter
        } else if self.settings.searching {
            self.settings.search_index = 0;
            &mut self.settings.query
        } else {
            return;
        };
        target.insert_limited(text, 80, false);
    }
    pub(super) fn settings_key(&mut self, k: &Keystroke, cmd: bool, win: &mut Window, cx: &mut Cx) {
        if self.record_shortcut(k, cx) {
            cx.stop_propagation();
            return;
        }
        let key = k.key.as_str();
        if !cmd && self.background_intensity_key(key, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.showing_extensions() && !self.settings.searching && self.extension_key(key, cmd, cx)
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let action = if self.settings.resetting {
            match key {
                "escape" => Some(Action::Cancel),
                "enter" => Some(Action::ConfirmReset),
                _ => None,
            }
        } else if key == "escape" {
            if self.settings.menu.take().is_some() {
                None
            } else if self.settings.searching || !self.settings.query.text.is_empty() {
                self.settings.clear_transient();
                None
            } else {
                Some(Action::Back)
            }
        } else if cmd && key == "f" {
            Some(Action::Search)
        } else if cmd && key == "v" {
            if let Some(t) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.settings_text(&t);
            }
            None
        } else if let Some(menu) = &mut self.settings.menu {
            match key {
                _ if menu.filter.edit_key(key, cmd, cx) => {
                    if matches!(key, "backspace" | "delete" | "x") {
                        menu.index = 0;
                        menu.scroll.scroll_to_item(0);
                    }
                    None
                }
                "up" | "down" | "enter" => self.navigate_menu(key),
                _ => return,
            }
        } else if self.settings.searching {
            match key {
                _ if self.settings.query.edit_key(key, cmd, cx) => {
                    if matches!(key, "backspace" | "delete" | "x") {
                        self.settings.search_index = 0;
                    }
                    None
                }
                "up" | "down" | "enter" => {
                    let hits = self.settings.results();
                    let i = &mut self.settings.search_index;
                    if key == "enter" {
                        hits.get(*i).copied().map(Action::Open)
                    } else {
                        *i = step_index(*i, hits.len(), key == "up");
                        None
                    }
                }
                _ => return,
            }
        } else {
            match key {
                "up" | "down" => {
                    let i = step_index(self.settings.page as usize, Page::ALL.len(), key == "up");
                    Some(Action::Open(Page::ALL[i]))
                }
                _ => return,
            }
        };
        if let Some(a) = action {
            self.apply(act(a), win, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }
}
fn step_index(index: usize, len: usize, reverse: bool) -> usize {
    let n = len.max(1);
    (index + if reverse { n - 1 } else { 1 }) % n
}
