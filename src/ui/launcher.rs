//! Agent availability, quick-jump matching and the launch screen.
use super::*;
use crate::agents::Discovery;
use crate::extensions::{Content, themes::NAV_ACCENT};
use crate::hosts::Kind;
use crate::ui::extensions::{Action as Extension, Page as ExtensionPage};
use crate::ui::settings::shortcuts::Binding;

#[derive(Default)]
pub(super) struct State {
    pub(super) loading_project: bool,
    pub(super) available: Vec<&'static str>,
    pub(super) launchers: HashMap<String, PathBuf>,
    pub(super) discovery: Discovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProgramStatus {
    Ready,
    InvalidPath,
    DesktopOnly,
    Missing,
}

impl ProgramStatus {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Ready => "已检测到",
            Self::InvalidPath => "路径无效",
            Self::DesktopOnly => "仅桌面版",
            Self::Missing => "未检测到",
        }
    }

    pub(super) fn color(self) -> u32 {
        match self {
            Self::Ready => GREEN,
            Self::InvalidPath => RED,
            Self::DesktopOnly => GOLD,
            Self::Missing => MUTED,
        }
    }

    pub(super) fn description(self, manual: bool) -> &'static str {
        match self {
            Self::Ready if manual => "使用指定的可执行程序。重置后恢复自动查找。",
            Self::Ready => "自动查找本机程序。手动指定的路径优先生效。",
            Self::InvalidPath if manual => "指定路径不可用，请重新选择程序或重置路径。",
            Self::InvalidPath => "STARS_BIN_* 环境变量指定的路径无效。请检查变量或手动选择程序。",
            Self::DesktopOnly => {
                "已检测到桌面应用。请单独安装 CLI 后重新检测，或选择已安装的 CLI 程序。"
            }
            Self::Missing => "未找到 CLI。安装后重新检测，或选择本机已安装的程序。",
        }
    }
}

impl State {
    pub(super) fn status(&self, id: &'static str) -> ProgramStatus {
        if self.available.contains(&id) {
            ProgramStatus::Ready
        } else if self.launchers.contains_key(id) || self.discovery.invalid_env.contains(&id) {
            ProgramStatus::InvalidPath
        } else if self.discovery.desktop_only.contains(&id) {
            ProgramStatus::DesktopOnly
        } else {
            ProgramStatus::Missing
        }
    }

    fn path(&self, id: &str) -> Option<&Path> {
        self.launchers
            .get(id)
            .or_else(|| self.discovery.resolved.get(id))
            .map(PathBuf::as_path)
    }

