use super::*;

fn swatch(color: Rgba, title: &'static str) -> Div {
    row()
        .gap(px(5.))
        .child(div().size(px(8.)).rounded(px(2.)).bg(color).flex_none())
        .child(label(title, SUB, Role::Caption))
}

fn short_date(day: NaiveDate) -> String {
    tr!("{0}/{1}", day.format("%m"), day.format("%d"))
}

struct ChartRange {
    left: NaiveDate,
    right: NaiveDate,
    peak: f64,
    colors: [Rgba; 3],
}

impl ChartRange {
    fn new(r: &Report, state: &State) -> Self {
        let page = state.page.min((r.end - r.start).num_days() / 30);
        let right = r.end - TimeDelta::days(page * 30);
        let left = (right - TimeDelta::days(29)).max(r.start);
        Self {
            left,
            right,
            peak: r.peak(left, right, state.metric),
            colors: match state.metric {
                Metric::Tokens => palette::tokens(),
                Metric::Sessions => [palette::accent(BLUE); 3],
                Metric::Cost => [palette::accent(GREEN); 3],
            },
        }
    }

    fn days(&self) -> i64 {
        (self.right - self.left).num_days() + 1
    }
}

// Both charts use the same lazy tooltip. No date formatting or localization
// runs for the hundreds of cells that never receive a pointer event.
pub(super) fn day_hint(
    day: NaiveDate,
    stats: Option<&Stats>,
    metric: Metric,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let sessions = stats.map_or(0, Stats::sessions);
    let tokens = stats.map_or(0, Stats::tokens);
    let cost = stats.and_then(|s| s.usd);
    let partial = stats.is_some_and(|s| s.missing_cost);
    move |window, cx| {
        let amount = match metric {
            Metric::Sessions => tr!("{0} 次会话", sessions),
            Metric::Tokens if sessions > 0 && tokens == 0 => "未上报".ui_text().to_string(),
            Metric::Tokens => tr!("{0} Token", tokens),
            Metric::Cost => cost.map_or_else(
                || "费用未上报".ui_text().to_string(),
                |v| format!("${v:.4}{}", if partial { "*" } else { "" }),
            ),
        };
        layout::hint(format!("{}  ·  {amount}", display_date(day)).into(), None)(window, cx)
    }
}

fn usage_summary(s: &Stats, metric: Metric) -> Div {
    let total = match metric {
        Metric::Cost => s.cost(),
        Metric::Sessions => tr!("{0} 次会话", s.sessions()),
        Metric::Tokens => tr!("{0} Token", number(s.tokens())),
    };
    row()
        .gap(px(11.))
        .flex_wrap()
        .child(label(total, MAIN, Role::Metric))
        .child(grow())
        .child(
            label(tr!("缓存命中 {0}", s.hit()), MAIN, Role::Badge)
                .text_color(palette::accent(GREEN))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(5.))
                .bg(palette::tint(GREEN, 10)),
        )
}

fn usage_bar(d: Option<&Stats>, metric: Metric, dates: &ChartRange) -> Div {
    let mut bar = col()
        .justify_end()
        .h(px(113.))
        .w_full()
        .max_w(px(42.))
        .rounded_t(px(3.))
        .overflow_hidden();
    if let Some(v) = d
        && dates.peak > 0.
    {
        let amounts = match metric {
            Metric::Tokens => [v.input as f64, v.output as f64, (v.read + v.write) as f64],
            Metric::Cost | Metric::Sessions => [v.metric(metric), 0., 0.],
        };
        for (amount, color) in amounts.into_iter().zip(dates.colors).rev() {
            if amount > 0. {
                bar = bar.child(
                    div()
                        .h(px((112. * amount / dates.peak).max(1.) as f32))
                        .w_full()
                        .bg(color),
                );
            }
        }
    }
    bar
}

impl Workspace {
    fn usage_title(&self, cx: &Cx) -> Div {
        let mut tabs = row().gap(px(3.)).flex_wrap();
        for (k, metric) in Metric::ALL.into_iter().enumerate() {
            let on = self.obs.metric == metric;
            tabs = tabs.child(
                self.plain_button(("obs-metric", k), Act::Obs(Action::Metric(metric)), cx)
                    .h(Role::Body.line_height() + px(6.))
                    .px(px(8.))
                    .when(on, |d| d.bg(palette::tint(BLUE, 16)))
                    .hover(|d| d.bg(palette::tint(BLUE, 10)))
                    .active(|d| d.bg(palette::tint(BLUE, 20)))
                    .child(label(
                        metric.title(),
                        if on { MAIN } else { SUB },
                        if on { Role::Emphasis } else { Role::Body },
                    )),
            );
        }
        row()
            .gap(px(6.))
            .flex_wrap()
            .justify_between()
            .child(deck_title("每日用量"))
            .child(tabs)
    }

