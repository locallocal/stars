use super::*;

impl Workspace {
    pub(super) fn submit_run_address(&mut self, id: i64, text: String) {
        if self.layout.compact_runs
            || !self.runs.show_surface()
            || !self.runs.belongs(id)
            || self.runs.target != Some(id)
        {
            self.error = Some("预览目标已更改，请重新选择执行 Agent".ui_text().to_string());
        } else if text.is_empty() || text.chars().any(char::is_control) {
            self.error = Some("请输入单行本机地址或项目内路径".ui_text().to_string());
        } else {
            self.open_run_preview(id, text);
        }
    }

    pub(super) fn select_run_preview(&mut self, id: i64, edit: bool) {
        if !self.runs.belongs(id) || self.layout.compact_runs || !self.runs.show_surface() {
            return;
        }
        if self.run_preview.as_ref().is_some_and(|(sid, _)| *sid != id) {
            self.close_run_preview();
        }
        self.runs.target = Some(id);
        if edit {
            let value = self
                .run_preview
                .as_ref()
                .filter(|(sid, _)| *sid == id)
                .map(|(_, address)| address.clone())
                .unwrap_or_default();
            self.field(
                &"实时预览 · localhost:3000 或项目内路径".ui_text(),
                &value,
                Field::Runs(Action::SurfaceAddress(id)),
            );
        }
    }

    fn run_location(&self, session: i64, cx: &Cx) -> Stateful<Div> {
        let target = self
            .run_preview
            .as_ref()
            .filter(|(id, _)| *id == session)
            .map(|(_, url)| url.split(['?', '#']).next().unwrap_or_default().to_string());
        let open = target.is_some();
        self.button(
            "run-surface-address",
            Act::Runs(Action::SurfaceAddress(session)),
            cx,
        )
        .h((Role::Code.line_height() + px(4.)).max(px(25.)))
        .px(px(7.))
        .bg(rgb(CODE))
        .border_1()
        .border_color(rgb(LINE))
        .flex_1()
        .min_w_0()
        .child(
            label(
                target.unwrap_or_else(|| "打开页面".ui_text().to_string()),
                if open { MAIN } else { GOLD },
                if open { Role::Code } else { Role::Body },
            )
            .min_w_0()
            .flex_1()
            .truncate(),
        )
        .child(icon("open", SUB, 11.))
    }

    fn run_preview_panel(&self, r: &Run, cx: &Cx) -> Div {
        let mut choices = r
            .tasks
            .iter()
            .filter_map(|t| t.session.map(|id| (id, t)))
            .filter(|(id, _)| self.library.items.iter().any(|s| s.id == *id))
            .collect::<Vec<_>>();
        choices.sort_by_key(|(_, t)| t.coordinator());
        let selected = self
            .run_preview
            .as_ref()
            .map(|(id, _)| *id)
            .or(self.runs.target)
            .or_else(|| self.runs.visible().first().copied());
        let index = choices
            .iter()
            .position(|(id, _)| Some(*id) == selected)
            .unwrap_or(0);
        let mut head = row()
            .gap(px(6.))
            .flex_shrink_0()
            .child(icon("browser", BLUE, 14.))
            .child(label("实时预览", MAIN, Role::Heading).truncate());
        if let Some(&(session, task)) = choices.get(index) {
            let key = cut(&task.spec.id, 10);
            if choices.len() > 1 {
                let next = choices[(index + 1) % choices.len()].0;
                head = head.child(
                    self.button(
                        "run-surface-target",
                        Act::Runs(Action::SurfaceTarget(next)),
                        cx,
                    )
                    .h((Role::Code.line_height() + px(4.)).max(px(24.)))
                    .px(px(6.))
                    .gap(px(4.))
                    .bg(rgb(RAISED))
                    .max_w(relative(0.34))
                    .child(label(key, BLUE, Role::Code).truncate())
                    .child(icon("right", BLUE, 11.)),
                );
            } else {
                head = head.child(tag(key));
            }
            head = head.child(self.run_location(session, cx));
        }
        if self.run_preview.is_some() {
            head = head.child(self.glyph(
                "run-surface-close",
                "x",
                Act::Runs(Action::SurfaceClose),
                cx,
            ));
        }
        right_column(card(), false)
            .p(px(10.))
            .gap(px(8.))
            .child(head)
            .child(self.run_surface(cx))
    }