    pub(super) fn qoder_choice(&self, id: &'static str) -> Option<&'static str> {
        if id != "qoder" || self.status(id) != ProgramStatus::Ready {
            return None;
        }
        let editions = &self.discovery.qoder;
        if editions.custom {
            Some("指定路径")
        } else if editions.global.is_some() {
            Some("国际版")
        } else if editions.cn.is_some() {
            Some("国内版")
        } else {
            None
        }
    }

    pub(super) fn qoder_editions(&self) -> [(&'static str, ProgramStatus, Option<&Path>); 2] {
        let editions = &self.discovery.qoder;
        [
            (
                "国际版",
                editions.global.as_deref(),
                editions.global_desktop,
            ),
            ("国内版", editions.cn.as_deref(), editions.cn_desktop),
        ]
        .map(|(title, path, desktop)| {
            let status = if path.is_some() {
                ProgramStatus::Ready
            } else if desktop {
                ProgramStatus::DesktopOnly
            } else {
                ProgramStatus::Missing
            };
            (title, status, path)
        })
    }

    pub(super) fn program_hint(&self, id: &'static str) -> SharedString {
        if let Some(edition) = self.qoder_choice(id)
            && let Some(path) = self.path(id)
        {
            return format!("{} · {}", edition.ui_text(), path.display()).into();
        }
        match (self.status(id), self.path(id)) {
            (ProgramStatus::Ready, Some(path)) => path.to_string_lossy().into_owned().into(),
            (status, _) => status
                .description(self.launchers.contains_key(id))
                .ui_text(),
        }
    }

    pub(super) fn program_location(&self, agent: Preset) -> AnyElement {
        let Some(path) = self.path(agent.id) else {
            let location = if self.discovery.invalid_env.contains(&agent.id) {
                crate::agents::bin_var(agent.id)
            } else {
                agent.commands().join(" / ")
            };
            return label(location, MUTED, Role::Code)
                .truncate()
                .into_any_element();
        };
        // Keep the executable name visible when the parent directory is long.
        let full = path.to_string_lossy();
        let file = name(path);
        let directory = full.strip_suffix(&file).unwrap_or_default().to_owned();
        row()
            .id(SharedString::from(format!("program-location-{}", agent.id)))
            .debug_selector(move || format!("program-location-{}", agent.id))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .tooltip(layout::hint(full.into_owned().into(), None))
            .child(label(directory, MUTED, Role::Code).min_w_0().truncate())
            .child(
                label(file, SUB, Role::Code)
                    .debug_selector(move || format!("program-file-{}", agent.id))
                    .max_w_full()
                    .flex_none()
                    .truncate(),
            )
            .into_any_element()
    }
}

// A remote environment may have no scan yet. That is different from a
// successful scan that found no usable commands.
#[derive(Clone, Copy)]
enum Inventory<'a> {
    Local(&'a State),
    Detected(&'a [&'static str]),
    Unknown(&'static str),
}

impl Inventory<'_> {
    fn summary(self) -> SharedString {
        let n = match self {
            Self::Local(state) => state.available.iter().filter(|&&id| id != "shell").count(),
            Self::Detected(found) => found.len(),
            Self::Unknown(reason) => return reason.ui_text(),
        };
        tr!("已检测到 {0} / {1}", n, AGENTS.len()).into()
    }

    fn status(self, id: &'static str) -> Option<ProgramStatus> {
        match self {
            Self::Local(state) => Some(state.status(id)),
            Self::Detected(found) if found.contains(&id) => Some(ProgramStatus::Ready),
            Self::Detected(_) => Some(ProgramStatus::Missing),
            Self::Unknown(_) => None,
        }
    }
}

pub(super) const FILTERS: [&str; 6] = ["全部", "运行环境", "项目", "会话", "助手", "命令"];
fn score(name: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let value = name.to_lowercase();
    if let Some(pos) = value.find(query) {
        return Some(pos.min(99));
    }
    let mut rest = value.as_str();
    let mut cost = 100;
    for c in query.chars().filter(|c| !c.is_whitespace()) {
        let offset = rest.find(c)?;
        cost += offset;
        rest = &rest[offset + c.len_utf8()..];
    }
    Some(cost)
}

impl Workspace {
    pub(super) fn results(&self) -> Vec<(String, Act)> {
        let mut commands: Vec<(&'static str, Act)> = vec![
            ("打开项目", Act::Open),
            ("设置", settings::open()),
            ("新建会话", Act::New),
            ("用量与监控", Act::Dashboard),
            (
                if self.deck == Some(Deck::ProjectAgent) {
                    "返回项目"
                } else {
                    "项目主页"
                },
                Act::Deck(Some(Deck::ProjectHome)),
            ),
            ("助手", Act::Bots(bots::Action::Home)),
            ("运行环境", Act::Deck(Some(Deck::Hosts))),
            (
                "移动端连接",
                Act::Settings(settings::Action::Open(settings::Page::Remote)),
            ),
            (
                "管理扩展",
                Act::Extensions(Extension::Open(ExtensionPage::Installed)),
            ),
            (
                "插件市场",
                Act::Extensions(Extension::Open(ExtensionPage::Market)),
            ),
            ("左右分屏", Act::Pane(panes::Action::Split(false))),
            ("上下分屏", Act::Pane(panes::Action::Split(true))),
            ("独立窗口", Act::Pane(panes::Action::Detach)),
            (
                "账号与配额",
                Act::Settings(settings::Action::Open(settings::Page::Accounts)),
            ),
            ("浏览器", Act::Tab(InspectorTab::Browser)),
            ("提示词历史", Act::Tab(InspectorTab::Prompts)),
            ("文件", Act::Tab(InspectorTab::Files)),
            ("变更", Act::Tab(InspectorTab::Diff)),
        ];
        if self.deck == Some(Deck::ProjectAgent) {
            commands.retain(|(_, act)| !matches!(act, Act::Pane(_)));
            if self.project_live_session().is_some() {
                commands.push(("终端 ↔ 对话", Act::Chat(chat::Action::Toggle)));
            }
        } else if self.library.active().is_some() {
            commands.extend([
                ("终端 ↔ 对话", Act::Chat(chat::Action::Toggle)),
                ("会话交接", Act::Modal(Dialog::Branch("handoff"))),
                ("发起跨 Agent 审查", Act::Modal(Dialog::Branch("review"))),
                ("新建分支会话", Act::Modal(Dialog::Branch("fork"))),
            ]);
        }
        let mut entries = Vec::new();
        let local = "本机".ui_text();
        for s in self.library.items.iter().filter(|s| !s.bot_managed()) {
            entries.push((
                format!(
                    "{}  ·  {}  ·  {}  #{}",
                    self.hosts.name(s.id).unwrap_or_else(|| local.clone()),
                    name(&s.root),
                    preset(&s.agent).name,
                    s.id
                ),
                Act::Session(s.id),
            ));
        }
        let target = self.launch_target();
        for p in programs().filter(|p| target.is_some() || self.launcher.available.contains(&p.id))
        {
            entries.push((tr!("启动 {0}", p.name), Self::launch_on(target, p.id)));
        }
        for root in &self.roots {
            entries.push((tr!("打开 {0}", name(root)), Act::Inspect(root.clone())));
        }
        entries.extend(self.host_results());
        entries.extend(self.bots.jump_bots());
        for item in self.extensions.settings.installed.values() {
            let package = &item.package;
            if item.enabled && matches!(package.content, Content::Adapter { .. }) {
                entries.push((
                    tr!("运行扩展工具 · {0}  ·  {1}", package.name, package.id),
                    Act::Extensions(Extension::Run(package.id.clone())),
                ));
            }
        }
        let query = if matches!(self.dialog.active, Some(Dialog::Quick)) {
            &self.dialog.query
        } else {
            &self.dialog.form.text
        }
        .trim()
        .to_lowercase();
        let filter = if query.starts_with('@') {
            4
        } else {
            self.dialog.jump_filter
        };
        let q = query.trim_start_matches('@').trim();
        if !q.is_empty()
            && matches!(filter, 0 | 2)
            && let Some(p) = &self.project
        {
            entries.extend(
                p.files
                    .iter()
                    .filter(|f| score(f, q).is_some())
                    .take(40)
                    .map(|f| (f.clone(), Act::File(f.clone(), false))),
            );
        }
        // Keep technical commands like Diff and Browser searchable after
        // translation. Never use project or session names as language keys.
        let mut hits = commands
            .into_iter()
            .map(|(title, action)| (title.ui_text().to_string(), action, Some(title)))
            .chain(
                entries
                    .into_iter()
                    .map(|(text, action)| (text, action, None)),
            )
            .filter_map(|(text, act, command)| {
                let group = match &act {
                    Act::Hosts(hosts::Action::Launch(..)) => 5,
                    Act::Hosts(_) => 1,
                    Act::Inspect(_) | Act::File(..) => 2,
                    Act::Session(_) => 3,
                    Act::Bots(bots::Action::Detail(_)) => 4,
                    _ => 5,
                };
                if filter != 0 && filter != group {
                    return None;
                }
                let mut rank = score(&text, q).or_else(|| {
                    let alias = crate::extensions::locale::english(command?)?;
                    score(alias, q)
                });
                if let Act::Start(id) | Act::Hosts(hosts::Action::Launch(_, id)) = &act {
                    rank = rank
                        .into_iter()
                        .chain(preset(id).commands().iter().filter_map(|cmd| score(cmd, q)))
                        .min();
                }
                Some((rank?, text, act))
            })
            .collect::<Vec<_>>();
        hits.sort_by_key(|(s, _, _)| *s);
        hits.into_iter().map(|(_, text, act)| (text, act)).collect()
    }
    pub(super) fn launch_target(&self) -> Option<i64> {
        let Some(project) = self.project.as_ref() else {
            return self.hosts.unbound_launcher.flatten();
        };
        let root = &project.root;
        if let Some(target) = self.hosts.launcher.get(root) {
            return *target;
        }
        self.bots.project_bot(root)?.host
    }