    fn usage_range(&self, r: &Report, dates: &ChartRange, cx: &Cx) -> Div {
        let ChartRange { left, right, .. } = *dates;
        let range = format!("{} – {}", short_date(left), short_date(right));
        let mut nav = row()
            .gap(px(5.))
            .flex_wrap()
            .child(label(range, SUB, Role::Number));
        if left > r.start {
            nav = nav.child(self.glyph("older", "back", Act::Obs(Action::Page(1)), cx));
        }
        if right < r.end {
            nav = nav.child(self.glyph("newer", "right", Act::Obs(Action::Page(-1)), cx));
        }
        nav = nav.child(grow());
        if self.obs.metric == Metric::Tokens {
            for (color, title) in dates.colors.into_iter().zip(["输入", "输出", "缓存读写"])
            {
                nav = nav.child(swatch(color, title));
            }
        } else {
            nav = nav.child(swatch(
                dates.colors[0],
                if self.obs.metric == Metric::Cost {
                    "已上报费用"
                } else {
                    "活跃会话"
                },
            ));
        }
        nav
    }

    fn usage_day(&self, r: &Report, dates: &ChartRange, i: i64, cx: &Cx) -> Stateful<Div> {
        let days = dates.days();
        let day = dates.left + TimeDelta::days(i);
        let d = r.days.get(&day);
        let active = self.obs.day == Some(day);
        let bar = usage_bar(d, self.obs.metric, dates);
        let tick = if days <= 8 {
            short_date(day)
        } else if (i + 1) % 5 == 0 || i == 0 {
            day.format("%d").to_string()
        } else {
            String::new()
        };
        self.plain_button(("usage-day", i as usize), Act::Obs(Action::Day(day)), cx)
            .tooltip(day_hint(day, d, self.obs.metric))
            .h(px(116.) + Role::Key.line_height())
            .flex_col()
            .justify_end()
            .px_0()
            .min_w_0()
            .flex_1()
            .gap(px(3.))
            .rounded(px(4.))
            .when(active, |d| d.bg(palette::tint(GOLD, 15)))
            .hover(|d| d.bg(palette::tint(GOLD, 10)))
            .active(|d| d.bg(palette::tint(GOLD, 20)))
            .child(bar)
            .child(
                label(tick, MAIN, Role::Key)
                    .text_color(palette::accent(if active { GOLD } else { MUTED }))
                    .h(Role::Key.line_height())
                    .flex_none(),
            )
    }

