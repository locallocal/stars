use super::{Action, *};
use crate::ui::launcher::ProgramStatus;

impl Workspace {
    pub(super) fn agent_preferences(&self, width: f32, cx: &Cx) -> Div {
        let n = AGENTS
            .iter()
            .filter(|agent| self.launcher.available.contains(&agent.id))
            .count();
        let favorite = &self.settings.prefs.default_agent;
        let mut list = card();
        for (i, agent) in AGENTS.iter().copied().enumerate() {
            let active = self.settings.pages.expanded == Some(agent.id);
            let status = self.launcher.status(agent.id);
            if i > 0 {
                list = list.child(divider());
            }
            let identity = row()
                .min_w_0()
                .gap(px(7.))
                .child(label(agent.name, MAIN, Role::Emphasis).truncate())
                .when_some(self.launcher.qoder_choice(agent.id), |r, edition| {
                    r.child(tag(edition))
                })
                .when(favorite == agent.id, |r| r.child(tag("默认")));
            let summary = self
                .button(("prefs-cli", i), more(Action::Expand(agent.id)), cx)
                .h(
                    (Role::Emphasis.line_height() + Role::Code.line_height() + px(17.))
                        .max(px(58.)),
                )
                .w_full()
                .px(px(14.))
                .gap(px(10.))
                .child(agent.icon(22.))
                .child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(3.))
                        .child(identity)
                        .child(self.launcher.program_location(agent)),
                )
                .child(dot(status.color()))
                .when(width >= 355., |r| {
                    r.child(
                        label(status.label(), status.color(), Role::Badge)
                            .max_w(relative(0.37))
                            .truncate(),
                    )
                })
                .child(icon(if active { "down" } else { "right" }, SUB, 14.));
            list = list.child(summary);
            if active {
                list = list.child(self.agent_details(agent, status, cx));
            }
        }
        body()
            .child(
                heading("本机 CLI")
                    .child(tag(format!("{n} / {}", AGENTS.len())))
                    .child(
                        self.pref_button("prefs-detect", "重新检测", Act::Detect, cx)
                            .child(icon("reload", SUB, 13.)),
                    ),
            )
            .child(hint(
                "展开 Agent 可指定可执行程序或设置启动参数。Agent 启动器会优先选中已检测到的默认 Agent。",
            ))
            .child(list)
    }

    fn agent_details(&self, agent: Preset, status: ProgramStatus, cx: &Cx) -> Div {
        let id = agent.id;
        let manual = self.launcher.launchers.contains_key(id);
        let args = self.settings.prefs.terminal.agent_args.get(id);
        let default = self.settings.prefs.default_agent == id;
        let actions = row()
            .gap(px(7.))
            .flex_wrap()
            .child(self.pref_button("prefs-cli-pick", "选择程序", Act::Pick(id), cx))
            .when(manual, |r| {
                r.child(self.pref_button("prefs-cli-reset", "重置路径", Act::Reset(id), cx))
            })
            .when(status == ProgramStatus::Ready && !default, |r| {
                r.child(self.pref_button(
                    "prefs-cli-default",
                    "设为默认",
                    more(Action::DefaultAgent(id)),
                    cx,
                ))
            });
        let description = args.map_or_else(
            || "未配置".ui_text(),
            |v| format!("{} {}", v.len(), "个参数".ui_text()).into(),
        );
        col()
            .p(px(14.))
            .w_full()
            .min_w_0()
            .bg(rgb(CANVAS))
            .gap(px(10.))
            .when(id == "qoder", |panel| {
                let mut panel = panel;
                for (title, state, path) in self.launcher.qoder_editions() {
                    panel = panel.child(
                        row()
                            .gap(px(7.))
                            .min_w_0()
                            .child(dot(state.color()))
                            .child(label(title, MAIN, Role::Body).flex_none())
                            .child(label(state.label(), state.color(), Role::Badge).flex_none())
                            .when_some(path, |r, path| {
                                let path: SharedString = path.to_string_lossy().into_owned().into();
                                r.child(
                                    label(path.clone(), MUTED, Role::Code)
                                        .id(title)
                                        .min_w_0()
                                        .truncate()
                                        .tooltip(layout::hint(path, None)),
                                )
                            }),
                    );
                }
                panel
            })
            .child(hint(
                if id == "qoder" && !self.launcher.discovery.qoder.custom {
                    "启动时优先使用国际版 CLI，国际版不可用时自动使用国内版。"
                } else {
                    status.description(manual)
                },
            ))
            .when(id == "dsh", |d| {
                d.child(hint(
                    "请使用 DeepSeek Harness 的 dsh 程序。Stars 会自动添加 --profile acp。",
                ))
            })
            .when(id == "cursor-agent", |d| {
                d.child(hint(
                    "请选择 cursor-agent 或 Cursor 安装的 agent，避免选择编辑器程序 cursor。",
                ))
            })
            .child(actions)
            .child(
                row()
                    .gap(px(8.))
                    .mt(px(4.))
                    .child(label("启动参数", MAIN, Role::Body))
                    .child(label(description, MUTED, Role::Hint).truncate())
                    .child(grow())
                    .child(self.pref_button(
                        "prefs-cli-args",
                        "编辑",
                        more(Action::Arguments(id)),
                        cx,
                    )),
            )
            .child(hint(
                "仅用于手动新建的本地 Agent 会话。输入 JSON 字符串数组，留空清除。请勿填写密钥。",
            ))
    }
}
