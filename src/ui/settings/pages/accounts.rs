use super::*;
use crate::session::Quota;

fn budget(cap: u64) -> SharedString {
    if cap == 0 {
        "未设置".ui_text()
    } else {
        compact(cap).into()
    }
}

fn gauge(period: &'static str, value: Option<Quota>, local: bool, spent: u64) -> Div {
    let amount = value.map(|q| q.used_pct);
    let color = match amount {
        Some(percent) if percent >= 95. => RED,
        Some(percent) if percent >= 85. => GOLD,
        Some(_) => GREEN,
        None => MUTED,
    };
    let used = amount.map_or_else(
        || "未上报".ui_text(),
        |n| format!("{n:.0}%{}", if local { "*" } else { "" }).into(),
    );
    let bar = div()
        .flex_1()
        .min_w(px(18.))
        .h(px(4.))
        .bg(rgb(LINE))
        .rounded_full()
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(color))
                .w(relative((amount.unwrap_or(0.) / 100.).clamp(0., 1.) as f32)),
        );
    let reading = row()
        .w_full()
        .min_w_0()
        .gap(px(6.))
        .child(label(period, MUTED, Role::Number))
        .child(bar)
        .child(
            label(
                used,
                if amount.is_some() { MAIN } else { MUTED },
                Role::Number,
            )
            .truncate(),
        );
    col()
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .child(reading)
        .when(spent > 0, |g| {
            g.child(label(format!("{} tokens", compact(spent)), SUB, Role::Number).text_right())
        })
}

impl Workspace {
    pub(super) fn account_preferences(&self, width: f32, cx: &Cx) -> Div {
        let mut profiles = card();
        for (i, account) in self.profiles.iter().enumerate() {
            if i > 0 {
                profiles = profiles.child(divider());
            }
            profiles = profiles.child(self.profile_preferences(account, cx));
        }
        if self.profiles.is_empty() {
            profiles = profiles.child(item().child(label("暂无账号信息", SUB, Role::Hint)));
        }
        let select = row()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .flex_wrap()
            .justify_between()
            .child(section("会话账号"))
            .child(
                self.pref_button(
                    "prefs-add-profile",
                    "新建独立账号",
                    Act::Modal(Dialog::AddProfile),
                    cx,
                )
                .debug_selector(|| "prefs-add-profile".into()),
            );
        let usage = heading("当前账号用量").child(
            label(self.profile_label(self.profile), SUB, Role::Hint)
                .min_w_0()
                .truncate(),
        );
        body()
            .child(select)
            .child(profiles)
            .child(hint(
                "选择账号只影响之后新建的会话。独立账号使用单独的配置和日志目录，需在对应 CLI 中登录。",
            ))
            .child(usage)
            .child(self.account_usage(width))
            .child(hint(
                "优先显示 CLI 上报的已用额度。带 * 的百分比按本地 Token 预算计算，每个 Agent 单独统计。",
            ))
    }

    fn profile_preferences(&self, profile: &Profile, cx: &Cx) -> Div {
        let id = profile.id;
        let selected = self.profile == id;
        let identity = row()
            .gap(px(9.))
            .min_w_0()
            .flex_1()
            .child(
                row()
                    .size(px(30.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(RAISED))
                    .child(icon("profile", if selected { GOLD } else { SUB }, 16.)),
            )
            .child(detail(
                if id == 0 {
                    "默认".ui_text()
                } else {
                    profile.label.clone().into()
                },
                if id == 0 {
                    "系统环境"
                } else {
                    "独立环境"
                },
            ));
        let state = if selected {
            row()
                .gap(px(5.))
                .child(icon("check", GREEN, 14.))
                .child(label("当前账号", GREEN, Role::Badge))
        } else {
            row().child(
                self.pref_button(
                    ("prefs-choose-profile", id as usize),
                    "选用",
                    Act::Account(id),
                    cx,
                )
                .debug_selector(move || format!("prefs-choose-profile-{id}")),
            )
        };
        let info = row()
            .gap(px(8.))
            .min_w_0()
            .flex_wrap()
            .child(label("本地 Token 预算", SUB, Role::Caption))
            .child(label("5h", MUTED, Role::Key))
            .child(label(budget(profile.short), MAIN, Role::Number))
            .child(label("7d", MUTED, Role::Key))
            .child(label(budget(profile.long), MAIN, Role::Number));
        let actions = row()
            .gap(px(8.))
            .min_w_0()
            .flex_wrap()
            .child(
                self.pref_button(
                    ("prefs-budget", id as usize),
                    "编辑预算",
                    Act::Modal(Dialog::Budget(id)),
                    cx,
                )
                .debug_selector(move || format!("prefs-budget-{id}")),
            )
            .when(id > 0, |row| {
                row.child(
                    self.pref_control(
                        ("prefs-delete-profile", id as usize),
                        Act::Modal(Dialog::DeleteProfile(id)),
                        cx,
                    )
                    .debug_selector(move || format!("prefs-delete-profile-{id}"))
                    .child(label("删除账号", RED, Role::Body)),
                )
            });
        let controls = item()
            .pt_0()
            .flex_wrap()
            .justify_between()
            .child(info)
            .child(actions);
        col()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .child(item().child(identity).child(state))
            .child(controls)
    }

    fn account_usage(&self, width: f32) -> Div {
        let mut list = card();
        let mut found = false;
        for limits in self.limits.iter().filter(|l| l.profile == self.profile) {
            if found {
                list = list.child(divider());
            }
            found = true;
            let agent = preset(&limits.agent);
            let id = row()
                .gap(px(8.))
                .child(agent.icon(17.))
                .child(label(agent.name, MAIN, Role::Body).truncate());
            let gauges = row()
                .w_full()
                .min_w_0()
                .gap(px(12.))
                .items_start()
                .child(gauge("5h", limits.five, limits.local[0], limits.spent[0]))
                .child(gauge("7d", limits.week, limits.local[1], limits.spent[1]));
            list = if width >= 515. {
                list.child(
                    item()
                        .child(id.w(px(136.)).flex_shrink_0())
                        .child(gauges.flex_1()),
                )
            } else {
                list.child(
                    item().child(
                        col()
                            .min_w_0()
                            .w_full()
                            .gap(px(10.))
                            .child(id)
                            .child(gauges),
                    ),
                )
            }
        }
        if !found {
            list = list.child(
                item()
                    .child(icon("activity", MUTED, 16.))
                    .child(hint("使用此账号启动 Agent 后，可在这里查看用量。")),
            );
        }
        list
    }
}
