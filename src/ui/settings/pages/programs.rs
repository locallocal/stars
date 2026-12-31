use super::{Action, *};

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
            let found = self.launcher.available.contains(&agent.id);
            if i > 0 {
                list = list.child(divider());
            }
            let details = self.launcher.launchers.get(agent.id).map_or_else(
                || agent.id.to_owned(),
                |path| path.to_string_lossy().into_owned(),
            );
            let identity = row()
                .min_w_0()
                .gap(px(7.))
                .child(label(agent.name, MAIN, Role::Emphasis).truncate())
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
                        .child(label(details, MUTED, Role::Code).truncate()),
                )
                .child(dot(if found { GREEN } else { MUTED }))
                .when(width >= 355., |r| {
                    r.child(label(
                        if found {
                            "已检测到"
                        } else {
                            "未检测到"
                        },
                        if found { GREEN } else { MUTED },
                        Role::Badge,
                    ))
                })
                .child(icon(if active { "down" } else { "right" }, SUB, 14.));
            list = list.child(summary);
            if active {
                list = list.child(self.agent_details(agent, found, cx));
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
                "展开 Agent 可指定可执行程序或设置启动参数。快启器会优先选中已检测到的默认 Agent。",
            ))
            .child(list)
    }

    fn agent_details(&self, agent: Preset, found: bool, cx: &Cx) -> Div {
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
            .when(found && !default, |r| {
                r.child(self.pref_button(
                    "prefs-cli-default",
                    "设为默认",
                    more(Action::DefaultAgent(id)),
                    cx,
                ))
            });
        let status = match (manual, found) {
            (true, false) => "指定路径不可用，请重新选择程序或重置路径。",
            (true, true) => "使用指定的可执行程序。重置后恢复自动查找。",
            (false, false) => "未找到 CLI。安装后重新检测，或选择本机已安装的程序。",
            (false, true) => "自动查找本机程序。手动指定的路径优先生效。",
        };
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
            .child(hint(status))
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
