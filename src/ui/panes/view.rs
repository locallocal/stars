//! Recursively lay out the split tree and render each visible session.
use super::*;

impl Workspace {
    pub(in crate::ui) fn tiling(&self, w: f32, h: f32, cx: &Cx) -> AnyElement {
        if self.panes.zoom {
            self.leaf(self.library.current, w, h, cx)
        } else {
            self.tile(&self.panes.root, w, h, cx)
        }
    }
    fn tile(&self, tree: &Tree, w: f32, h: f32, cx: &Cx) -> AnyElement {
        let Tree::Pair {
            vertical,
            ratio,
            bounds,
            a,
            b,
        } = tree
        else {
            return self.leaf(tree.first(), w, h, cx);
        };
        let vertical = *vertical;
        let extent = (if vertical { h } else { w } - 6.).max(0.);
        let min: f32 = if vertical { 145. } else { 205. };
        let min = min.min(extent / 2.);
        let first = (extent * ratio.get()).clamp(min, extent - min);
        let (left, right) = if vertical {
            (
                self.tile(a, w, first, cx),
                self.tile(b, w, extent - first, cx),
            )
        } else {
            (
                self.tile(a, first, h, cx),
                self.tile(b, extent - first, h, cx),
            )
        };
        let measure = bounds.clone();
        let drag = bounds.clone();
        let ratio = ratio.clone();
        let handle = div()
            .id(("divider", Rc::as_ptr(&ratio) as usize))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .when(vertical, |el| el.h(px(6.)).w_full().cursor_row_resize())
            .when(!vertical, |el| el.w(px(6.)).h_full().cursor_col_resize())
            .hover(|s| s.bg(rgb(0x1a566d)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, _, _, cx| {
                    ws.panes.resizing = Some(DragDivider {
                        vertical,
                        bounds: drag.get(),
                        ratio: ratio.clone(),
                    });
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .bg(rgb(LINE))
                    .when(vertical, |el| el.w_full().h(px(1.)))
                    .when(!vertical, |el| el.h_full().w(px(1.))),
            );
        div()
            .flex()
            .relative()
            .size_full()
            .overflow_hidden()
            .when(vertical, |d| d.flex_col())
            .child(
                canvas(|_, _, _| (), move |b, _, _, _| measure.set(b))
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .when(vertical, |d| d.w_full().h(px(first)))
                    .when(!vertical, |d| d.h_full().w(px(first)))
                    .child(left),
            )
            .child(handle)
            .child(
                div()
                    .min_w_0()
                    .min_h_0()
                    .flex_1()
                    .overflow_hidden()
                    .when(vertical, |d| d.w_full())
                    .when(!vertical, |d| d.h_full())
                    .child(right),
            )
            .into_any_element()
    }
    fn background_view(&self, id: i64, h: f32, cx: &Cx) -> AnyElement {
        if let Some((preview, _)) = self.inspector.pinned.get(&id) {
            let mut lines = col().size_full().gap(px(2.)).overflow_hidden().child(
                row()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .mb(px(8.))
                    .child(icon(if preview.diff { "diff" } else { "files" }, GOLD, 13.))
                    .child(label(preview.path.clone(), SUB, Role::Code).truncate()),
            );
            let pitch = Role::Code.line_height() + px(2.);
            let visible = (h / f32::from(pitch)).ceil() as usize;
            for (i, line) in preview.lines.iter().take(visible).enumerate() {
                let color = if preview.diff && line.starts_with('+') {
                    GREEN
                } else if preview.diff && line.starts_with('-') {
                    RED
                } else {
                    SUB
                };
                lines = lines.child(preview.source_line(i, None, color, false));
            }
            return lines.into_any_element();
        }
        if self.library.items.iter().any(|s| s.id == id && s.link.chat)
            && let Some(feed) = self.library.feeds.get(&id)
        {
            let msgs = feed.previews().rev().take(10).collect::<Vec<_>>();
            if !msgs.is_empty() {
                let mut cards = col()
                    .size_full()
                    .overflow_hidden()
                    .gap(px(8.))
                    .justify_end();
                for m in msgs.into_iter().rev() {
                    let (name, tint) = match m.role.as_str() {
                        "user" => ("你", GOLD),
                        "assistant" => ("Agent", BLUE),
                        "approval" => ("等待确认", GOLD),
                        _ => ("事件", SUB),
                    };
                    cards = cards.child(
                        col()
                            .p(px(9.))
                            .gap(px(4.))
                            .rounded(px(8.))
                            .bg(rgb(SURFACE))
                            .flex_shrink_0()
                            .child(label(name, tint, Role::Badge))
                            .child(
                                div()
                                    .text_color(rgb(MAIN))
                                    .typography(if matches!(m.role.as_str(), "tool" | "diff") {
                                        Role::Code
                                    } else {
                                        Role::Body
                                    })
                                    .child(cut(&m.text, 166)),
                            ),
                    );
                }
                return cards.into_any_element();
            }
        }
        self.monitor(id, cx)
    }
    fn leaf(&self, id: Option<i64>, w: f32, h: f32, cx: &Cx) -> AnyElement {
        let current = id == self.library.current;
        let body = if current {
            self.viewport(w, h, cx).w_full().into_any_element()
        } else if let Some(id) = id {
            let s = self.library.items.iter().find(|s| s.id == id);
            let p = preset(s.map_or("shell", |s| s.agent.as_str()));
            col()
                .size_full()
                .overflow_hidden()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |ws, _, win, cx| ws.apply(Act::Session(id), win, cx)),
                )
                .child(
                    row()
                        .h(px(37.))
                        .px(px(12.))
                        .flex_shrink_0()
                        .gap(px(6.))
                        .bg(self.background_options().surface(SIDE))
                        .child(self.tab_handle(id, p).min_w_0().child(p.icon(14.)).child(
                            label(format!("{}  #{id}", p.name), MAIN, Role::Emphasis).truncate(),
                        ))
                        .child(grow())
                        .child(
                            label(
                                s.map_or_else(String::new, |s| cut(&name(&s.root), 17)),
                                MUTED,
                                Role::Caption,
                            )
                            .min_w_0()
                            .truncate(),
                        ),
                )
                .child(
                    div()
                        .min_h_0()
                        .flex_1()
                        .p(px(8.))
                        .bg(rgb(CODE))
                        .child(self.background_view(id, h, cx)),
                )
                .into_any_element()
        } else {
            col()
                .size_full()
                .justify_center()
                .items_center()
                .child(
                    self.button("blank-tile", Act::New, cx)
                        .tooltip(layout::hint("快速启动 Agent".into(), None))
                        .child(icon("plus", GOLD, 16.))
                        .child(label("选择会话", MAIN, Role::Body)),
                )
                .into_any_element()
        };
        div()
            .id(("tile", id.unwrap_or_default() as usize))
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .when(current && self.panes.multi(), |d| {
                d.border_1().border_color(rgb(0x246581))
            })
            .on_drag_move(cx.listener(move |ws, ev: &DragMoveEvent<Tab>, _, cx| {
                if ev.bounds.contains(&ev.event.position) {
                    let next = Edge::at(ev.bounds, ev.event.position).map(|edge| (id, edge));
                    if ws.panes.drop != next {
                        ws.panes.drop = next;
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(move |ws, tab: &Tab, _, cx| ws.drop_tab(tab.0, id, cx)))
            .child(body)
            .children(
                self.panes
                    .drop
                    .filter(|(dst, _)| *dst == id)
                    .map(|(_, edge)| {
                        div()
                            .absolute()
                            .bg(rgba(0x38bdf837))
                            .border_2()
                            .border_color(rgb(BLUE))
                            .rounded(px(7.))
                            .when(edge.vertical(), |d| {
                                d.left_0()
                                    .w_full()
                                    .h(relative(0.48))
                                    .when(edge.first(), |d| d.top_0())
                                    .when(!edge.first(), |d| d.bottom_0())
                            })
                            .when(!edge.vertical(), |d| {
                                d.top_0()
                                    .h_full()
                                    .w(relative(0.48))
                                    .when(edge.first(), |d| d.left_0())
                                    .when(!edge.first(), |d| d.right_0())
                            })
                    }),
            )
            .into_any_element()
    }
}
