use super::*;

const HEAT: [u32; 7] = [
    0x20293b, 0x15404f, 0x146579, 0x1593a2, 0x26beb4, 0x87caa6, 0xf5ad37,
];
fn heat_legend(r: &Report) -> Div {
    let mut legend = row().gap(px(3.)).child(label("少", MUTED, 10.));
    for color in HEAT {
        legend = legend.child(div().size(px(9.)).rounded(px(2.)).bg(rgb(color)));
    }
    legend = legend.child(label("多", MUTED, 10.));
    col()
        .gap(px(9.))
        .child(deck_title("年度活跃度"))
        .child(mono(format!("{} 天", r.active_days), MAIN, 24.).font_weight(FontWeight::MEDIUM))
        .child(legend)
}

fn heat_kpis(r: &Report, width: f32) -> Div {
    let mut kpis = if width > 950. {
        col().w(px(163.)).gap(px(11.))
    } else {
        row().w_full().gap(px(15.))
    };
    for (i, (value, label_text)) in r
        .period
        .kpis()
        .iter()
        .zip(["平均响应", "成功率", "峰值并发"])
        .enumerate()
    {
        kpis = kpis.child(
            row()
                .flex_1()
                .gap(px(7.))
                .child(label(label_text, SUB, 11.))
                .child(grow())
                .child(mono(value.clone(), [MAIN, GREEN, BLUE][i], 13.)),
        );
    }
    kpis
}

impl Workspace {
    fn heat_day(
        &self,
        r: &Report,
        date: NaiveDate,
        index: usize,
        peak: f64,
        cx: &Cx,
    ) -> AnyElement {
        let s = r.days.get(&date);
        let value = s.map_or(0., |d| d.metric(self.obs.metric));
        let level = if value <= 0. {
            0
        } else {
            (value / peak).sqrt().mul_add(5., 1.).round().clamp(1., 6.) as usize
        };
        let mut cell = div()
            .relative()
            .h(px(11.))
            .w_full()
            .rounded(px(2.))
            .bg(rgb(if date > r.today { SURFACE } else { HEAT[level] }));
        if let Some(d) = s {
            if let Some(mark) = d.coverage_mark() {
                cell = cell.child(label(mark, MAIN, 10.).line_height(px(10.)).text_center());
            }
            cell = cell.when(self.obs.day == Some(date), |c| {
                c.border_1().border_color(rgb(MAIN))
            });
        }
        if date <= r.today {
            let element = self
                .button(("obs-date", index), Act::Obs(Action::Day(date)), cx)
                .p_0()
                .w_full()
                .h(px(11.))
                .rounded(px(2.))
                .child(cell.hover(|b| b.opacity(0.55)));
            element.into_any_element()
        } else {
            cell.into_any_element()
        }
    }

    fn heat_grid(&self, r: &Report, cx: &Cx) -> Div {
        let today = r.today;
        let first = today - TimeDelta::days(364 + today.weekday().num_days_from_monday() as i64);
        let peak = r.peak(first, today, self.obs.metric);
        let mut grid = row().items_end().gap(px(2.)).flex_1().min_w_0();
        let mut names = col().gap(px(2.)).mr(px(3.));
        for n in ["一", "", "三", "", "五", "", "日"] {
            names = names.child(label(n, MUTED, 9.).h(px(11.)).line_height(px(11.)));
        }
        grid = grid.child(names);
        for week in 0..53 {
            let mut column = col().flex_1().min_w_0().gap(px(2.));
            let monday = first + TimeDelta::weeks(week);
            let month = if (1..=7).contains(&monday.day()) && week < 52 {
                monday.format("%m").to_string()
            } else {
                String::new()
            };
            column = column.child(mono(month, MUTED, 9.).h(px(14.)).line_height(px(14.)));
            for i in 0..7 {
                let date = monday + TimeDelta::days(i);
                column = column.child(self.heat_day(r, date, (week * 7 + i) as usize, peak, cx));
            }
            grid = grid.child(column);
        }
        grid
    }

    pub(super) fn heatmap(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let line = row()
            .gap(px(18.))
            .when(width > 1110., |d| d.child(heat_legend(r)))
            .child(self.heat_grid(r, cx));
        let kpis = heat_kpis(r, width);
        let mut card = panel().child(
            row()
                .gap(px(8.))
                .child(icon("activity", BLUE, 16.))
                .child(deck_title("Every orbit recorded"))
                .when(width <= 1110., |d| {
                    d.child(label(format!("近一年活跃 {} 天", r.active_days), SUB, 11.))
                })
                .child(grow())
                .child(label(
                    format!(
                        "按 {} 着色    / 缺失    · 部分采集",
                        self.obs.metric.title()
                    ),
                    MUTED,
                    11.,
                )),
        );
        if width > 950. {
            card = card.child(line.child(kpis));
        } else {
            card = card.child(line).child(kpis);
        }
        card
    }
}
