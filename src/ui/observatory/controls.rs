use super::*;

const FIELDS: [&str; 5] = ["全部 Agent", "全部项目", "全部账号", "全部模型", "全部助手"];

fn session_summary(r: &Report) -> Div {
    label(
        tr!(
            "{0} 次会话  ·  {1} 个 Agent",
            r.period.sessions(),
            r.period.agents()
        ),
        SUB,
        Role::Hint,
    )
    .whitespace_normal()
}

impl Workspace {
    fn filter_name(&self, k: usize, value: &str) -> String {
        match k {
            0 => recorded_program_name(value).to_owned(),
            1 => self.workspace.project_name(Path::new(value)),
            4 => {
                let id = value.parse::<i64>().unwrap_or_default();
                if let Some(bot) = self.bots.assistants().find(|bot| bot.id == id) {
                    return bot.name.clone();
                }
                self.roots
                    .iter()
                    .find(|r| self.bots.project_bot(r).is_some_and(|b| b.id == id))
                    .map_or_else(
                        || format!("Bot #{id}"),
                        |r| {
                            format!(
                                "{} · {}",
                                self.workspace.project_name(r),
                                "项目管理 Bot".ui_text()
                            )
                        },
                    )
            }
            2 => self.profile_label(value.parse().unwrap_or_default()),
            _ => value.into(),
        }
    }

    pub(super) fn obs_header(
        &self,
        r: &Report,
        page: deck::PageLayout,
        compact: bool,
        cx: &Cx,
    ) -> Div {
        deck::header(
            page,
            "activity",
            "用量与监控",
            "查看 Agent 用量、费用和配额，监控系统资源。",
        )
        .when(!compact, |d| d.child(session_summary(r)))
        .child(self.page_refresh("obs-refresh", Act::Obs(Action::Refresh), cx))
        .child(
            self.nav_glyph("obs-close", "x", Act::Dashboard, cx)
                .tooltip(layout::hint("返回工作区".ui_text(), Some("Esc".into()))),
        )
    }

    pub(super) fn obs_periods(&self, page: deck::PageLayout, cx: &Cx) -> Stateful<Div> {
        let mut periods = deck::tabs("obs-periods", page);
        for (i, (period, name)) in Period::CHOICES.into_iter().enumerate() {
            let active = period == self.obs.period;
            periods = periods.child(
                self.page_tab(
                    ("obs-period", i),
                    Act::Obs(Action::Period(period)),
                    active,
                    cx,
                )
                .debug_selector(move || format!("obs-period-{i}"))
                .child(deck::tab_label(name, active)),
            );
        }
        periods
    }

    fn obs_filters(&self, width: f32, cx: &Cx) -> Div {
        let compact = px(width) < Role::Body.width_for(62) + px(150.);
        let mut filters = col().gap(px(8.)).min_w_0().flex_1();
        let mut line = row().w_full().gap(px(8.));
        for (k, default) in FIELDS.iter().enumerate() {
            if compact && k == 3 {
                filters = filters.child(line);
                line = row().w_full().gap(px(8.));
            }
            let title = self.obs.filters[k]
                .as_ref()
                .map(|s| self.filter_name(k, s))
                .unwrap_or_else(|| default.ui_text().to_string());
            let kind = dropdown::Kind::Usage(k);
            let on = self.dropdown_open(kind) || self.obs.filters[k].is_some();
            line = line.child(
                self.dropdown_button(("obs-menu", k), kind, cx)
                    .debug_selector(move || format!("obs-filter-{k}"))
                    .min_w_0()
                    .flex_1()
                    .when(on, |d| d.border_color(rgb(NAV_ACCENT)))
                    .child(fitted_label(
                        title,
                        if on { NAV_ACCENT } else { SUB },
                        Role::Body,
                    ))
                    .child(icon("down", SUB, 13.)),
            );
        }
        let mut bar = row().w_full().gap(px(8.)).child(filters.child(line));
        if self.obs.filters.iter().any(Option::is_some) {
            bar = bar.child(
                self.page_secondary("obs-reset", Act::Obs(Action::Reset), cx)
                    .child(label("清除", NAV_ACCENT, Role::Body)),
            );
        }
        if px(width) > Role::Key.width_for(42) + Role::Body.width_for(88) + px(90.) {
            bar = bar.child(
                label(
                    "1–6 周期   T/C/S 指标   R 刷新   Esc 返回",
                    MUTED,
                    Role::Key,
                )
                .flex_shrink_0(),
            );
        }
        bar
    }

    pub(in crate::ui) fn obs_choices(&self, k: usize) -> Vec<dropdown::Choice> {
        let Some(r) = self.obs.report.get() else {
            return Vec::new();
        };
        std::iter::once(None)
            .chain(r.options[k].iter().cloned().map(Some))
            .map(|value| {
                let selected = self.obs.filters[k] == value;
                let title = match value.as_deref() {
                    Some(s) if k == 1 => s.to_string(),
                    Some(s) => self.filter_name(k, s),
                    None => FIELDS[k].ui_text().to_string(),
                };
                dropdown::Choice::new(title, selected, Act::Obs(Action::Pick(k, value)))
            })
            .collect()
    }

    pub(super) fn obs_controls(&self, r: &Report, width: f32, compact: bool, cx: &Cx) -> Div {
        col()
            .gap(px(8.))
            .flex_shrink_0()
            .when(compact, |d| d.child(session_summary(r)))
            .child(self.obs_filters(width, cx))
    }
}
