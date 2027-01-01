use super::*;

impl Workspace {
    pub(super) fn host_metrics(&self, id: Option<i64>) -> Div {
        let samples = self.hosts.samples.get(&id.unwrap_or_default());
        let series: Vec<(f32, f64)> = if id.is_none() {
            self.health
                .iter()
                .skip(self.health.len().saturating_sub(24))
                .map(|s| (s.cpu, s.memory_gb))
                .collect()
        } else {
            samples
                .into_iter()
                .flatten()
                .map(|s| (s.cpu, s.memory_gb))
                .collect()
        };
        if self.hosts.failures.contains_key(&id.unwrap_or_default()) || series.is_empty() {
            return row()
                .h(px(30.))
                .child(label("CPU  —      MEM  —", MUTED, Role::Number));
        }
        let (cpu, mem) = series[series.len() - 1];
        let graph = canvas(
            |_, _, _| (),
            move |area, _, window, _| {
                if series.len() < 2 {
                    return;
                }
                let mut path = PathBuilder::stroke(px(1.5));
                for (i, (cpu, _)) in series.iter().enumerate() {
                    let p = point(
                        area.left() + area.size.width * (i as f32 / (series.len() - 1) as f32),
                        area.bottom() - area.size.height * (cpu / 100.).clamp(0.03, 0.97),
                    );
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(GREEN))
                }
            },
        )
        .h(px(30.))
        .flex_1();
        let stamp = samples
            .and_then(|s| s.last())
            .and_then(|s| chrono::DateTime::from_timestamp(s.time, 0))
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
            });
        row()
            .gap(px(11.))
            .child(label(format!("CPU {cpu:.1}%"), MAIN, Role::Number))
            .child(label(format!("MEM {mem:.1} GB"), SUB, Role::Number))
            .child(graph)
            .when_some(stamp, |d, t| d.child(label(t, MUTED, Role::Key)))
    }

    fn fleet_target(&self, cfg: Option<&Config>, cx: &Cx) -> Stateful<Div> {
        let id = cfg.map(|c| c.id);
        let (status, tone) = self.host_status(id);
        let title = cfg.map_or_else(
            || {
                tr!(
                    "本机 {0}",
                    match std::env::consts::OS {
                        "macos" => "Mac",
                        "windows" => "Windows",
                        _ => "Linux",
                    }
                )
            },
            |c| c.name.clone(),
        );
        let active: Vec<_> = self.host_active(id).collect();
        let roots: HashSet<_> = active.iter().map(|s| &s.root).collect();
        let header = row()
            .gap(px(7.))
            .child(icon(
                if cfg.is_none() { "cpu" } else { "hosts" },
                cfg.map_or(GOLD, |c| ink(c.kind)),
                15.,
            ))
            .child(heading(title))
            .child(grow())
            .child(dot(tone))
            .child(label(status, tone, Role::Badge));
        self.button(
            ("fleet-target", id.unwrap_or_default() as usize),
            Act::Hosts(Action::Select(id)),
            cx,
        )
        .w((Role::Number.width_for(31) + px(75.)).max(px(315.)))
        .h_auto()
        .min_h(px(119.))
        .rounded(px(10.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .p(px(13.))
        .child(
            col()
                .min_w_0()
                .flex_1()
                .gap(px(10.))
                .child(header)
                .child(self.host_metrics(id))
                .child(
                    row()
                        .gap(px(6.))
                        .child(tag(cfg.map_or("本机", |c| c.kind.title())))
                        .child(grow())
                        .child(label(
                            tr!("工作目录 {0}  ·  会话 {1}", roots.len(), active.len()),
                            SUB,
                            Role::Caption,
                        ))
                        .child(icon("right", MUTED, 12.)),
                ),
        )
    }

    pub(in crate::ui) fn fleet_strip(&self, cx: &Cx) -> Div {
        let mut strip = row()
            .id("fleet-scroll")
            .overflow_x_scroll()
            .gap(px(12.))
            .w_full();
        for cfg in std::iter::once(None).chain(self.hosts.fleet.configs.iter().map(Some)) {
            strip = strip.child(self.fleet_target(cfg, cx));
        }
        col()
            .gap(px(10.))
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("hosts", BLUE, 16.))
                    .child(heading("主机舰队"))
                    .child(label("Constellation Fleet", MUTED, Role::Hint))
                    .child(grow())
                    .child(self.host_button(
                        "fleet-open",
                        Action::Select(None),
                        "管理运行目标",
                        BLUE,
                        cx,
                    )),
            )
            .child(strip)
    }
}
