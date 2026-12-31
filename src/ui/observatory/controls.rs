use super::*;

const FIELDS: [&str; 4] = ["全部 Agent", "全部项目", "全部账号", "全部模型"];

impl Workspace {
    fn filter_name(&self, k: usize, value: &str) -> String {
        match k {
            0 => preset(value).name.to_owned(),
            1 => name(Path::new(value)),
            2 => self.profile_label(value.parse().unwrap_or_default()),
            _ => value.into(),
        }
    }

    fn obs_periods(&self, width: f32, cx: &Cx) -> Div {
        let mut periods = row()
            .gap(px(2.))
            .rounded(px(8.))
            .p(px(3.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(BORDER));
        for (i, (period, name)) in Period::CHOICES.into_iter().enumerate() {
            let active = period == self.obs.period;
            periods = periods.child(
                self.button(("obs-period", i), Act::Obs(Action::Period(period)), cx)
                    .h(px(25.))
                    .px(px(if width < 820. { 7. } else { 12. }))
                    .when(active, |d| d.bg(rgb(0x293347)))
                    .child(label(name, if active { MAIN } else { SUB }, 12.)),
            );
        }
        periods
    }

    fn obs_filters(&self, width: f32, cx: &Cx) -> Div {
        let mut bar = row().gap(px(7.));
        for (k, default) in FIELDS.iter().enumerate() {
            let title = self.obs.filters[k]
                .as_ref()
                .map(|s| self.filter_name(k, s))
                .unwrap_or_else(|| default.to_string());
            let on = self.obs.menu == Some(k) || self.obs.filters[k].is_some();
            bar = bar.child(
                self.button(("obs-menu", k), Act::Obs(Action::Menu(k)), cx)
                    .bg(rgb(SURFACE))
                    .border_1()
                    .border_color(rgb(if on { GOLD } else { LINE }))
                    .child(label(
                        cut(&title, if width < 900. { 11 } else { 19 }),
                        if on { GOLD } else { SUB },
                        12.,
                    ))
                    .child(icon("down", SUB, 11.)),
            );
        }
        if self.obs.filters.iter().any(Option::is_some) {
            bar = bar.child(
                self.button("obs-reset", Act::Obs(Action::Reset), cx)
                    .child(label("清除", GOLD, 12.)),
            );
        }
        if width > 1100. {
            bar = bar.child(grow()).child(mono(
                "1–6 周期   T/C/S 指标   R 刷新   Esc 返回",
                MUTED,
                11.,
            ));
        }
        bar
    }

    fn obs_choices(&self, r: &Report, k: usize, cx: &Cx) -> Stateful<Div> {
        let mut menu = col()
            .id("obs-options")
            .overflow_y_scroll()
            .max_h(px(176.))
            .w_full()
            .p(px(5.))
            .rounded(px(8.))
            .bg(rgb(RAISED));
        for (i, value) in std::iter::once(None)
            .chain(r.options[k].iter().cloned().map(Some))
            .enumerate()
        {
            let selected = self.obs.filters[k] == value;
            let title = match value.as_deref() {
                Some(s) if k == 1 => s.to_string(),
                Some(s) => self.filter_name(k, s),
                None => FIELDS[k].to_string(),
            };
            menu = menu.child(
                self.button(("obs-pick", i), Act::Obs(Action::Pick(k, value)), cx)
                    .child(label(title, if selected { GOLD } else { MAIN }, 12.).truncate())
                    .when(selected, |d| d.child(icon("check", GOLD, 13.))),
            );
        }
        menu
    }

    pub(super) fn obs_controls(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let mut head = row()
            .gap(px(9.))
            .child(icon("logo", GOLD, 22.))
            .child(label("Observatory", MAIN, 19.).font_weight(FontWeight::SEMIBOLD));
        if width > 900. {
            head = head.child(label(
                format!(
                    "{} 次会话  ·  {} 个 Agent",
                    r.period.sessions(),
                    r.period.agents()
                ),
                SUB,
                12.,
            ));
        }
        head = head
            .child(grow())
            .child(self.obs_periods(width, cx))
            .child(self.glyph("obs-refresh", "reload", Act::Obs(Action::Refresh), cx))
            .child(self.glyph("obs-close", "x", Act::Dashboard, cx));
        col()
            .gap(px(10.))
            .flex_shrink_0()
            .child(head)
            .child(self.obs_filters(width, cx))
            .when_some(self.obs.menu, |d, k| d.child(self.obs_choices(r, k, cx)))
    }
}
