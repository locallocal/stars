use super::*;

const INPUT: u32 = 0x637d9e;

fn swatch(color: u32, title: &str) -> Div {
    row()
        .gap(px(5.))
        .child(div().size(px(7.)).rounded(px(2.)).bg(rgb(color)))
        .child(label(title.to_owned(), SUB, 11.))
}

struct ChartRange {
    left: NaiveDate,
    right: NaiveDate,
    peak: f64,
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
        }
    }

    fn days(&self) -> i64 {
        (self.right - self.left).num_days() + 1
    }
}

fn usage_summary(s: &Stats, metric: Metric) -> Div {
    let total = match metric {
        Metric::Cost => s.cost(),
        Metric::Sessions => format!("{} 次", s.sessions()),
        Metric::Tokens => format!("{} tok", number(s.tokens())),
    };
    row()
        .gap(px(11.))
        .child(mono(total, MAIN, 21.).font_weight(FontWeight::MEDIUM))
        .child(grow())
        .child(
            label(format!("缓存命中 {}", s.hit()), GREEN, 11.)
                .px(px(8.))
                .py(px(3.))
                .rounded(px(5.))
                .bg(rgb(0x112e2b)),
        )
}

fn usage_bar(d: Option<&Stats>, metric: Metric, peak: f64) -> Div {
    let mut bar = col()
        .justify_end()
        .h(px(113.))
        .w_full()
        .max_w(px(42.))
        .rounded_t(px(3.))
        .overflow_hidden();
    if let Some(v) = d
        && peak > 0.
    {
        let parts = match metric {
            Metric::Cost => vec![(v.metric(metric), GREEN)],
            Metric::Sessions => vec![(v.metric(metric), BLUE)],
            Metric::Tokens => vec![
                ((v.read + v.write) as f64, BLUE),
                (v.output as f64, GOLD),
                (v.input as f64, INPUT),
            ],
        };
        for (amount, color) in parts {
            if amount > 0. {
                bar = bar.child(
                    div()
                        .h(px((112. * amount / peak).max(1.) as f32))
                        .w_full()
                        .bg(rgb(color)),
                );
            }
        }
    }
    bar
}

impl Workspace {
    fn usage_title(&self, cx: &Cx) -> Div {
        let mut head = row()
            .gap(px(3.))
            .child(deck_title("每日用量"))
            .child(grow());
        for (k, metric) in Metric::ALL.into_iter().enumerate() {
            let on = self.obs.metric == metric;
            head = head.child(
                self.button(("obs-metric", k), Act::Obs(Action::Metric(metric)), cx)
                    .h(px(24.))
                    .px(px(8.))
                    .when(on, |d| d.bg(rgb(0x293347)))
                    .child(label(metric.title(), if on { MAIN } else { SUB }, 11.)),
            );
        }
        head
    }

