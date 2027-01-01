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
            .flex_wrap()
            .gap(px(12.))
            .child(small(cut(&name(&r.root), 20)))
            .child(label(tr!("活跃 Agent {0}", active), BLUE, Role::Badge))
            .child(label(
                format!("{:02}:{:02}:{:02}", dt / 3600, dt / 60 % 60, dt % 60),
                SUB,
                Role::Number,
            ))
            .child(label(format!("{} tok", compact(total)), SUB, Role::Number))
            .child(label(
                usd.map_or_else(
                    || "费用未上报".ui_text().to_string(),
                    |v| format!("${v:.2}"),
                ),
                SUB,
                if usd.is_some() {
                    Role::Number
                } else {
                    Role::Hint
                },
            ))
            .child(grow())
            .child(small(tr!(
                "并发上限 {0} · {1}",
                r.parallel,
                self.profile_label(r.profile)
            )))
    }

    pub(super) fn run_header(&self, r: &Run, cx: &Cx) -> Div {
        let (status, color) = phase(r);
        let mut top = row()
            .gap(px(8.))
            .flex_wrap()
            .child(dot(color))
            .child(label(status, color, Role::Badge))
            .child(
                deck_title(format!("{} · {}", tr!("编排 #{0}", r.id), cut(&r.goal, 62)))
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        if !r.terminal() {
            let (action, text) = if r.mode == Mode::Live {
                (Control::Pause, "暂停任务调度")
            } else {
                (Control::Resume, "恢复任务调度")
            };
            top = top.child(
                self.page_secondary("run-toggle", Act::Runs(Action::Signal(r.id, action)), cx)
                    .child(label(text, MAIN, Role::Body)),
            );
            let stop = if self.runs.cancel {
                Action::Signal(r.id, Control::Cancel)
            } else {
                Action::CancelConfirm
            };
            top = top.child(
                self.page_secondary("run-stop", Act::Runs(stop), cx)
                    .child(label(
                        if self.runs.cancel {
                            "确认停止 · 保留终端"
                        } else {
                            "停止"
                        },
                        RED,
                        Role::Body,
                    )),
            );
        }
        card().flex_shrink_0().child(top).child(self.run_totals(r))
    }
}