    pub(super) fn launch_on(target: Option<i64>, agent: &'static str) -> Act {
        target.map_or(Act::Start(agent), |id| {
            Act::Hosts(hosts::Action::Launch(id, agent))
        })
    }

    pub(super) fn launch_target_label(&self, target: Option<i64>) -> SharedString {
        match target {
            None => "本机".ui_text(),
            Some(id) => self
                .hosts
                .get(id)
                .map_or_else(|| "已移除环境".ui_text(), |cfg| cfg.name.clone().into()),
        }
    }

    pub(super) fn launch_host_choices(&self) -> Vec<dropdown::Choice> {
        let selected = self.launch_target();
        let row = |id, label| {
            dropdown::Choice::new(
                label,
                selected == id,
                Act::Hosts(hosts::Action::SelectLauncher(id)),
            )
        };
        std::iter::once(row(None, "本机".ui_text().to_string()))
            .chain(
                self.hosts
                    .configs()
                    .iter()
                    .map(|cfg| row(Some(cfg.id), cfg.name.clone())),
            )
            .collect()
    }

    pub(super) fn launch_account_choices(&self) -> Vec<dropdown::Choice> {
        self.profiles
            .iter()
            .map(|profile| {
                dropdown::Choice::new(
                    self.profile_label(profile.id),
                    profile.id == self.profile,
                    Act::Account(profile.id),
                )
            })
            .collect()
    }

