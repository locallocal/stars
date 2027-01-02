//! A drop either moves a ready ticket, or asks the user to confirm an
//! assignment. The scheduler alone records actual starts and completions.
use super::*;

#[derive(Clone, Copy)]
struct Task {
    id: i64,
    bot: i64,
    ready: bool,
}

impl Task {
    fn from_job(job: &Record) -> Self {
        Self {
            id: job.id,
            bot: job.bot,
            ready: job.state == "queued",
        }
    }

    fn accepts(self, drag: &Self) -> bool {
        drag.id != self.id && (self.bot != drag.bot || self.ready && drag.ready)
    }
}

struct Preview(i64, String);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        deck_card()
            .w(px(230.))
            .border_color(rgb(NAV_ACCENT))
            .shadow_md()
            .gap(px(8.))
            .child(label(format!("#{}", self.0), SUB, Role::Number))
            .child(
                row()
                    .w_full()
                    .child(fitted_label(self.1.clone(), MAIN, Role::Emphasis)),
            )
    }
}

impl Workspace {
    pub(super) fn draggable_tile(
        &self,
        mut tile: Stateful<Div>,
        job: &Record,
        headline: String,
        horizontal: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        if self.bots.board.tab != View::Board
            || !matches!(job.state.as_str(), "queued" | "blocked" | "unassigned")
        {
            return tile;
        }
        let target = Task::from_job(job);
        tile = tile.on_drag(target, move |t, _, _, app| {
            app.new(|_| Preview(t.id, headline.clone()))
        });
        if target.bot != 0 && cx.has_active_drag() {
            // Each half selects a distinct insertion edge. The marker is
            // absolutely positioned so a dragged card never shifts its peers.
            for after in [false, true] {
                let area = div().absolute();
                let area = if horizontal {
                    area.top_0()
                        .bottom_0()
                        .when(after, |d| d.left(relative(0.5)).right(px(-7.)).border_r_2())
                        .when(!after, |d| {
                            d.right(relative(0.5)).left(px(-7.)).border_l_2()
                        })
                } else {
                    area.left_0()
                        .right_0()
                        .when(after, |d| d.top(relative(0.5)).bottom(px(-7.)).border_b_2())
                        .when(!after, |d| {
                            d.bottom(relative(0.5)).top(px(-7.)).border_t_2()
                        })
                };
                let area = area
                    .border_color(transparent_black())
                    .can_drop(move |drag, _, _| {
                        drag.downcast_ref::<Task>()
                            .is_some_and(|d| target.accepts(d))
                    })
                    .drag_over::<Task>(move |d, drag, _, _| {
                        if drag.bot == target.bot {
                            d.border_color(rgb(NAV_ACCENT))
                        } else {
                            d.bg(tint(NAV_ACCENT, 0.12))
                        }
                    })
                    .on_drop(cx.listener(move |w, drag: &Task, window, cx| {
                        w.drop_task(*drag, Some((target, after)), window, cx);
                    }));
                tile = tile.child(area);
            }
        }
        tile
    }

    pub(super) fn queue_target(
        &self,
        mut lane: Stateful<Div>,
        empty: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        if empty {
            lane = lane.child(
                empty_lane("拖到这里分配助手")
                    .debug_selector(|| "task-drop-assign".into())
                    .flex_1()
                    .drag_over::<Task>(|d, _, _, _| {
                        d.border_color(rgb(NAV_ACCENT)).bg(tint(NAV_ACCENT, 0.09))
                    }),
            );
        } else {
            // The lane heading and gaps are assignment targets. Inserting an
            // extra tile during the drag would reflow the queue under the pointer.
            lane = lane
                .rounded(px(10.))
                .drag_over::<Task>(|d, _, _, _| d.bg(tint(NAV_ACCENT, 0.07)));
        }
        lane.on_drop(cx.listener(|w, drag: &Task, window, cx| w.drop_task(*drag, None, window, cx)))
    }

    fn drop_task(
        &mut self,
        drag: Task,
        destination: Option<(Task, bool)>,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(project) = &self.project else { return };
        let current = |task: Task| {
            self.bots.project_tasks(&project.root).any(|j| {
                j.id == task.id
                    && j.bot == task.bot
                    && matches!(j.state.as_str(), "unassigned" | "blocked" | "queued")
                    && task.ready == (j.state == "queued")
            })
        };
        if self.deck != Some(Deck::ProjectHome) || !current(drag) {
            return;
        }
        let action = match destination {
            Some((target, _)) if !current(target) || !target.accepts(&drag) => return,
            Some((target, after)) if drag.bot == target.bot => {
                Act::Bots(Action::Apply(Change::Reorder {
                    job: drag.id,
                    anchor: target.id,
                    after,
                }))
            }
            Some((target, _)) if self.bots.data.bot(target.bot).is_some_and(|b| b.enabled) => {
                Act::Bots(Action::Ask(Change::Assign(drag.id, target.bot)))
            }
            _ => {
                let anchor = Bounds::new(window.mouse_position(), size(px(1.), px(1.)));
                Act::Dropdown(
                    dropdown::Kind::Bot(Picker::Assign(drag.id)),
                    Rc::new(Cell::new(anchor)),
                )
            }
        };
        self.apply(action, window, cx);
    }
}
