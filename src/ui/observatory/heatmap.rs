use super::*;

const HEAT: [u32; 7] = [
    0x20293b, 0x15404f, 0x146579, 0x1593a2, 0x26beb4, 0x87caa6, 0xf5ad37,
];
// Every other weekday carries a label. Keep its baseline aligned with
// the cell center as the interface font grows.
fn day_height() -> Pixels {
    (Role::Caption.line_height() * 0.5 + px(1.))
        .ceil()
        .max(px(11.))
}

fn coverage_symbol(mark: &str) -> AnyElement {
    if mark == "·" {
        return div()
            .size(px(3.))
            .rounded_full()
            .bg(rgb(MAIN))
            .into_any_element();
    }
    canvas(
        |_, _, _| (),
        |b, _, win, _| {
            let mut path = PathBuilder::stroke(px(1.2));
            path.move_to(point(b.left(), b.bottom()));
            path.line_to(point(b.right(), b.top()));
            if let Ok(line) = path.build() {
                win.paint_path(line, rgb(MAIN));
            }
        },
    )
    .w(relative(0.56))
    .h(relative(0.66))
    .into_any_element()
}

fn heat_legend(r: &Report) -> Div {
    let active = if r.active_days == 1 {
        "1 天".ui_text().to_string()
    } else {
        tr!("{0} 天", r.active_days)
    };
    let mut legend = row().gap(px(3.)).child(label("少", MUTED, Role::Caption));
    for color in HEAT {
        legend = legend.child(div().size(px(9.)).rounded(px(2.)).bg(rgb(color)));
    }
    legend = legend.child(label("多", MUTED, Role::Caption));
    col()
        .gap(px(9.))
        .child(deck_title("年度活跃度"))
        .child(label(active, MAIN, Role::Metric))
        .child(legend)
}

fn heat_kpis(r: &Report, stacked: bool) -> Div {
    let mut kpis = if stacked {
        col().min_w(Role::Number.width_for(21)).gap(px(11.))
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
                .when(!stacked, |item| item.flex_1())
                .gap(px(7.))
                .child(
                    label(label_text, SUB, Role::Caption)
                        .min_w_0()
                        .whitespace_normal(),
                )
                .child(grow())
                .child(
                    label(value.clone(), [MAIN, GREEN, BLUE][i], Role::Number)
                        .flex_none()
                        .text_right(),
                ),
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
        let mut cell = row()
            .justify_center()
            .h(day_height())
            .w_full()
            .rounded(px(2.))
            .bg(rgb(if date > r.today { SURFACE } else { HEAT[level] }));
        if let Some(d) = s {
            if let Some(mark) = d.coverage_mark() {
                cell = cell.child(coverage_symbol(mark));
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
                .h(day_height())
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
        let mut grid = row()
            .debug_selector(|| "observatory-calendar".into())
            .items_end()
            .gap(px(2.))
            .flex_1()
            .min_w_0();
        let mut names = col().gap(px(2.)).mr(px(3.)).flex_none();
        for n in ["一", "", "三", "", "五", "", "日"] {
            names = names.child(row().h(day_height()).child(label(n, MUTED, Role::Caption)));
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
            // A two-digit month spans more than one week in a compact view.
            column = column.child(
                div()
                    .relative()
                    .h(Role::Key.line_height())
                    .when(!month.is_empty(), |slot| {
                        slot.child(label(month, MUTED, Role::Key).absolute().left_0().top_0())
                    }),
            );
            for i in 0..7 {
                let date = monday + TimeDelta::days(i);
                column = column.child(self.heat_day(r, date, (week * 7 + i) as usize, peak, cx));
            }
            grid = grid.child(column);
        }
        grid
    }

    pub(super) fn heatmap(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let beside = px(width) > px(786.) + Role::Number.width_for(21);
        let legend = px(width) > px(852.) + Role::Number.width_for(21) + Role::Metric.width_for(7);
        let line = row()
            .gap(px(18.))
            .when(legend, |d| d.child(heat_legend(r)))
            .child(self.heat_grid(r, cx));
        let kpis = heat_kpis(r, beside);
        let mut card = panel().child(
            row()
                .flex_wrap()
                .gap(px(8.))
                .child(icon("activity", BLUE, 16.))
                .child(deck_title("年度活动热力图"))
                .when(!legend, |d| {
                    d.child(label(
                        tr!("近一年活跃 {0} 天", r.active_days),
                        SUB,
                        Role::Hint,
                    ))
                })
                .child(grow())
                .child(label(
                    tr!(
                        "按 {0} 着色    / 缺失    · 部分采集",
                        self.obs.metric.title().ui_text()
                    ),
                    MUTED,
                    Role::Caption,
                )),
        );
        if beside {
            card = card.child(line.child(kpis));
        } else {
            card = card.child(line).child(kpis);
        }
        card
    }
}