    fn usage_chart(&self, r: &Report, dates: &ChartRange, cx: &Cx) -> Div {
        let peak = dates.peak;
        let baseline = Role::Key.line_height() + px(3.);
        let height = baseline + px(112.) + Role::Key.line_height() * 0.5;
        let mut graph = row()
            .relative()
            .w_full()
            .h(height)
            .items_end()
            .px(px(2.))
            .gap(px(2.));
        for i in 0..=4 {
            graph = graph.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(baseline + px(i as f32 * 28.))
                    .h(px(1.))
                    .bg(rgb(BORDER)),
            );
        }
        for i in 0..dates.days() {
            graph = graph.child(self.usage_day(r, dates, i, cx));
        }
        if peak == 0. {
            let hint = if self.obs.metric == Metric::Cost {
                "此时间段没有费用上报"
            } else if self.obs.metric == Metric::Tokens && r.period.sessions() > 0 {
                "此时间段没有 Token 上报"
            } else {
                "此时间段没有活动"
            };
            graph = graph.child(
                row()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(41.))
                    .justify_center()
                    .child(label(hint, SUB, Role::Hint).bg(rgb(SURFACE)).px(px(10.))),
            );
        }
        let mut chart = row().gap(px(7.)).h(height).w_full();
        if peak > 0. {
            let mut axis = col()
                .h(height)
                .pb(baseline - Role::Key.line_height() * 0.5)
                .justify_between();
            for i in (0..=4).rev() {
                let value = peak * i as f64 / 4.;
                let tick = match self.obs.metric {
                    Metric::Cost if peak < 0.04 => format!("${value:.4}"),
                    Metric::Cost => format!("${value:.2}"),
                    Metric::Sessions | Metric::Tokens if peak < 4. && value.fract() > 0. => {
                        String::new()
                    }
                    _ => number(value.round() as u64),
                };
                axis = axis.child(
                    label(tick, MAIN, Role::Key)
                        .text_color(palette::accent(MUTED))
                        .h(Role::Key.line_height())
                        .text_right(),
                );
            }
            chart = chart.child(axis.flex_shrink_0());
        }
        chart.child(graph.flex_1().min_w_0())
    }

    pub(super) fn obs_usage(&self, r: &Report, cx: &Cx) -> Div {
        let s = &r.period;
        let dates = ChartRange::new(r, &self.obs);
        let bottom = row()
            .gap(px(8.))
            .flex_wrap()
            .child(
                label(
                    tr!(
                        "输入 {0}   输出 {1}   读 {2}   写 {3}",
                        number(s.input),
                        number(s.output),
                        number(s.read),
                        number(s.write)
                    ),
                    SUB,
                    Role::Caption,
                )
                .whitespace_normal(),
            )
            .child(grow())
            .child(label(s.cost(), MAIN, Role::Number).flex_none());
        panel()
            .debug_selector(|| "observatory-usage".into())
            .min_w_0()
            .child(self.usage_title(cx))
            .child(usage_summary(s, self.obs.metric))
            .child(self.usage_range(r, &dates, cx).min_h(px(27.)))
            .child(self.usage_chart(r, &dates, cx))
            .child(bottom)
            .child(
                label(
                    if s.missing_cost && s.usd.is_some() {
                        "* 费用仅含已上报部分 · 点选日期查看模型明细"
                    } else {
                        "点选柱条或热力图，查看当日模型明细"
                    },
                    MUTED,
                    Role::Caption,
                )
                .whitespace_normal(),
            )
    }

    pub(super) fn day_detail(&self, r: &Report, day: NaiveDate, cx: &Cx) -> Div {
        let mut title = row()
            .gap(px(10.))
            .flex_wrap()
            .child(icon("grid", BLUE, 15.))
            .child(deck_title(tr!("{0}  ·  模型明细", display_date(day))));
        if let Some(s) = r.days.get(&day) {
            title = title.child(label(
                tr!("{0} 次会话 · {1} Token", s.sessions(), s.tokens()),
                SUB,
                Role::Hint,
            ));
        }
        let card = panel().child(title.child(grow()).child(self.glyph(
            "detail-x",
            "x",
            Act::Obs(Action::Day(day)),
            cx,
        )));
        if r.models.is_empty() {
            let text = if r.days.contains_key(&day) {
                "当日没有模型用量上报"
            } else {
                "当日无匹配的会话"
            };
            return card.child(label(text, SUB, Role::Hint));
        }
        // Keep exact amounts in the detail view. Allow the entire table to
        // scroll as a unit when either the amounts or the UI font are large.
        let headers =
            ["输入", "输出", "缓存读", "缓存写", "费用"].map(|title| title.ui_text().to_string());
        let mut columns = headers
            .each_ref()
            .map(|title| unicode_width::UnicodeWidthStr::width(title.as_str()).max(8));
        let rows = r
            .models
            .iter()
            .map(|(name, stats)| {
                let values = [
                    stats.input.to_string(),
                    stats.output.to_string(),
                    stats.read.to_string(),
                    stats.write.to_string(),
                    stats.cost(),
                ];
                for (width, value) in columns.iter_mut().zip(&values) {
                    *width = (*width).max(value.len());
                }
                (name.clone(), values)
            })
            .collect::<Vec<_>>();
        let widths = columns.map(|n| Role::Number.width_for(n));
        let name_width = Role::Body.width_for(16);
        let table_width = widths.iter().fold(name_width, |sum, w| sum + *w + px(10.));
        let line = |name: String, values: [String; 5], heading| {
            let (ink, title, amount) = if heading {
                (MUTED, Role::Badge, Role::Badge)
            } else {
                (MAIN, Role::Body, Role::Number)
            };
            let mut body = row()
                .min_w(table_width)
                .when(heading, |d| d.debug_selector(|| "obs-model-columns".into()))
                .gap(px(10.))
                .child(
                    label(name, ink, title)
                        .flex_1()
                        .min_w(name_width)
                        .truncate(),
                );
            for (value, width) in values.into_iter().zip(widths) {
                body = body.child(label(value, ink, amount).w(width).flex_none().text_right());
            }
            body
        };
        let mut table = col()
            .id("obs-model-table")
            .debug_selector(|| "obs-model-viewport".into())
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(10.))
            .child(line("模型 / Agent".ui_text().to_string(), headers, true));
        for (name, values) in rows {
            table = table.child(line(name, values, false));
        }
        card.child(table)
    }
}
