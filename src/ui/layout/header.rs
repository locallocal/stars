use super::*;

fn spark(values: Vec<f32>, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |a, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let mut path = PathBuilder::stroke(px(1.25));
            for (i, v) in values.iter().enumerate() {
                let pos = point(
                    a.left() + a.size.width * (i as f32 / (values.len() - 1) as f32),
                    a.bottom() - a.size.height * v.clamp(0.04, 0.96),
                );
                if i == 0 {
                    path.move_to(pos);
                } else {
                    path.line_to(pos);
                }
            }
            if let Ok(p) = path.build() {
                window.paint_path(p, rgb(color));
            }
        },
    )
    .w(px(31.))
    .h(px(13.))
    .flex_shrink_0()
}

impl Workspace {
    pub(super) fn header(&self, width: f32, cx: &Cx) -> impl IntoElement {
        let p = self.project.as_ref();
        let current = self.library.active();
        let (agent, tint, symbol) = if let Some(s) = current {
            let a = preset(&s.agent);
            (a.name, a.color, a.icon(14.).into_any_element())
        } else {
            ("Local", GOLD, icon("logo", GOLD, 14.).into_any_element())
        };
        let m = current.map(|s| &s.metrics);
        let model = m.map_or("", |m| m.model.as_str());
        let tokens = compact(m.map_or(0, |m| m.tokens));
        let cost = m
            .and_then(|m| m.cost_usd)
            .map_or("$ —".into(), |v| format!("${v:.2}"));
        let rate = m
            .and_then(|m| m.tps)
            .map_or("—".into(), |v| format!("{v:.1}"));
        let narrow = width < 950.;
        let left = row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(5.))
            .pl(px(if cfg!(target_os = "macos") { 82. } else { 12. }))
            .child(self.glyph("toggle-left", "sidebar", Act::ToggleSide, cx))
            .child(
                self.button("root-menu", Act::Modal(Dialog::Trees), cx)
                    .min_w_0()
                    .flex_shrink()
                    .gap(px(6.))
                    .child(
                        label(
                            p.map_or("项目".into(), |p| {
                                cut(&name(&p.root), if narrow { 10 } else { 19 })
                            }),
                            MAIN,
                            12.,
                        )
                        .truncate(),
                    )
                    .when(!narrow, |d| {
                        d.child(icon("branch", SUB, 13.)).child(
                            mono(p.map_or("—".into(), |p| cut(&p.branch, 20)), SUB, 11.).truncate(),
                        )
                    })
                    .child(icon("down", MUTED, 12.)),
            );
        let center = self
            .button("usage", Act::Modal(Dialog::Metrics), cx)
            .h(px(28.))
            .px(px(9.))
            .gap(px(8.))
            .rounded(px(7.))
            .bg(rgb(RAISED))
            .border_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(6.))
                    .overflow_hidden()
                    .w(px(if narrow { 89. } else { 166. }))
                    .flex_shrink_0()
                    .child(symbol)
                    .child(
                        label(
                            format!(
                                "{} · {}",
                                current
                                    .and_then(|s| self.hosts.name(s.id))
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| self.profile_label(
                                        current.map_or(self.profile, |s| s.link.profile)
                                    )),
                                if model.is_empty() { agent } else { model }
                            ),
                            tint,
                            12.,
                        )
                        .truncate(),
                    ),
            )
            .when(width >= 1260., |d| d.child(self.quota_strip()))
            .child(div().w(px(1.)).h(px(12.)).bg(rgb(LINE)))
            .child(
                mono(format!("{tokens:>6} tok"), SUB, 11.)
                    .w(px(72.))
                    .truncate(),
            )
            .when(!narrow, |b| {
                b.child(mono(cost, SUB, 11.).w(px(61.)).truncate())
            })
            .child(
                mono(format!("{rate:>5} t/s"), BLUE, 11.)
                    .w(px(65.))
                    .truncate(),
            );
        let (cpu, mem) = self.health.last().copied().unwrap_or_default();
        let right = row()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(6.))
            .pr(px(12.))
            .when(!self.layout.compact, |r| {
                r.child(mono(format!("CPU {cpu:>3.0}%"), SUB, 11.).w(px(57.)))
                    .child(spark(
                        self.health.iter().map(|(c, _)| *c / 100.).collect(),
                        GREEN,
                    ))
                    .child(
                        mono(format!("MEM {mem:>4.1}G"), SUB, 11.)
                            .w(px(74.))
                            .ml(px(7.))
                            .truncate(),
                    )
                    .child(spark(
                        self.health
                            .iter()
                            .map(|(_, m)| (*m / (mem * 1.7).max(1.)) as f32)
                            .collect(),
                        0x818cf8,
                    ))
            })
            .child(self.glyph("open-settings", "settings", settings::open(), cx))
            .child(self.glyph("help", "info", Act::Modal(Dialog::Info), cx))
            .child(self.glyph("toggle-right", "drawer", Act::ToggleDrawer, cx));
        row()
            .h(px(44.))
            .w_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_b_1()
            .border_color(rgb(BORDER))
            .window_control_area(WindowControlArea::Drag)
            .child(row().flex_1().min_w_0().child(left))
            .child(center)
            .child(row().flex_1().min_w_0().child(right))
    }
}