    fn launch_inventory(&self, target: Option<i64>) -> Inventory<'_> {
        let Some(id) = target else {
            return Inventory::Local(&self.launcher);
        };
        let Some(cfg) = self.hosts.get(id) else {
            return Inventory::Unknown("已移除环境");
        };
        if cfg.kind == Kind::Cloud {
            Inventory::Unknown("不支持检测")
        } else if self.hosts.scanning.contains(&id) {
            Inventory::Unknown("正在检测")
        } else if let Some(found) = self.hosts.detected.get(&id) {
            Inventory::Detected(found)
        } else {
            Inventory::Unknown("尚未检测")
        }
    }

    fn launch_controls(
        &self,
        target: Option<i64>,
        inventory: Inventory<'_>,
        width: f32,
        cx: &Cx,
    ) -> Div {
        let host = self.launch_target_label(target);
        let local = target.is_none();
        let compact = px(width) < Role::Body.width_for(30) + px(165.);
        let configure = target.map_or(Act::Modal(Dialog::Programs), |id| {
            Act::Hosts(hosts::Action::Select(Some(id)))
        });
        let scan = match target {
            None => Some(Act::Detect),
            Some(id)
                if self
                    .hosts
                    .get(id)
                    .is_some_and(|cfg| cfg.kind != Kind::Cloud) =>
            {
                Some(Act::Hosts(hosts::Action::Detect(id)))
            }
            _ => None,
        };
        row()
            .w_full()
            .mb(px(7.))
            .gap(px(6.))
            .child(
                self.dropdown_button("launch-host", dropdown::Kind::LaunchHost, cx)
                    .debug_selector(|| "launch-host".into())
                    .max_w(relative(0.42))
                    .min_w_0()
                    .flex_shrink()
                    .gap(px(6.))
                    .child(icon("hosts", BLUE, 14.))
                    .child(
                        label(host.clone(), MAIN, Role::Body)
                            .debug_selector(|| "launch-host-name".into())
                            .min_w_0()
                            .truncate(),
                    )
                    .child(icon("down", SUB, 12.))
                    .tooltip(layout::hint(host, None)),
            )
            .when(local, |d| {
                let profile = self.profile_label(self.profile);
                d.child(
                    self.dropdown_button("profile-launch", dropdown::Kind::LaunchAccount, cx)
                        .debug_selector(|| "profile-launch".into())
                        .min_w_0()
                        .flex_shrink()
                        .gap(px(6.))
                        .child(icon("profile", GOLD, 14.))
                        .child(
                            label(cut(&profile, 13), MAIN, Role::Body)
                                .min_w_0()
                                .truncate(),
                        )
                        .child(icon("down", SUB, 12.))
                        .tooltip(layout::hint(profile.into(), None)),
                )
            })
            .when(!local && !compact, |d| {
                d.child(
                    label("使用远端登录", SUB, Role::Caption)
                        .min_w_0()
                        .truncate(),
                )
            })
            .child(grow())
            .when(
                !local || px(width) > Role::Body.width_for(24) + px(162.),
                |d| {
                    d.child(
                        label(inventory.summary(), MUTED, Role::Caption)
                            .debug_selector(|| "launch-summary".into())
                            .min_w_0()
                            .truncate(),
                    )
                },
            )
            .child(
                if compact {
                    self.glyph("launch-paths", "settings", configure, cx)
                        .tooltip(layout::hint("配置".ui_text(), None))
                } else {
                    self.button("launch-paths", configure, cx).child(label(
                        "配置",
                        BLUE,
                        Role::Body,
                    ))
                }
                .debug_selector(|| "launch-config".into()),
            )
            .when_some(scan, |d, action| {
                d.child(
                    self.glyph("detect", "reload", action, cx)
                        .debug_selector(|| "launch-detect".into())
                        .tooltip(layout::hint("检测 Agent".ui_text(), None)),
                )
            })
    }

