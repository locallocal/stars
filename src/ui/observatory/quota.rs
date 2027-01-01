use super::*;

fn countdown(end: i64, now: i64) -> String {
    let secs = end - now;
    if end == 0 {
        "—".into()
    } else if secs <= 0 {
        "待更新".ui_text().to_string()
    } else if secs >= 86400 {
        tr!("{0}天 {1}小时", secs / 86400, secs % 86400 / 3600)
    } else {
        format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }
}

fn quota_reading(l: &Limits, i: usize, now: i64, profile: Option<&Profile>) -> Div {
    let quota = [l.five, l.week][i];
    let pct = quota.map_or(0., |v| v.used_pct);
    let token = if pct >= 95. {
        RED
    } else if pct >= 85. {
        GOLD
    } else {
        [BLUE, GREEN][i]
    };
    let color = palette::accent(if quota.is_some() { token } else { MUTED });
    let bar = div()
        .h(px(6.))
        .rounded_full()
        .flex_1()
        .min_w(px(32.))
        .bg(palette::tint(MAIN, 11))
        .child(
            div()
                .h_full()
                .rounded_full()
                .w(relative((pct / 100.).clamp(0., 1.) as f32))
                .bg(color),
        );
    let amount = if l.local[i] {
        let cap = profile.map_or(0, |p| [p.short, p.long][i]);
        format!("{}/{}", number(l.spent[i]), number(cap))
    } else if quota.is_some() {
        format!("{pct:.1}%")
    } else {
        "未上报".ui_text().to_string()
    };
    let reset = quota.map_or_else(|| "—".into(), |q| countdown(q.resets_at, now));
    row()
        .gap(px(9.))
        .child(label(["5 小时", "7 天"][i], SUB, Role::Key).min_w(Role::Key.width_for(7)))
        .child(bar)
        .child(
            label(amount, MAIN, Role::Number)
                .text_color(color)
                .min_w(Role::Number.width_for(14))
                .flex_none()
                .text_right(),
        )
        .child(
            label(reset, SUB, Role::Number)
                .min_w(Role::Number.width_for(9))
                .flex_none()
                .text_right(),
        )
}

impl Workspace {
    fn quota_card(&self, l: &Limits, now: i64) -> Div {
        let agent = programs().find(|p| p.id == l.agent);
        let mut title = row()
            .gap(px(7.))
            .when_some(agent, |row, p| row.child(p.icon(15.)))
            .child(
                label(
                    format!(
                        "{} · {}",
                        self.profile_label(l.profile),
                        agent.map_or(l.agent.as_str(), |p| p.name)
                    ),
                    MAIN,
                    Role::Emphasis,
                )
                .flex_1()
                .min_w_0()
                .truncate(),
            );
        let profile = self.profiles.iter().find(|p| p.id == l.profile);
        let peak = [l.five, l.week]
            .into_iter()
            .flatten()
            .map(|q| q.used_pct)
            .fold(0., f64::max);
        if peak >= 85. {
            let ink = if peak >= 95. { RED } else { GOLD };
            title = title.child(
                label("接近上限", MAIN, Role::Badge)
                    .text_color(palette::accent(ink))
                    .px(px(6.))
                    .py(px(2.))
                    .bg(palette::tint(ink, 10))
                    .rounded(px(4.))
                    .flex_none(),
            );
        } else if l.local.contains(&true) {
            title = title.child(label("含本地预算", SUB, Role::Badge));
        }
        let mut item = col()
            .flex_shrink_0()
            .p(px(11.))
            .rounded(px(8.))
            .gap(px(6.))
            .bg(palette::tint(MAIN, 4))
            .border_1()
            .border_color(rgb(BORDER))
            .child(title);
        for i in 0..2 {
            item = item.child(quota_reading(l, i, now, profile));
        }
        item
    }

    pub(super) fn quota_list(&self) -> Div {
        let now = Local::now().timestamp();
        let mut list = col()
            .id("obs-limits")
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .overflow_y_scroll();
        for q in &self.limits {
            list = list.child(self.quota_card(q, now));
        }
        if self.limits.is_empty() {
            list = list.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(9.))
                    .child(icon("clock", MUTED, 23.))
                    .child(label("尚无账号用量", SUB, Role::Body))
                    .child(
                        label("启动 Agent 后显示其配额或本地预算", MUTED, Role::Hint)
                            .whitespace_normal(),
                    ),
            );
        }
        panel()
            .debug_selector(|| "observatory-quotas".into())
            .min_w_0()
            .child(
                row()
                    .gap(px(8.))
                    .child(deck_title("账号配额"))
                    .child(grow())
                    .when(!self.limits.is_empty(), |r| r.child(dot(GREEN)))
                    .child(label("当前用量", SUB, Role::Caption)),
            )
            .child(
                label(
                    "已用比例或 Token 预算  ·  右列为重置倒计时",
                    MUTED,
                    Role::Caption,
                )
                .whitespace_normal(),
            )
            .child(list)
    }
}
