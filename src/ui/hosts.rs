//! Native fleet. Saving and searching never connect to a host. Only the
//! explicit confirmation action can open a transport or start sampling.
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::hosts::{Config, Draft, Event, Fleet, Kind, Request, Sample};

mod art;
mod commands;
mod detail;
mod editor;
mod input;
mod metrics;
mod picker;

#[cfg(test)]
mod tests;
#[derive(Default)]
pub(super) struct State {
    fleet: Fleet,
    selected: Option<i64>,
    draft: Option<Draft>,
    input: input::HostInput,
    invalid: Option<(Edit, &'static str)>,
    picker: Option<picker::ProjectPicker>,
    form_scroll: ScrollHandle,
    pending: Option<Pending>,
    watching: HashSet<i64>,
    samples: HashMap<i64, Vec<Sample>>,
    failures: HashMap<i64, String>,
    notice: Option<(String, u32)>,
}

impl State {
    pub(super) fn overlay_open(&self) -> bool {
        self.pending.is_some() || self.picker.is_some()
    }

    pub(super) fn count(&self) -> usize {
        self.fleet.configs.len()
    }

    pub(super) fn name(&self, session: i64) -> Option<SharedString> {
        self.fleet.sessions.get(&session).map(|id| {
            id.and_then(|id| self.get(id))
                .map_or_else(|| "已移除目标".ui_text(), |cfg| cfg.name.clone().into())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    deck_card().flex_shrink_0().gap(px(12.))
}

fn heading(s: impl UiText) -> Div {
    deck_title(s).min_w_0().whitespace_normal()
}

fn endpoint(cfg: &Config) -> String {
    match cfg.kind {
        Kind::Cloud => serde_json::from_str::<Vec<String>>(&cfg.target)
            .ok()
            .and_then(|a| a.into_iter().next())
            .unwrap_or_else(|| "自定义启动器".ui_text().to_string()),
        _ => cfg.target.clone(),
    }
}

fn reconnect(kind: Kind, session: &str) -> bool {
    let session = session.trim();
    kind == Kind::Starsd && !session.is_empty() && session.bytes().all(|b| b.is_ascii_digit())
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
                        c.kind.title().ui_text(),
                        c.name,
                        endpoint(c),
                        name(&c.root)
                    ),
                    Act::Hosts(Action::Select(Some(c.id))),
                )
            })
            .collect()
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
            .child(label(text, color, Role::Body))
    }

    fn host_main(
        &self,
        id: &'static str,
        a: Action,
        title: &'static str,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.plain_button(id, Act::Hosts(a), cx)
            .px(px(10.))
            .bg(rgb(NAV_ACCENT))
            .hover(|s| s.opacity(0.88))
            .active(|s| s.opacity(0.76))
            .child(label(title, CODE, Role::Emphasis))
    }

    fn host_active(&self, id: Option<i64>) -> impl Iterator<Item = &Session> {
        self.library
            .items
            .iter()
            .filter(move |s| s.pid.is_some() && self.hosts.belongs(s.id, id))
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
            if self.host_active(Some(id)).next().is_some() {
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
        let status = config.map_or_else(
            || status.ui_text(),
            |c| format!("{} · {}", c.kind.title().ui_text(), status.ui_text()).into(),
        );
        let button = self.plain_button(
            ("host-pick", id.unwrap_or(0) as usize),
            Act::Hosts(Action::Select(id)),
            cx,
        );
        layout::Sidebar::interactive(button, current)
            .h((Role::Body.line_height() + Role::Caption.line_height() + px(21.)).max(px(60.)))
            .w_full()
            .px(px(12.))
            .gap(px(9.))
            .rounded(px(9.))
            .child(match config {
                Some(cfg) => art::kind_icon(cfg.kind, current, 20.).into_any_element(),
                None => icon("cpu", NAV_ACCENT, 20.).into_any_element(),
            })
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(5.))
                    .child(label(title, MAIN, Role::Emphasis).truncate())
                    .child(row().gap(px(5.)).child(dot(tone)).child(fitted_label(
                        status,
                        SUB,
                        Role::Caption,
                    ))),
            )
    }

    fn hosts_nav(&self, width: f32, cx: &Cx) -> Div {
        let state = &self.hosts;
        let mut nav = col()
            .w(px(width))
            .flex_shrink_0()
            .bg(self.background_options().surface(SIDE))
            .h_full()
            .p(px(12.))
            .gap(px(10.))
            .border_r_1()
            .border_color(rgb(BORDER));
        nav = nav.child(
            row()
                .h(px(35.))
                .gap(px(8.))
                .child(icon("hosts", NAV_ACCENT, 17.))
                .child(fitted_label(
                    if Role::Body.size() > px(15.) {
                        "主机"
                    } else {
                        "主机舰队"
                    },
                    MAIN,
                    Role::Heading,
                ))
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
        let active = state.draft.is_some();
        let add = self
            .plain_button("host-new", Act::Hosts(Action::New), cx)
            .debug_selector(|| "host-new".into())
            .h(px(38.))
            .border_1()
            .border_color(rgb(if active { NAV_ACCENT } else { LINE }))
            .child(icon("plus", NAV_ACCENT, 16.))
            .child(fitted_label("添加目标", NAV_ACCENT, Role::Emphasis));
        nav.child(list)
            .child(layout::Sidebar::interactive(add, active))
    }

    pub(super) fn hosts_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let state = &self.hosts;
        let nav_width = (width * 0.29).clamp(176., 272.).round();
        let available = width - nav_width;
        let padding = if available < 620. { 16. } else { 26. };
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
            .p(px(if state.draft.is_some() { padding } else { 20. }));
        if let Some(draft) = &state.draft {
            content = content
                .track_scroll(&state.form_scroll)
                .items_center()
                .child(self.host_editor(draft, (available - padding * 2.).min(1000.), cx));
        } else {
            if let Some((message, tone)) = &state.notice {
                content = content.child(
                    row()
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(SURFACE))
                        .gap(px(8.))
                        .child(icon("info", *tone, 15.))
                        .child(deck_text(message.clone(), *tone).flex_1())
                        .child(self.glyph("host-dismiss", "x", Act::Hosts(Action::Dismiss), cx)),
                );
            }
            let cfg = state.selected.and_then(|id| state.get(id));
            content = content.child(self.host_detail(cfg, cx));
        }
        let mut root = row()
            .relative()
            .size_full()
            .child(self.hosts_nav(nav_width, cx))
            .child(content);
        if let (Some(menu), Some(draft)) = (&state.picker, &state.draft) {
            root = root.child(self.host_project_menu(menu, draft, cx));
        }
        if let Some(change) = state.pending
            && let Some(cfg) = state.get(change.id())
        {
            root = root.child(self.host_confirm(cfg, change, cx));
        }
        root.into_any_element()
    }
}