    pub(super) fn launchpad(&self, width: f32, height: f32, cx: &Cx) -> impl IntoElement {
        let roomy = height >= 850.;
        let wide = width > 510.;
        let w = (width - 48.).clamp(276., 504.);
        let environment = self.environment_visible();
        let mut panel = col()
            .w(px(w))
            .max_w_full()
            .flex_shrink_0()
            .items_center()
            .child(self.layout.logo.orbit(height >= 760.))
            .child(
                label(
                    if environment {
                        "运行环境"
                    } else {
                        "欢迎使用 Stars"
                    },
                    MAIN,
                    Role::Page,
                )
                .mt(px(5.))
                .mb(px(5.)),
            );
        if environment {
            let target = self.launch_target();
            let config = target.and_then(|id| self.hosts.get(id));
            let inventory = self.launch_inventory(target);
            let mapping = self
                .project
                .as_ref()
                .and_then(|p| config?.mappings.get(&p.root));
            let reconnect = config.is_some_and(|cfg| {
                mapping.is_some_and(|(_, session)| hosts::reconnect(cfg.kind, session))
            });
            let unmapped = config.is_some_and(|cfg| cfg.kind.remote() && mapping.is_none());
            if let Some(project) = &self.project {
                panel = panel
                    .child(
                        row()
                            .gap(px(6.))
                            .mt(px(5.))
                            .max_w_full()
                            .child(icon("folder", MUTED, 13.))
                            .child(
                                label(
                                    project.root.to_string_lossy().into_owned(),
                                    MUTED,
                                    Role::Code,
                                )
                                .min_w_0()
                                .truncate(),
                            )
                            .when(unmapped, |d| {
                                d.child(
                                    label("目录未映射", GOLD, Role::Caption)
                                        .debug_selector(|| "launch-unmapped".into())
                                        .truncate(),
                                )
                            }),
                    )
                    .child(
                        self.button("launch-shell", Self::launch_on(target, "shell"), cx)
                            .debug_selector(|| "launch-shell".into())
                            .mt(px(if roomy { 26. } else { 16. }))
                            .px(px(16.))
                            .h(px(46.))
                            .w_full()
                            .bg(Hsla::from(rgb(NAV_ACCENT)).alpha(0.09))
                            .border_1()
                            .border_color(Hsla::from(rgb(NAV_ACCENT)).alpha(0.38))
                            .rounded(px(9.))
                            .gap(px(10.))
                            .child(icon("terminal", NAV_ACCENT, 18.))
                            .child(label(
                                if reconnect {
                                    "连接指定会话"
                                } else {
                                    "快速终端"
                                },
                                NAV_ACCENT,
                                Role::Emphasis,
                            ))
                            .child(grow())
                            .child(label(
                                self.shortcut_label(Binding::Shell),
                                NAV_ACCENT,
                                Role::Key,
                            ))
                            .child(icon("right", NAV_ACCENT, 13.)),
                    );
            } else {
                panel = panel.child(
                    self.primary("open-first", "打开项目", Act::Open, cx)
                        .debug_selector(|| "launch-open-project".into())
                        .mt(px(16.)),
                );
            }
            panel = panel.child(
                self.launch_controls(target, inventory, w, cx)
                    .mt(px(if roomy { 19. } else { 12. })),
            );
            let padding = if wide { 13. } else { 8. };
            let icon_size = if roomy { 20. } else { 17. };
            let gap = 9.;
            // Reserve both borders, two button gaps and the status dot. Keep
            // names in normal flow so the grid can measure them before paint.
            let longest = AGENTS.iter().map(|p| p.name.len()).max().unwrap_or(0);
            let tile = Role::Body.width_for(longest) + px(2. * padding + icon_size + 2. + 14. + 6.);
            let columns = if px(w.min(width) - gap) < tile * 2. {
                1
            } else {
                2
            };
            let mut grid = div()
                .grid()
                .grid_cols(columns)
                .w_full()
                .flex_none()
                .gap_x(px(gap))
                .gap_y(px(8.))
                .mb(px(8.));
            for p in AGENTS {
                let status = inventory.status(p.id);
                let ready = status.is_none_or(|s| s == ProgramStatus::Ready);
                let default = status == Some(ProgramStatus::Ready)
                    && self.settings.prefs.default_agent == p.id;
                let action = if target.is_none() && !ready {
                    Act::Modal(Dialog::Programs)
                } else if self.project.is_none() {
                    Act::Open
                } else if reconnect {
                    Act::Hosts(hosts::Action::Select(target))
                } else {
                    Self::launch_on(target, p.id)
                };
                let hint = status.map_or_else(|| inventory.summary(), |s| s.label().ui_text());
                grid = grid.child(
                    self.button(p.id, action, cx)
                        .debug_selector(move || format!("launch-agent-{}", p.id))
                        .min_w_0()
                        .tooltip(layout::hint(hint, None))
                        .h(px(if roomy { 43. } else { 35. }))
                        .px(px(padding))
                        .rounded(px(8.))
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(if ready { LINE } else { BORDER }))
                        .when(default, |d| d.border_color(rgb(GOLD)))
                        .child(p.icon(icon_size))
                        .child(
                            label(
                                p.name,
                                if ready { MAIN } else { SUB },
                                if default { Role::Emphasis } else { Role::Body },
                            )
                            .debug_selector(move || format!("launch-name-{}", p.id))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden(),
                        )
                        .child(dot(status.map_or(MUTED, ProgramStatus::color))),
                );
            }
            panel = panel.child(grid);
        } else {
            panel = panel
                .child(
                    div()
                        .typography(Role::Body)
                        .text_color(rgb(SUB))
                        .text_center()
                        .mt(px(8.))
                        .child("选择一个本地目录，开始并行使用 CLI Agent".ui_text()),
                )
                .child(
                    self.primary("open-first", "打开项目", Act::Open, cx)
                        .mt(px(24.)),
                )
                .child(label("支持普通目录与 Git 仓库", MUTED, Role::Hint).mt(px(14.)));
        }
        let body = div().id("launchpad").size_full().child(
            col()
                .min_h_full()
                .items_center()
                .justify_center()
                .py(px(15.))
                .child(panel),
        );
        scrollbars::page_viewport(body, cx).size_full()
    }
}

#[cfg(test)]
mod tests;
