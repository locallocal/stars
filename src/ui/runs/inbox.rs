use super::*;

fn inbox_item(item: &crate::runs::Signal) -> Div {
    let (color, name) = match item.kind.as_str() {
        "worker_done" => (GREEN, "已完成"),
        "gate" => (GOLD, "待审批"),
        "question" => (GOLD, "提问"),
        "failed" => (RED, "失败"),
        "rejected" => (RED, "驳回"),
        "approved" => (GREEN, "批准"),
        "heartbeat" => (BLUE, "进度"),
        "starting" => (SUB, "准备中"),
        "started" => (BLUE, "执行中"),
        "plan" => (GREEN, "计划"),
        "revision" => (GOLD, "补充"),
        "retry" => (BLUE, "重试"),
        "exited" => (SUB, "已退出"),
        _ => (SUB, ""),
    };
    let name = if name.is_empty() {
        SharedString::from(item.kind.clone())
    } else {
        name.ui_text()
    };
    col()
        .flex_shrink_0()
        .gap(px(3.))
        .pb(px(7.))
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(
            row()
                .gap(px(6.))
                .child(dot(color))
                .child(label(name, color, Role::Badge))
                .child(label(item.task.clone(), MAIN, Role::Code).truncate())
                .child(grow())
                .child(label(clock(item.time), MUTED, Role::Key)),
        )
        .child(
            div()
                .text_color(rgb(SUB))
                .typography(Role::Body)
                .child(item.body.clone()),
        )
}

impl Workspace {
    fn run_review(&self, r: &Run, p: &Review, cx: &Cx) -> Div {
        let mut head = row()
            .gap(px(8.))
            .child(icon("diff", GREEN, 15.))
            .child(deck_title("差异审查").truncate())
            .child(grow())
            .child(self.glyph(
                "run-patch-reload",
                "reload",
                Act::Runs(Action::Inspect(r.id, p.task.clone())),
                cx,
            ))
            .child(self.glyph("run-patch-close", "x", Act::Runs(Action::Back), cx));
        if let Some(id) = r.task(&p.task).and_then(|t| t.session) {
            head = head.child(
                self.button("run-annotate", Act::Runs(Action::Open(id, "diff")), cx)
                    .bg(rgb(LINE))
                    .child(label("展开", MAIN, Role::Body)),
            );
        }
        let mut patch = col()
            .id("run-patch")
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .bg(rgb(CODE))
            .rounded(px(6.))
            .p(px(7.));
        if p.lines.is_empty() {
            patch = patch.child(small("当前工作树没有待审阅改动"));
        }
        let line_height = Role::Code.line_height();
        let gutter = Role::Key.width_for(6) + px(8.);
        for (i, line) in p.lines.iter().enumerate() {
            let color = match line.chars().next() {
                Some('+') => GREEN,
                Some('-') => RED,
                Some('@') => BLUE,
                _ => SUB,
            };
            let mut ln = row().flex_shrink_0().gap(px(6.)).h(line_height);
            if let Some(mark) = p.marks.get(i).and_then(Option::as_ref) {
                ln = ln.child(
                    self.button(
                        ("run-line", i),
                        Act::Runs(Action::Annotate(mark.clone())),
                        cx,
                    )
                    .h(line_height)
                    .w(gutter)
                    .px(px(4.))
                    .bg(Hsla::from(rgb(NAV_ACCENT)).opacity(0.10))
                    .justify_end()
                    .child(label(
                        mark.anchor.line.to_string(),
                        NAV_ACCENT,
                        Role::Key,
                    )),
                );
            } else {
                ln = ln.child(div().w(gutter).flex_shrink_0());
            }
            patch = patch.child(ln.child(label(line.clone(), color, Role::Code).flex_shrink_0()));
        }
        card()
            .child(head)
            .child(small(format!("{} · {}", p.task, p.summary)))
            .child(patch)
    }

    pub(super) fn run_inbox(&self, r: &Run, cx: &Cx) -> Div {
        if let Some(p) = self.runs.review.as_ref().filter(|p| p.run == r.id) {
            return self.run_review(r, p, cx);
        }
        let mut list = col()
            .id(("run-inbox", r.id as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(7.));
        if r.inbox.is_empty() {
            list = list.child(small("等待执行 Agent 汇报进度、问题与结果"));
        }
        for item in r.inbox.iter().rev() {
            list = list.child(inbox_item(item));
        }
        card()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("chat", BLUE, 16.))
                    .child(deck_title("任务消息").truncate())
                    .child(grow())
                    .child(tag(r.inbox.len().to_string())),
            )
            .child(list)
    }
}