    fn usage_range(&self, r: &Report, dates: &ChartRange, cx: &Cx) -> Div {
        let ChartRange { left, right, .. } = *dates;
        let range = format!("{} – {}", left.format("%m/%d"), right.format("%m/%d"));
        let mut nav = row().gap(px(5.)).child(label(range, SUB, 11.));
        if left > r.start {
            nav = nav.child(self.glyph("older", "back", Act::Obs(Action::Page(1)), cx));
        }
        if right < r.end {
            nav = nav.child(self.glyph("newer", "right", Act::Obs(Action::Page(-1)), cx));
        }
        nav = nav.child(grow());
        if self.obs.metric == Metric::Tokens {
            nav = nav
                .child(swatch(INPUT, "输入"))
                .child(swatch(GOLD, "输出"))
                .child(swatch(BLUE, "缓存读写"));
        } else {
            nav = nav.child(swatch(
                if self.obs.metric == Metric::Cost {
                    GREEN
                } else {
                    BLUE
                },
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
        let bar = usage_bar(d, self.obs.metric, dates.peak);
        let tick = if days <= 8 {
            day.format("%m/%d").to_string()
        } else if (i + 1) % 5 == 0 || i == 0 {
            day.format("%d").to_string()
        } else {
            String::new()
        };
        self.button(("usage-day", i as usize), Act::Obs(Action::Day(day)), cx)
            .h(px(138.))
            .flex_col()
            .justify_end()
            .px_0()
            .min_w_0()
            .flex_1()
            .gap(px(3.))
            .rounded(px(4.))
            .when(active, |d| d.bg(rgb(0x2d354a)))
            .child(bar)
            .child(
                mono(tick, if active { GOLD } else { MUTED }, 10.)
                    .line_height(px(18.))
                    .h(px(18.)),
            )
    }

    fn usage_chart(&self, r: &Report, dates: &ChartRange, cx: &Cx) -> Div {
        let peak = dates.peak;
        let mut graph = row()
            .relative()
            .w_full()
            .h(px(139.))
            .items_end()
            .px(px(2.))
            .gap(px(2.));
        for i in 0..=4 {
            graph = graph.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(21. + i as f32 * 28.))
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
                    .child(label(hint, SUB, 12.).bg(rgb(SURFACE)).px(px(10.))),
            );
        }
        let mut chart = row().gap(px(7.)).h(px(139.)).w_full();
        if peak > 0. {
            let mut axis = col().h(px(139.)).pb(px(15.)).justify_between();
            for i in (0..=4).rev() {
                let value = peak * i as f64 / 4.;
                let tick = match self.obs.metric {
                    Metric::Cost => format!("${value:.2}"),
                    Metric::Sessions if value.fract() > 0. => String::new(),
                    _ => number(value.round() as u64),
                };
                axis = axis.child(mono(tick, MUTED, 9.).line_height(px(12.)).text_right());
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
            .child(
                label(
                    format!(
                        "输入 {}   输出 {}   读 {}   写 {}",
                        number(s.input),
                        number(s.output),
                        number(s.read),
                        number(s.write)
                    ),
                    SUB,
                    11.,
                )
                .truncate(),
            )
            .child(grow())
            .child(mono(s.cost(), MAIN, 12.));
        panel()
            .flex_1()
            .min_w_0()
            .child(self.usage_title(cx))
            .child(usage_summary(s, self.obs.metric))
            .child(self.usage_range(r, &dates, cx).h(px(22.)))
            .child(self.usage_chart(r, &dates, cx))
            .child(bottom)
            .child(label(
                if s.missing_cost && s.usd.is_some() {
                    "* 费用仅含已上报部分 · 点选日期查看模型明细"
                } else {
                    "点选柱条或上方热力图，查看当日模型明细"
                },
                MUTED,
                11.,
            ))
    }

    pub(super) fn day_detail(&self, r: &Report, day: NaiveDate, cx: &Cx) -> Div {
        let mut title = row()
            .gap(px(10.))
            .child(icon("grid", BLUE, 15.))
            .child(deck_title(format!("{}  ·  模型明细", day)));
        if let Some(s) = r.days.get(&day) {
            title = title.child(label(
                format!("{} 次会话 · {} Token", s.sessions(), s.tokens()),
                SUB,
                12.,
            ));
        }
        let mut card = panel().child(title.child(grow()).child(self.glyph(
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
            return card.child(label(text, SUB, 12.));
        }
        let line = |name: String, values: [String; 5], color| {
            let mut body = row()
                .gap(px(10.))
                .child(label(name, color, 12.).min_w_0().truncate().flex_1());
            for value in values {
                body = body.child(mono(value, color, 11.).w(px(82.)).text_right().truncate());
            }
            body
        };
        card = card.child(line(
            "模型 / Agent".into(),
            ["输入", "输出", "缓存读", "缓存写", "费用"].map(String::from),
            MUTED,
        ));
        for (name, s) in &r.models {
            card = card.child(line(
                name.clone(),
                [
                    s.input.to_string(),
                    s.output.to_string(),
                    s.read.to_string(),
                    s.write.to_string(),
                    s.cost(),
                ],
                MAIN,
            ));
        }
        card
    }
}
