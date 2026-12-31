//! Native fleet. Saving and searching never connect to a host. Only the
//! explicit confirmation action can open a transport or start sampling.
use super::*;
use crate::hosts::{Config, Draft, Event, Fleet, Kind, Request, Sample};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct State {
    fleet: Fleet,
    selected: Option<i64>,
    draft: Option<Draft>,
    pending: Option<Pending>,
    watching: HashSet<i64>,
    samples: HashMap<i64, Vec<Sample>>,
    failures: HashMap<i64, String>,
    notice: Option<(String, u32)>,
}
impl State {
    pub(super) fn count(&self) -> usize {
        self.fleet.configs.len()
    }
    pub(super) fn name(&self, session: i64) -> Option<&str> {
        self.fleet.sessions.get(&session).map(|id| {
            id.and_then(|id| self.get(id))
                .map_or("已移除目标", |cfg| cfg.name.as_str())
        })
    }
    fn get(&self, id: i64) -> Option<&Config> {
        self.fleet.configs.iter().find(|cfg| cfg.id == id)
    }
    fn belongs(&self, session: i64, host: Option<i64>) -> bool {
        match host {
            None => !self.fleet.sessions.contains_key(&session),
            Some(id) => self.fleet.sessions.get(&session) == Some(&Some(id)),
        }
    }
}
#[derive(Clone, Copy)]
enum Pending {
    Launch(i64, &'static str),
    Watch(i64),
    Remove(i64),
}
impl Pending {
    fn id(self) -> i64 {
        match self {
            Self::Launch(id, _) | Self::Watch(id) | Self::Remove(id) => id,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Edit {
    Name,
    Target,
    Directory,
    Session,
}
#[derive(Clone)]
pub(super) enum Action {
    Select(Option<i64>),
    Refresh,
    New,
    Duplicate(i64),
    Kind(Kind),
    Bind(PathBuf),
    Edit(Edit),
    Network,
    Save,
    Close,
    Launch(i64, &'static str),
    Watch(i64),
    Remove(i64),
    Confirm,
    Cancel,
    Dismiss,
}
fn ink(kind: Kind) -> u32 {
    match kind {
        Kind::Ssh => BLUE,
        Kind::Starsd => GREEN,
        Kind::Docker => 0x67a6ff,
        Kind::Cloud => 0xb3a0ff,
    }
}
fn card() -> Div {
    col()
        .min_w_0()
        .flex_shrink_0()
        .p(px(16.))
        .gap(px(12.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(12.))
}
fn heading(s: impl UiText) -> Div {
    label(s, MAIN, 14.)
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
}
fn words(s: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(19.))
        .text_color(rgb(color))
        .child(s.ui_text())
}
fn endpoint(cfg: &Config) -> String {
    match cfg.kind {
        Kind::Cloud => serde_json::from_str::<Vec<String>>(&cfg.target)
            .ok()
            .and_then(|a| a.into_iter().next())
            .unwrap_or_else(|| "自定义启动器".into()),
        _ => cfg.target.clone(),
    }
}
fn numeric(session: &str) -> bool {
    !session.is_empty() && session.bytes().all(|b| b.is_ascii_digit())
}
fn info(kind: Kind, network: bool) -> &'static str {
    match kind {
        Kind::Ssh => {
            "在远端目录启动原生终端。请在终端核对主机指纹并登录。关闭连接可能会终止远端程序。"
        }
        Kind::Starsd => {
            "通过 SSH 连接对端已运行的 starsd。会话名用于创建或复用会话，数字编号仅连接已有会话。断开后远端程序继续运行。"
        }
        Kind::Docker if network => {
            "允许容器联网。整个工作树以只读方式挂载，包含隐藏文件。容器内修改只写入临时副本，退出即清除。请核对镜像和目录中的敏感数据。"
        }
        Kind::Docker => {
            "默认禁用网络。整个工作树以只读方式挂载，包含隐藏文件。容器内修改只写入临时副本，退出即清除。镜像需在本机已存在。"
        }
        Kind::Cloud => {
            "将运行你指定的本机程序。启动器可访问本机文件，也可能上传项目、创建计费资源。请自行核对配方与服务商的隔离、回收策略。"
        }
    }
}
fn field_spec(d: &Draft, edit: Edit) -> (&'static str, &str, &'static str) {
    match edit {
        Edit::Name => ("目标名称", &d.name, "例如  开发机"),
        Edit::Target => match d.kind {
            Kind::Ssh | Kind::Starsd => {
                ("SSH 目标", &d.target, "user@host  或  ~/.ssh/config 别名")
            }
            Kind::Docker => ("本地镜像", &d.target, "例如  devtools:stable"),
            Kind::Cloud => ("启动参数", &d.target, "JSON 数组，首项是本机程序的绝对路径"),
        },
        Edit::Directory => ("远端目录", &d.directory, "例如  /srv/project"),
        Edit::Session => ("会话名或 ID", &d.session, "例如  build-main  或  42"),
    }
}

impl Workspace {
    pub(super) fn host_results(&self) -> Vec<(String, Act)> {
        self.hosts
            .fleet
            .configs
            .iter()
            .map(|c| {
                (
                    format!(
                        "{} · {} · {} · {}",
                        c.kind.title(),
                        c.name,
                        endpoint(c),
                        name(&c.root)
                    ),
                    Act::Hosts(Action::Select(Some(c.id))),
                )
            })
            .collect()
    }
    pub(super) fn hosts_event(&mut self, event: Event, cx: &mut Cx) {
        let h = &mut self.hosts;
        match event {
            Event::Snapshot(fleet) => {
                h.watching
                    .retain(|id| fleet.configs.iter().any(|c| c.id == *id));
                h.samples.retain(|id, _| h.watching.contains(id));
                h.failures.retain(|id, _| h.watching.contains(id));
                h.fleet = fleet;
                if h.selected.is_some_and(|id| h.get(id).is_none()) {
                    h.selected = None;
                    h.pending = None;
                }
            }
            Event::Added(id) => {
                h.selected = Some(id);
                h.draft = None;
                h.notice = Some(("目标已保存，选择程序后可连接".into(), GREEN));
            }
            Event::Watching(id, enabled) => {
                if enabled {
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
                    h.failures.insert(id, e);
                }
            },
            Event::Sample(..) => (),
            Event::Error(msg) => h.notice = Some((msg, RED)),
        }
        cx.notify();
    }
    pub(super) fn hosts_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog = None;
        if let (Some(d), Action::Edit(field)) = (&mut self.hosts.draft, a) {
            let slot = match field {
                Edit::Name => &mut d.name,
                Edit::Target => &mut d.target,
                Edit::Directory => &mut d.directory,
                Edit::Session => &mut d.session,
            };
            *slot = value.trim().to_owned();
        }
        cx.notify();
    }
    pub(super) fn hosts_action(&mut self, a: Action, cx: &mut Cx) {
        self.hosts.notice = None;
        let pending = self.hosts.pending.take();
        match a {
            Action::Select(id) => {
                self.deck = Some(Deck::Hosts);
                self.obs.visible = false;
                self.hosts.selected = id;
                self.hosts.draft = None;
                self.send(Cmd::Hosts(Request::Refresh));
            }
            Action::Refresh => self.send(Cmd::Hosts(Request::Refresh)),
            Action::New => {
                if let Some(root) = self.root().or_else(|| self.roots.first().cloned()) {
                    self.hosts.draft = Some(Draft {
                        root,
                        ..Default::default()
                    });
                } else {
                    self.hosts.notice = Some(("请先打开一个项目或工作树".into(), GOLD));
                }
            }
            Action::Duplicate(id) => {
                if let Some(cfg) = self.hosts.get(id) {
                    let mut draft = cfg.draft();
                    draft.name = format!("{} 副本", draft.name);
                    self.hosts.draft = Some(draft);
                }
            }
            Action::Kind(kind) => {
                if let Some(d) = &mut self.hosts.draft {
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
            }
            Action::Bind(path) => {
                if let Some(d) = &mut self.hosts.draft {
                    d.root = path
                }
            }
            Action::Edit(field) => {
                if let Some(d) = &self.hosts.draft {
                    let (title, value, _) = field_spec(d, field);
                    let text = value.to_owned();
                    self.field(title, &text, Field::Hosts(Action::Edit(field)));
                }
            }
            Action::Network => {
                if let Some(d) = &mut self.hosts.draft {
                    d.network = !d.network
                }
            }
            Action::Save => {
                if let Some(mut draft) = self.hosts.draft.clone() {
                    if draft.kind == Kind::Starsd && numeric(&draft.session) {
                        draft.directory.clear();
                    }
                    self.send(Cmd::Hosts(Request::Add(draft)));
                }
            }
            Action::Close => self.hosts.draft = None,
            Action::Launch(id, agent) => self.hosts.pending = Some(Pending::Launch(id, agent)),
            Action::Watch(id) => {
                if self.hosts.watching.contains(&id) {
                    self.send(Cmd::Hosts(Request::Watch(id, false)))
                } else {
                    self.hosts.pending = Some(Pending::Watch(id));
                }
            }
            Action::Remove(id) => self.hosts.pending = Some(Pending::Remove(id)),
            Action::Confirm => {
                if let Some(change) = pending
                    && let Some(cfg) = self.hosts.get(change.id())
                {
                    match change {
                        Pending::Launch(id, agent) => {
                            if self.root().as_ref() != Some(&cfg.root) {
                                self.send(Cmd::Inspect(cfg.root.clone()));
                            }
                            self.send(Cmd::OpenHost(id, agent.into()));
                        }
                        Pending::Watch(id) => self.send(Cmd::Hosts(Request::Watch(id, true))),
                        Pending::Remove(id) => {
                            if self
                                .sessions
                                .iter()
                                .any(|s| s.pid.is_some() && self.hosts.belongs(s.id, Some(id)))
                            {
                                self.hosts.notice =
                                    Some(("请先关闭这个目标的活动终端".into(), GOLD));
                            } else {
                                self.send(Cmd::Hosts(Request::Remove(id)));
                            }
                        }
                    }
                }
            }
            Action::Cancel | Action::Dismiss => (),
        }
        cx.notify();
    }
    fn host_button(
        &self,
        id: impl Into<ElementId>,
        a: Action,
        text: impl UiText,
        color: u32,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, Act::Hosts(a), cx)
            .h(px(29.))
            .px(px(10.))
            .bg(rgb(RAISED))
            .child(label(text, color, 12.))
    }
    fn host_main(
        &self,
        id: &'static str,
        a: Action,
        title: &'static str,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.host_button(id, a, title, CODE, cx).bg(rgb(GOLD))
    }
    fn host_active(&self, id: Option<i64>) -> Vec<&Session> {
        self.sessions
            .iter()
            .filter(|s| s.pid.is_some() && self.hosts.belongs(s.id, id))
            .collect()
    }
    fn host_status(&self, id: Option<i64>) -> (&'static str, u32) {
        if let Some(id) = id {
            if self.hosts.watching.contains(&id) {
                if self.hosts.failures.contains_key(&id) {
                    return ("未采集", GOLD);
                }
                if self.hosts.samples.get(&id).is_some_and(|s| !s.is_empty()) {
                    return ("在线", GREEN);
                }
                return ("采样中", BLUE);
            }
            if !self.host_active(Some(id)).is_empty() {
                return ("终端活跃", GREEN);
            }
            ("未连接", MUTED)
        } else {
            ("在线", GREEN)
        }
    }
    fn host_row(&self, config: Option<&Config>, cx: &Cx) -> Stateful<Div> {
        let id = config.map(|c| c.id);
        let current = self.hosts.draft.is_none() && self.hosts.selected == id;
        let (status, tone) = self.host_status(id);
        let title = config.map_or_else(|| "本机".ui_text(), |c| c.name.clone().into());
        let kind = config.map_or("Local", |c| c.kind.title());
        self.button(
            ("host-pick", id.unwrap_or(0) as usize),
            Act::Hosts(Action::Select(id)),
            cx,
        )
        .h(px(64.))
        .w_full()
        .px(px(12.))
        .gap(px(9.))
        .rounded(px(9.))
        .border_1()
        .border_color(rgb(if current { 0x445373 } else { SIDE }))
        .bg(rgb(if current { RAISED } else { SIDE }))
        .child(icon(
            if id.is_some() { "hosts" } else { "cpu" },
            config.map_or(GOLD, |c| ink(c.kind)),
            17.,
        ))
        .child(
            col()
                .min_w_0()
                .flex_1()
                .gap(px(5.))
                .child(label(title, MAIN, 13.).truncate())
                .child(
                    row().gap(px(5.)).child(dot(tone)).child(
                        label(
                            format!("{} · {}", kind.ui_text(), status.ui_text()),
                            SUB,
                            11.,
                        )
                        .truncate(),
                    ),
                ),
        )
    }
    pub(super) fn hosts_view(&mut self, cx: &mut Cx) -> AnyElement {
        let state = &self.hosts;
        let mut nav = col()
            .w(relative(0.29))
            .min_w(px(176.))
            .max_w(px(272.))
            .bg(rgb(SIDE))
            .h_full()
            .p(px(12.))
            .gap(px(10.))
            .border_r_1()
            .border_color(rgb(BORDER));
        nav = nav.child(
            row()
                .h(px(35.))
                .gap(px(8.))
                .child(icon("hosts", GOLD, 17.))
                .child(heading("主机舰队"))
                .child(grow())
                .child(tag(format!("{}", 1 + state.count()))),
        );
        let mut list = col()
            .id("host-list")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .gap(px(6.))
            .child(self.host_row(None, cx));
        for cfg in &state.fleet.configs {
            list = list.child(self.host_row(Some(cfg), cx));
        }
        nav = nav
            .child(list)
            .child(self.host_main("host-new", Action::New, "＋ 添加目标", cx));
        let page_key = if state.draft.is_some() {
            0
        } else {
            state.selected.unwrap_or(0) as usize + 1
        };
        let mut content = col()
            .id(("host-page", page_key))
            .overflow_y_scroll()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(14.))
            .p(px(20.));
        if let Some((message, tone)) = &state.notice {
            content = content.child(
                row()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(SURFACE))
                    .gap(px(8.))
                    .child(icon("info", *tone, 15.))
                    .child(words(message.clone(), *tone).flex_1())
                    .child(self.glyph("host-dismiss", "x", Act::Hosts(Action::Dismiss), cx)),
            );
        }
        content = if let Some(draft) = &state.draft {
            content.child(self.host_editor(draft, cx))
        } else {
            let cfg = state.selected.and_then(|id| state.get(id));
            content.child(self.host_detail(cfg, cx))
        };
        let mut root = row()
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .child(nav)
            .child(content);
        if let Some(change) = state.pending
            && let Some(cfg) = state.get(change.id())
        {
            root = root.child(self.host_confirm(cfg, change, cx));
        }
        root.into_any_element()
    }
    fn host_editor(&self, draft: &Draft, cx: &Cx) -> Div {
        let mut kinds = row().flex_wrap().gap(px(6.));
        for (i, k) in [Kind::Ssh, Kind::Starsd, Kind::Docker, Kind::Cloud]
            .into_iter()
            .enumerate()
        {
            let active = draft.kind == k;
            kinds = kinds.child(
                self.host_button(
                    ("host-kind", i),
                    Action::Kind(k),
                    k.title(),
                    if active { ink(k) } else { SUB },
                    cx,
                )
                .when(active, |d| {
                    d.bg(rgb(0x172a3a)).child(icon("check", ink(k), 13.))
                }),
            );
        }
        let mut project = row().flex_wrap().gap(px(5.));
        let roots =
            std::iter::once(&draft.root).chain(self.roots.iter().filter(|p| **p != draft.root));
        for (i, root) in roots.enumerate() {
            let active = root == &draft.root;
            project = project.child(
                self.host_button(
                    ("host-root", i),
                    Action::Bind(root.clone()),
                    cut(&name(root), 22),
                    if active { GOLD } else { SUB },
                    cx,
                )
                .when(active, |d| d.child(icon("check", GOLD, 13.))),
            );
        }
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("folder", BLUE, 16.))
                    .child(heading("绑定项目或 Worktree")),
            )
            .child(project)
            .child(words(draft.root.display().to_string(), SUB))
            .child(label("运行环境", SUB, 12.))
            .child(kinds);
        let mut fields = vec![Edit::Name, Edit::Target];
        if draft.kind == Kind::Starsd {
            fields.push(Edit::Session);
        }
        if draft.kind.remote() && !(draft.kind == Kind::Starsd && numeric(&draft.session)) {
            fields.push(Edit::Directory);
        }
        for (i, field) in fields.into_iter().enumerate() {
            let (title, value, hint) = field_spec(draft, field);
            panel = panel.child(
                self.button(("host-field", i), Act::Hosts(Action::Edit(field)), cx)
                    .h(px(40.))
                    .bg(rgb(CODE))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(label(title, SUB, 12.).w(px(94.)))
                    .child(
                        mono(
                            if value.is_empty() {
                                hint.ui_text().to_string()
                            } else {
                                value.to_owned()
                            },
                            if value.is_empty() { MUTED } else { MAIN },
                            12.,
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .child(icon("right", MUTED, 13.)),
            );
        }
        if draft.kind == Kind::Cloud {
            panel=panel.child(words(
                r#"示例  ["/opt/tools/sandbox", "--project", "{root}", "--cli", "{agent}"]"#,BLUE))
                .child(words("启动器应安装在项目外。程序内容变化后需要重新添加目标。登录信息请交给服务商的原生登录流程。",SUB));
        }
        if draft.kind == Kind::Docker {
            panel = panel.child(
                row()
                    .gap(px(8.))
                    .child(
                        self.host_button(
                            "host-network",
                            Action::Network,
                            if draft.network {
                                "允许联网"
                            } else {
                                "禁用网络"
                            },
                            if draft.network { GOLD } else { GREEN },
                            cx,
                        )
                        .child(icon(
                            "shield",
                            if draft.network { GOLD } else { GREEN },
                            14.,
                        )),
                    )
                    .child(words("仅此容器，点击切换", MUTED)),
            );
        }
        panel = panel.child(words(info(draft.kind, draft.network), SUB));
        col()
            .gap(px(14.))
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(9.))
                    .child(heading("添加运行目标"))
                    .child(grow())
                    .child(self.host_button("host-cancel", Action::Close, "取消", SUB, cx)),
            )
            .child(panel)
            .child(
                row()
                    .gap(px(9.))
                    .child(words("保存后仍需手动连接。", MUTED).flex_1())
                    .child(self.host_main("host-save", Action::Save, "保存目标", cx)),
            )
    }
    fn host_detail(&self, config: Option<&Config>, cx: &Cx) -> Div {
        let id = config.map(|c| c.id);
        let title = config.map_or_else(|| "本机终端".ui_text(), |c| c.name.clone().into());
        let active = self.host_active(id);
        let (status, tone) = self.host_status(id);
        let mut view = col().flex_shrink_0().gap(px(14.)).min_w_0().child(
            row()
                .gap(px(9.))
                .child(icon(
                    if id.is_none() { "cpu" } else { "hosts" },
                    config.map_or(GOLD, |c| ink(c.kind)),
                    20.,
                ))
                .child(
                    label(title, MAIN, 18.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
                .child(tag(config.map_or("Local", |c| c.kind.title())))
                .child(grow())
                .child(dot(tone))
                .child(label(status, tone, 12.))
                .child(self.glyph("host-refresh", "reload", Act::Hosts(Action::Refresh), cx)),
        );
        if let Some(cfg) = config {
            let mut details = card()
                .child(label("绑定工作目录", MUTED, 11.))
                .child(words(cfg.root.display().to_string(), MAIN))
                .child(label("目标", MUTED, 11.))
                .child(words(cfg.target.clone(), MAIN));
            if !cfg.directory.is_empty() {
                details = details.child(words(
                    format!("{}  {}", "远端目录".ui_text(), cfg.directory),
                    SUB,
                ));
            }
            if cfg.kind == Kind::Starsd {
                details = details.child(words(
                    format!("{}  {}", "远端会话".ui_text(), cfg.session),
                    BLUE,
                ));
            }
            let mut actions = row().gap(px(6.)).flex_wrap();
            if cfg.kind != Kind::Cloud {
                let on = self.hosts.watching.contains(&cfg.id);
                actions = actions.child(self.host_button(
                    "host-watch",
                    Action::Watch(cfg.id),
                    if on { "停止采样" } else { "监测资源" },
                    BLUE,
                    cx,
                ));
            }
            actions = actions
                .child(self.host_button(
                    "host-copy",
                    Action::Duplicate(cfg.id),
                    "复制为新目标",
                    SUB,
                    cx,
                ))
                .child(grow())
                .child(self.host_button("host-remove", Action::Remove(cfg.id), "移除", RED, cx));
            details = details.child(actions);
            if let Some(e) = self.hosts.failures.get(&cfg.id) {
                details = details.child(words(e.clone(), GOLD));
            } else if self.hosts.watching.contains(&cfg.id) {
                details = details.child(self.host_metrics(Some(cfg.id)));
            }
            view = view.child(details);
            let reconnect = cfg.kind == Kind::Starsd && numeric(&cfg.session);
            let mut start = card()
                .child(heading(if reconnect {
                    "恢复远端会话"
                } else {
                    "在此环境启动"
                }))
                .child(words(info(cfg.kind, cfg.network), SUB));
            if reconnect {
                start = start.child(self.host_main(
                    "starsd-resume",
                    Action::Launch(cfg.id, "shell"),
                    "连接指定会话",
                    cx,
                ));
            } else {
                let mut options = row().flex_wrap().gap(px(7.));
                for (idx, p) in PRESETS.iter().enumerate() {
                    options = options.child(
                        self.button(
                            ("host-agent", idx),
                            Act::Hosts(Action::Launch(cfg.id, p.id)),
                            cx,
                        )
                        .bg(rgb(RAISED))
                        .h(px(34.))
                        .child(icon(p.id, p.color, 15.))
                        .child(label(p.name, MAIN, 12.)),
                    );
                }
                start = start.child(options).child(words(
                    "程序需已安装在目标环境中。连接时不会自动发送提示词或本机账号凭据。",
                    MUTED,
                ));
            }
            view = view.child(start);
        } else {
            let mut local = card()
                .child(heading("本机资源"))
                .child(self.host_metrics(None));
            if let Some(root) = self.root() {
                local = local.child(words(root.display().to_string(), SUB)).child(
                    self.button("host-local", Act::New, cx)
                        .bg(rgb(RAISED))
                        .child(icon("terminal", GOLD, 14.))
                        .child(label("本机启动器", GOLD, 12.)),
                );
            } else {
                local = local.child(
                    self.button("host-local-open", Act::Open, cx)
                        .bg(rgb(RAISED))
                        .child(icon("folder", GOLD, 14.))
                        .child(label("打开本地项目", GOLD, 12.)),
                );
            }
            view=view.child(local)
                .child(card().child(heading("在其他环境工作"))
                    .child(words("用 SSH 登录开发机，连接可持续运行的 starsd 会话，或将工作树带入临时 Docker 容器和自定义云沙箱。",SUB))
                    .child(words("每个运行目标只绑定一个项目或工作树。默认启动和自动化保持本机运行。",MUTED)));
        }
        let mut sessions = card().child(
            row()
                .gap(px(8.))
                .child(heading("活动终端"))
                .child(tag(active.len().to_string())),
        );
        if active.is_empty() {
            sessions = sessions.child(words("暂无活动终端", MUTED));
        }
        for s in active {
            let p = preset(&s.agent);
            sessions = sessions.child(
                self.button(("host-session", s.id as usize), Act::Session(s.id), cx)
                    .h(px(35.))
                    .child(icon(p.id, p.color, 16.))
                    .child(label(p.name, MAIN, 12.))
                    .child(label(name(&s.root), SUB, 12.).truncate())
                    .child(grow())
                    .child(tag(format!("#{}", s.id)))
                    .child(icon("right", MUTED, 13.)),
            );
        }
        view.child(sessions)
    }
    fn host_confirm(&self, cfg: &Config, change: Pending, cx: &Cx) -> Stateful<Div> {
        let (title, action, hint) = match change {
            Pending::Launch(_, agent) => (
                if cfg.kind == Kind::Starsd && numeric(&cfg.session) {
                    "连接已有会话".ui_text().to_string()
                } else {
                    format!("{} {}", "启动".ui_text(), preset(agent).name)
                },
                "确认连接",
                info(cfg.kind, cfg.network),
            ),
            Pending::Watch(_) => (
                "监测资源".ui_text().to_string(),
                "开始采样",
                if cfg.kind == Kind::Docker {
                    "每 15 秒向本机 Docker 查询该目标在本次运行中创建的容器资源。停止采样或退出 Stars 即结束。"
                } else {
                    "将每 15 秒建立只读 SSH 连接，读取 Linux 的 CPU 与内存计数。仅使用已受信任的主机和非交互式登录。采样设置不会跨重启保留。"
                },
            ),
            Pending::Remove(_) => (
                "移除目标".ui_text().to_string(),
                "移除",
                "不更改项目和远端资源。原先绑定的终端记录会保留，无法再从旧记录重连。",
            ),
        };
        let mut body = col()
            .gap(px(8.))
            .child(heading(format!(
                "{} · {}",
                cfg.kind.title().ui_text(),
                cfg.name
            )))
            .child(words(cfg.root.display().to_string(), SUB))
            .child(words(cfg.target.clone(), MAIN));
        if !cfg.directory.is_empty() {
            body = body.child(words(cfg.directory.clone(), SUB));
        }
        if cfg.kind == Kind::Starsd {
            body = body.child(words(
                format!("{}  {}", "会话".ui_text(), cfg.session),
                BLUE,
            ));
        }
        div()
            .id("host-confirm-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x030509bf))
            .flex()
            .items_center()
            .justify_center()
            .child(
                card()
                    .w(px(470.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.9))
                    .gap(px(16.))
                    .child(label(title, MAIN, 16.).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .id("host-confirm-body")
                            .overflow_y_scroll()
                            .max_h(px(256.))
                            .child(body),
                    )
                    .child(words(hint, GOLD))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(grow())
                            .child(self.host_button("host-back", Action::Cancel, "取消", SUB, cx))
                            .child(self.host_main("host-confirm", Action::Confirm, action, cx)),
                    ),
            )
    }
    fn host_metrics(&self, id: Option<i64>) -> Div {
        let samples = self.hosts.samples.get(&id.unwrap_or_default());
        let series: Vec<(f32, f64)> = if id.is_none() {
            self.health.clone()
        } else {
            samples
                .into_iter()
                .flatten()
                .map(|s| (s.cpu, s.memory_gb))
                .collect()
        };
        if self.hosts.failures.contains_key(&id.unwrap_or_default()) || series.is_empty() {
            return row()
                .h(px(30.))
                .child(mono("CPU  —      MEM  —", MUTED, 11.));
        }
        let (cpu, mem) = series[series.len() - 1];
        let graph = canvas(
            |_, _, _| (),
            move |area, _, window, _| {
                if series.len() < 2 {
                    return;
                }
                let mut path = PathBuilder::stroke(px(1.5));
                for (i, (cpu, _)) in series.iter().enumerate() {
                    let p = point(
                        area.left() + area.size.width * (i as f32 / (series.len() - 1) as f32),
                        area.bottom() - area.size.height * (cpu / 100.).clamp(0.03, 0.97),
                    );
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(GREEN))
                }
            },
        )
        .h(px(30.))
        .flex_1();
        let stamp = samples
            .and_then(|s| s.last())
            .and_then(|s| chrono::DateTime::from_timestamp(s.time, 0))
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
            });
        row()
            .gap(px(11.))
            .child(mono(format!("CPU {cpu:.1}%"), MAIN, 12.))
            .child(mono(format!("MEM {mem:.1} GB"), SUB, 11.))
            .child(graph)
            .when_some(stamp, |d, t| d.child(mono(t, MUTED, 10.)))
    }
    pub(super) fn fleet_strip(&self, cx: &Cx) -> Div {
        let mut strip = row()
            .id("fleet-scroll")
            .overflow_x_scroll()
            .gap(px(12.))
            .w_full();
        for cfg in std::iter::once(None).chain(self.hosts.fleet.configs.iter().map(Some)) {
            let id = cfg.map(|c| c.id);
            let (status, tone) = self.host_status(id);
            let title = cfg.map_or(
                match std::env::consts::OS {
                    "macos" => "Local Mac",
                    "windows" => "Local Windows",
                    _ => "Local Linux",
                },
                |c| &c.name,
            );
            let active = self.host_active(id);
            let roots: HashSet<_> = active.iter().map(|s| &s.root).collect();
            let header = row()
                .gap(px(7.))
                .child(icon(
                    if cfg.is_none() { "cpu" } else { "hosts" },
                    cfg.map_or(GOLD, |c| ink(c.kind)),
                    15.,
                ))
                .child(heading(title.to_owned()))
                .child(grow())
                .child(dot(tone))
                .child(label(status, tone, 11.));
            strip = strip.child(
                self.button(
                    ("fleet-target", id.unwrap_or_default() as usize),
                    Act::Hosts(Action::Select(id)),
                    cx,
                )
                .w(px(315.))
                .h(px(119.))
                .rounded(px(10.))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(BORDER))
                .p(px(13.))
                .child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(10.))
                        .child(header)
                        .child(self.host_metrics(id))
                        .child(
                            row()
                                .gap(px(6.))
                                .child(tag(cfg.map_or("Local", |c| c.kind.title()).to_owned()))
                                .child(grow())
                                .child(label(
                                    format!("{} 工作目录  ·  {} 会话", roots.len(), active.len()),
                                    SUB,
                                    11.,
                                ))
                                .child(icon("right", MUTED, 12.)),
                        ),
                ),
            );
        }
        col()
            .gap(px(10.))
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("hosts", BLUE, 16.))
                    .child(heading("主机舰队"))
                    .child(label("Constellation Fleet", MUTED, 12.))
                    .child(grow())
                    .child(self.host_button(
                        "fleet-open",
                        Action::Select(None),
                        "管理运行目标",
                        BLUE,
                        cx,
                    )),
            )
            .child(strip)
    }
}
