//! Agent availability, quick-jump matching and the launch screen.
use super::*;
use crate::extensions::Content;
use crate::ui::extensions::{Action as Extension, Page as ExtensionPage};
use crate::ui::settings::shortcuts::Binding;
#[derive(Default)]
pub(super) struct State {
    pub(super) loading_project: bool,
    pub(super) available: Vec<&'static str>,
    pub(super) launchers: std::collections::HashMap<String, PathBuf>,
}

pub(super) const FILTERS: [&str; 7] = ["全部", "主机", "项目", "会话", "星使", "任务", "命令"];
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
            ("Needs You · 待处理", Act::Bots(bots::Action::Inbox)),
            ("新建会话", Act::New),
            ("Observatory · 观星台", Act::Dashboard),
            ("Constellation · 星阵编排", Act::Deck(Some(Deck::Runs))),
            ("Race · 多 Agent 竞速", Act::Deck(Some(Deck::Race))),
            ("@ Bots · 常驻星使", Act::Deck(Some(Deck::Bots))),
            (
                "任务 · GitHub / Linear / Jira",
                Act::Deck(Some(Deck::Issues)),
            ),
            ("Hosts · 宿主机与云沙箱", Act::Deck(Some(Deck::Hosts))),
            ("Remote · 移动接管", Act::Deck(Some(Deck::Remote))),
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
            ("独立副窗", Act::Pane(panes::Action::Detach)),
            ("账号与配额", Act::Modal(Dialog::Profiles)),
            ("Browser · 网页预览", Act::Tab(InspectorTab::Browser)),
            ("Prompts · 提示词", Act::Tab(InspectorTab::Prompts)),
            ("Files · 浏览文件", Act::Tab(InspectorTab::Files)),
            ("Diff · 查看变更", Act::Tab(InspectorTab::Diff)),
        ];
        if self.project.as_ref().is_some_and(|p| p.is_git) {
            commands.push(("新建 Worktree", Act::Modal(Dialog::Create)));
        }
        if self.library.active().is_some() {
            commands.extend([
                ("终端 ↔ 对话", Act::Chat(chat::Action::Toggle)),
                ("交棒 · Handoff", Act::Modal(Dialog::Branch("handoff"))),
                ("独立审查", Act::Modal(Dialog::Branch("review"))),
                ("分叉会话", Act::Modal(Dialog::Branch("fork"))),
            ]);
        }
        let mut entries = commands
            .into_iter()
            .map(|(title, action)| (title.ui_text().to_string(), action))
            .collect::<Vec<_>>();
        let local = "本机".ui_text();
        for s in &self.library.items {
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
        for p in programs().filter(|p| self.launcher.available.contains(&p.id)) {
            entries.push((tr!("启动 {0}", p.name), Act::Start(p.id)));
        }
        for root in &self.roots {
            entries.push((tr!("打开 {0}", name(root)), Act::Inspect(root.clone())));
        }
        entries.extend(self.host_results());
        entries.extend(self.bots.jump_bots());
        entries.extend(self.jump_issues());
        for item in self.extensions.settings.installed.values() {
            let package = &item.package;
            if item.enabled && matches!(package.content, Content::Adapter { .. }) {
                entries.push((
                    tr!("运行扩展工具 · {0}  ·  {1}", package.name, package.id),
                    Act::Extensions(Extension::Run(package.id.clone())),
                ));
            }
        }
        let query = self.dialog.query.trim().to_lowercase();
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
        let mut hits = entries
            .into_iter()
            .filter_map(|(text, act)| {
                let group = match &act {
                    Act::Hosts(_) => 1,
                    Act::Inspect(_) | Act::File(..) => 2,
                    Act::Session(_) => 3,
                    Act::Bots(bots::Action::Run(_) | bots::Action::Home) => 4,
                    Act::Issues(issues::Action::Jump(..)) => 5,
                    _ => 6,
                };
                if filter != 0 && filter != group {
                    return None;
                }
                Some((score(&text, q)?, text, act))
            })
            .collect::<Vec<_>>();
        hits.sort_by_key(|(s, _, _)| *s);
        hits.into_iter().map(|(_, text, act)| (text, act)).collect()
    }
    pub(super) fn launchpad(&self, width: f32, height: f32, cx: &Cx) -> impl IntoElement {
        let roomy = height >= 700.;
        let wide = width > 510.;
        let w = (width - 48.).clamp(276., 504.);
        let mut panel = col()
            .w(px(w))
            .max_w_full()
            .flex_shrink_0()
            .items_center()
            .child(
                img(ImageSource::Resource(Resource::Embedded(
                    "orbit.png".into(),
                )))
                .w(px(if roomy { 330. } else { 230. }))
                .h(px(if roomy { 119. } else { 83. })),
            )
            .child(
                label(
                    if self.project.is_some() {
                        "新建会话"
                    } else {
                        "欢迎使用 Stars"
                    },
                    MAIN,
                    Role::Page,
                )
                .mt(px(5.))
                .mb(px(5.)),
            );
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
                            .truncate(),
                        ),
                )
                .child(
                    self.button("launch-shell", Act::Start("shell"), cx)
                        .mt(px(if roomy { 26. } else { 16. }))
                        .px(px(16.))
                        .h(px(46.))
                        .w_full()
                        .bg(rgb(0x211d1a))
                        .border_1()
                        .border_color(rgb(0x694b28))
                        .rounded(px(9.))
                        .gap(px(10.))
                        .child(icon("terminal", GOLD, 18.))
                        .child(label("打开 Shell", 0xffd694, Role::Emphasis))
                        .child(grow())
                        .child(label(
                            self.shortcut_label(Binding::Shell),
                            0xc79c5e,
                            Role::Key,
                        ))
                        .child(icon("right", GOLD, 13.)),
                )
                .child(
                    row()
                        .w_full()
                        .mt(px(if roomy { 19. } else { 12. }))
                        .mb(px(7.))
                        .child(
                            self.button("profile-launch", Act::Modal(Dialog::Profiles), cx)
                                .min_w_0()
                                .flex_shrink()
                                .px(px(3.))
                                .child(icon("profile", GOLD, 14.))
                                .child(
                                    label(
                                        cut(&self.profile_label(self.profile), 13),
                                        MAIN,
                                        Role::Body,
                                    )
                                    .truncate(),
                                )
                                .child(icon("down", MUTED, 11.)),
                        )
                        .child(grow())
                        .when(px(w) > Role::Body.width_for(21) + px(102.), |d| {
                            d.child(label(
                                tr!(
                                    "已检测到 {0} / 10",
                                    self.launcher
                                        .available
                                        .iter()
                                        .filter(|&&a| a != "shell")
                                        .count()
                                ),
                                MUTED,
                                Role::Caption,
                            ))
                        })
                        .child(
                            self.button("launch-paths", Act::Modal(Dialog::Programs), cx)
                                .child(label("配置", BLUE, Role::Body)),
                        )
                        .child(self.glyph("detect", "reload", Act::Detect, cx)),
                );
            let columns = if px(w.min(width)) < Role::Number.width_for(25) + px(68.) {
                1
            } else {
                2
            };
            for pair in AGENTS.chunks(columns) {
                let mut line = row().w_full().gap(px(9.)).mb(px(8.));
                for p in pair {
                    let ready = self.launcher.available.contains(&p.id);
                    line = line.child(
                        self.button(
                            p.id,
                            if ready {
                                Act::Start(p.id)
                            } else {
                                Act::Modal(Dialog::Programs)
                            },
                            cx,
                        )
                        .flex_1()
                        .min_w_0()
                        .h(px(if roomy { 43. } else { 35. }))
                        .px(px(if wide { 13. } else { 8. }))
                        .rounded(px(8.))
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(if ready { LINE } else { BORDER }))
                        .when(self.settings.prefs.default_agent == p.id && ready, |d| {
                            d.border_color(rgb(GOLD))
                        })
                        .child(p.icon(if roomy { 20. } else { 17. }))
                        .child(fitted_label(
                            p.name,
                            if ready { MAIN } else { SUB },
                            if self.settings.prefs.default_agent == p.id && ready {
                                Role::Emphasis
                            } else {
                                Role::Body
                            },
                        ))
                        .when(ready, |d| d.child(dot(GREEN)))
                        .when(
                            !ready && wide && px(w) >= Role::Body.width_for(31) + px(150.),
                            |d| d.child(label("未检测到", MUTED, Role::Caption)),
                        ),
                    );
                }
                panel = panel.child(line);
            }
            if project.is_git {
                panel = panel.child(
                    self.button("isolated", Act::Modal(Dialog::Create), cx)
                        .mt(px(8.))
                        .child(icon("branch", BLUE, 14.))
                        .child(label("新建隔离工作树", BLUE, Role::Body)),
                );
            }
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
        div().id("launchpad").size_full().overflow_y_scroll().child(
            col()
                .min_h_full()
                .items_center()
                .justify_center()
                .py(px(15.))
                .child(panel),
        )
    }
}
