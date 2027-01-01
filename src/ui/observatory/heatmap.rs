use super::*;

struct Calendar {
    start: NaiveDate,
    first_monday: NaiveDate,
    peak: f64,
    colors: [palette::Heat; 7],
}

impl Calendar {
    fn new(report: &Report, metric: Metric) -> Self {
        // Padding to a complete week must not change the annual scale or
        // include days outside the 365-day summary.
        let start = report.today - TimeDelta::days(364);
        Self {
            start,
            first_monday: start - TimeDelta::days(start.weekday().num_days_from_monday().into()),
            peak: report.peak(start, report.today, metric),
            colors: palette::heat(metric),
        }
    }

    fn cell(&self, value: f64) -> palette::Heat {
        let level = if value > 0. && self.peak > 0. {
            (value / self.peak)
                .sqrt()
                .mul_add(5., 1.)
                .round()
                .clamp(1., 6.) as usize
        } else {
            0
        };
        self.colors[level]
    }

    fn legend(&self) -> Div {
        let mut scale = row().gap(px(3.)).child(label("少", SUB, Role::Caption));
        for cell in self.colors {
            scale = scale.child(div().size(px(9.)).rounded(px(2.)).bg(cell.fill));
        }
        scale.child(label("多", SUB, Role::Caption))
    }
}

// Every other weekday carries a label. Keep its baseline aligned with
// the cell center as the interface font grows.
fn day_height() -> Pixels {
    (Role::Caption.line_height() * 0.5 + px(1.))
        .ceil()
        .max(px(11.))
}

fn coverage_symbol(mark: &str, color: Rgba) -> AnyElement {
    if mark == "·" {
        return div()
            .size(px(3.))
            .rounded_full()
            .bg(color)
            .into_any_element();
    }
    canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let mut path = PathBuilder::stroke(px(1.2));
            path.move_to(point(b.left(), b.bottom()));
            path.line_to(point(b.right(), b.top()));
            if let Ok(line) = path.build() {
                win.paint_path(line, color);
            }
        },
    )
    .w(relative(0.56))
    .h(relative(0.66))
    .into_any_element()
}

fn heat_kpis(r: &Report, stacked: bool) -> Div {
    let mut kpis = if stacked {
        col().w(Role::Number.width_for(24)).flex_none().gap(px(11.))
    } else {
        row().w_full().gap(px(15.))
    };
    for (i, (value, label_text)) in r
        .period
        .kpis()
        .into_iter()
        .zip(["平均响应", "成功率", "峰值并发"])
        .enumerate()
    {
        kpis = kpis.child(
            row()
                .min_w_0()
                .when(!stacked, |item| item.flex_1())
                .gap(px(7.))
                .child(
                    label(label_text, SUB, Role::Caption)
                        .debug_selector(move || format!("obs-kpi-{i}"))
                        .min_w_0()
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(
                    label(value, MAIN, Role::Number)
                        .text_color(palette::accent([MAIN, GREEN, BLUE][i]))
                        .flex_none()
                        .text_right(),
                ),
        );
    }
    kpis
}

impl Workspace {
    fn heat_day(&self, r: &Report, calendar: &Calendar, date: NaiveDate, cx: &Cx) -> AnyElement {
        if date < calendar.start || date > r.today {
            return div().h(day_height()).w_full().into_any_element();
        }
        let stats = r.days.get(&date);
        let value = stats.map_or(0., |d| d.metric(self.obs.metric));
        let cell = calendar.cell(value);
        let selected = self.obs.day == Some(date);
        self.plain_button(
            ("obs-date", date.num_days_from_ce() as usize),
            Act::Obs(Action::Day(date)),
            cx,
        )
        .tooltip(usage::day_hint(date, stats, self.obs.metric))
        .p_0()
        .w_full()
        .h(day_height())
        .justify_center()
        .rounded(px(2.))
        .bg(cell.fill)
        .border_1()
        .border_color(if selected { cell.mark } else { cell.fill })
        .hover(move |b| b.border_color(cell.mark))
        .when_some(stats.and_then(Stats::coverage_mark), |c, mark| {
            c.child(coverage_symbol(mark, cell.mark))
        })
        .into_any_element()
    }

    fn heat_grid(&self, r: &Report, calendar: &Calendar, cx: &Cx) -> Div {
        let mut grid = row()
            .debug_selector(|| "observatory-calendar".into())
            .items_end()
            .gap(px(2.))
            .flex_1()
            .min_w_0();
        let muted = palette::accent(MUTED);
        let mut names = col().gap(px(2.)).mr(px(3.)).flex_none();
        for n in ["一", "", "三", "", "五", "", "日"] {
            names = names.child(
                row()
                    .h(day_height())
                    .child(label(n, MAIN, Role::Caption).text_color(muted)),
            );
        }
        grid = grid.child(names);
        for week in 0..53 {
            let mut column = col().flex_1().min_w_0().gap(px(2.));
            let monday = calendar.first_monday + TimeDelta::weeks(week);
            // A two-digit month spans more than one week in a compact view.
            column = column.child(div().relative().h(Role::Key.line_height()).when(
                monday.day() <= 7 && week < 52,
                |slot| {
                    slot.child(
                        label(monday.format("%m").to_string(), MAIN, Role::Key)
                            .text_color(muted)
                            .absolute()
                            .left_0()
                            .top_0(),
                    )
                },
            ));
            for i in 0..7 {
                let date = monday + TimeDelta::days(i);
                column = column.child(self.heat_day(r, calendar, date, cx));
            }
            grid = grid.child(column);
        }
        grid
    }

    pub(super) fn heatmap(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let calendar = Calendar::new(r, self.obs.metric);
        let beside = px(width) > px(786.) + Role::Number.width_for(24);
        let line = row().gap(px(18.)).child(self.heat_grid(r, &calendar, cx));
        let kpis = heat_kpis(r, beside);
        let mut card = panel().child(
            row()
                .flex_wrap()
                .gap(px(9.))
                .child(icon("activity", BLUE, 16.))
                .child(deck_title("年度活动热力图"))
                .child(label(
                    tr!("近一年活跃 {0} 天", r.active_days),
                    SUB,
                    Role::Hint,
                ))
                .child(grow())
                .child(
                    label(
                        tr!(
                            "按 {0} 着色    / 缺失    · 部分采集",
                            self.obs.metric.title().ui_text()
                        ),
                        SUB,
                        Role::Caption,
                    )
                    .whitespace_normal(),
                )
                .child(calendar.legend()),
        );
        if beside {
            card = card.child(line.child(kpis));
        } else {
            card = card.child(line).child(kpis);
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use super::{Bucket, Calendar, Metric, NaiveDate, Report, State, TimeDelta};

    #[test]
    fn padded_dates_do_not_distort_the_annual_peak() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 4).unwrap();
        let buckets = [(365, 90_000), (364, 25), (0, 50)].map(|(ago, input)| Bucket {
            day: (today - TimeDelta::days(ago)).to_string(),
            input,
            ..Default::default()
        });
        let report = Report::new(&buckets, &State::default(), today);
        let grid = Calendar::new(&report, Metric::Tokens);
        assert!(grid.first_monday < grid.start);
        assert_eq!(grid.peak, 50.);
        assert_eq!(grid.cell(0.).fill, grid.colors[0].fill);
        assert_eq!(grid.cell(grid.peak).fill, grid.colors[6].fill);
    }
}
