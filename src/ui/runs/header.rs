use super::*;

impl Workspace {
    fn run_totals(&self, r: &Run) -> Div {
        let sessions = self
            .library
            .items
            .iter()
            .filter(|s| r.tasks.iter().any(|t| t.session == Some(s.id)));
        let mut total = 0;
        let mut usd = None;
        let mut active = 0;
        for s in sessions {
            total += s.metrics.tokens;
            if let Some(cost) = s.metrics.cost_usd {
                *usd.get_or_insert(0.) += cost;
            }
            if s.pid.is_some() {
                active += 1;
            }
        }
        let ended = if r.terminal() {
            r.updated
        } else {
            Local::now().timestamp()
        };
        let dt = (ended - r.created).max(0);
        row()
            .gap(px(12.))
            .child(small(cut(&name(&r.root), 20)))
            .child(mono(format!("{} Agents Active", active), BLUE, 11.))
            .child(mono(
                format!("{:02}:{:02}:{:02}", dt / 3600, dt / 60 % 60, dt % 60),
                SUB,
                11.,
            ))
            .child(mono(format!("{} tok", compact(total)), SUB, 11.))
            .child(mono(
                usd.map_or_else(|| "费用未上报".into(), |v| format!("${v:.2}")),
                SUB,
                11.,
            ))
            .child(grow())
            .child(small(format!(
                "并发上限 {} · {}",
                r.parallel,
                self.profile_label(r.profile)
            )))
    }

    pub(super) fn run_header(&self, r: &Run, cx: &Cx) -> Div {
        let (status, color) = phase(r);
        let mut top = row()
            .gap(px(8.))
            .child(dot(color))
            .child(mono(status, color, 12.))
            .child(
                deck_title(format!("Run #{} · {}", r.id, cut(&r.goal, 62)))
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        if !r.terminal() {
            let (action, text) = if r.mode == Mode::Live {
                (Control::Pause, "暂停调度")
            } else {
                (Control::Resume, "恢复调度")
            };
            top = top.child(
                self.button("run-toggle", Act::Runs(Action::Signal(r.id, action)), cx)
                    .bg(rgb(LINE))
                    .child(label(text, MAIN, 12.)),
            );
            let stop = if self.runs.cancel {
                Action::Signal(r.id, Control::Cancel)
            } else {
                Action::CancelConfirm
            };
            top = top.child(self.button("run-stop", Act::Runs(stop), cx).child(label(
                if self.runs.cancel {
                    "确认停止 · 保留终端"
                } else {
                    "停止"
                },
                RED,
                12.,
            )));
        }
        card().flex_shrink_0().child(top).child(self.run_totals(r))
    }
}