    fn run_monitor(&self, t: &Task, id: i64, i: usize, dock: bool, cx: &Cx) -> Div {
        let a = self.execution_target(&t.spec.agent).0;
        let top = row()
            .gap(px(6.))
            .flex_wrap()
            .child(a.icon(16.))
            .child(label(t.spec.id.clone(), MAIN, Role::Code).truncate())
            .child(grow())
            .child(
                self.button(
                    ("run-preview", i),
                    Act::Runs(if dock {
                        Action::SurfaceAddress(id)
                    } else {
                        Action::Open(id, "browser")
                    }),
                    cx,
                )
                .h((Role::Body.line_height() + px(4.)).max(px(25.)))
                .px(px(5.))
                .child(icon("browser", BLUE, 13.))
                .child(label("预览", BLUE, Role::Body)),
            )
            .child(
                self.button(
                    ("run-takeover", i),
                    Act::Runs(Action::Open(id, "terminal")),
                    cx,
                )
                .bg(rgb(LINE))
                .h((Role::Body.line_height() + px(4.)).max(px(25.)))
                .child(label("打开终端", MAIN, Role::Emphasis)),
            )
            .child(
                self.button(("run-max", i), Act::Runs(Action::Enlarge(id)), cx)
                    .size(px(24.))
                    .px_0()
                    .justify_center()
                    .child(icon(
                        if self.runs.full.is_some() {
                            "split"
                        } else {
                            "max"
                        },
                        SUB,
                        14.,
                    )),
            );
        let mut panel = card().flex_1().p(px(10.)).child(top);
        if self
            .library
            .items
            .iter()
            .any(|s| s.id == id && s.pid.is_some())
        {
            panel = panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.monitor(id, cx)),
            );
        } else {
            panel = panel.child(
                col()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .bg(rgb(CODE))
                    .child(small("终端已离线，可在会话中查看历史")),
            );
        }
        panel.child(
            row()
                .gap(px(6.))
                .child(icon("branch", SUB, 12.))
                .child(label(t.branch.clone(), SUB, Role::Code).truncate())
                .child(grow())
                .child(label(format!("#{id} · {}", a.name), MUTED, Role::Key)),
        )
    }

    pub(super) fn run_terminals(&self, r: &Run, stacked: bool, cx: &Cx) -> Div {
        let ids = self.runs.visible();
        let dock = !self.layout.compact_runs && self.runs.show_surface();
        let height = px(if self.runs.full.is_some() { 475. } else { 254. });
        let mut panes = div()
            .flex()
            .flex_shrink_0()
            .gap(px(deck::GAP))
            .when(stacked, |d| d.flex_col())
            .when(!stacked, |d| d.h(height));
        if ids.is_empty() {
            return card()
                .flex_shrink_0()
                .h(px(108.))
                .items_center()
                .justify_center()
                .child(icon("terminal", MUTED, 19.))
                .child(small(if r.terminal() {
                    "没有关联终端"
                } else {
                    "工作树与会话就绪后，将在此显示实时终端"
                }));
        }
        for (i, id) in ids.into_iter().enumerate() {
            let Some(t) = r.tasks.iter().find(|t| t.session == Some(id)) else {
                continue;
            };
            panes = panes.child(
                self.run_monitor(t, id, i, dock, cx)
                    .when(stacked, |d| d.flex_none().h(height)),
            );
        }
        if dock {
            panes = panes.child(self.run_preview_panel(r, cx));
        }
        panes
    }
}
