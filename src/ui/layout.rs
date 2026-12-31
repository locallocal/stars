use super::chat::Action as Chat;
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
    fn header(&self, width: f32, cx: &Cx) -> impl IntoElement {
        let p = self.project.as_ref();
        let current = self.active();
        let (agent, tint, symbol) = current.map_or(("Local", GOLD, "logo"), |s| {
            let a = preset(&s.agent);
            (a.name, a.color, a.id)
        });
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
                    .child(icon(symbol, tint, 14.))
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
            .when(!self.compact, |r| {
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
    fn sidebar_panel(&self, wide: bool, width: f32, cx: &Cx) -> impl IntoElement {
        let base = col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(BORDER));
        if !wide {
            return base
                .items_center()
                .pt(px(17.))
                .gap(px(7.))
                .child(icon("logo", GOLD, 22.))
                .child(self.navigation(true, cx))
                .child(self.glyph("open-folder", "folder", Act::Open, cx))
                .child(self.glyph("agent", "plus", Act::New, cx))
                .child(self.glyph("stars-obs", "activity", Act::Dashboard, cx))
                .child(self.glyph(
                    "stars-accounts",
                    "profile",
                    Act::Modal(Dialog::Profiles),
                    cx,
                ))
                .child(self.glyph("jump", "search", Act::Modal(Dialog::Jump), cx))
                .child(self.glyph("diff-rail", "diff", Act::Tab(true), cx))
                .child(
                    col()
                        .id("rail")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .gap(px(8.))
                        .children(self.sessions.iter().map(|s| {
                            let p = preset(&s.agent);
                            self.button(("rail", s.id as usize), Act::Session(s.id), cx)
                                .on_drag(panes::Tab(s.id), |t, _, _, cx| cx.new(|_| *t))
                                .size(px(34.))
                                .justify_center()
                                .when(self.current == Some(s.id), |d| {
                                    d.bg(rgb(RAISED)).border_1().border_color(rgb(GOLD))
                                })
                                .child(icon(
                                    p.id,
                                    if s.pid.is_some() { p.color } else { MUTED },
                                    16.,
                                ))
                        })),
                )
                .child(
                    self.glyph("run-rail", "activity", Act::Cycle, cx)
                        .mb(px(12.)),
                );
        }
        let now = self.project.as_ref();
        let mut list = col()
            .id("project-list")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .px(px(11.))
            .gap(px(4.));
        for (index, root) in self.roots.iter().enumerate() {
            let active = now.is_some_and(|p| &p.root == root);
            let mut title = self
                .button(("project", index), Act::Inspect(root.clone()), cx)
                .min_w_0()
                .flex_1()
                .h(px(33.))
                .gap(px(7.))
                .overflow_hidden()
                .child(icon(if active { "down" } else { "right" }, MUTED, 12.))
                .child(icon("folder", if active { GOLD } else { SUB }, 15.))
                .child(
                    label(name(root), if active { MAIN } else { SUB }, 13.)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .flex_1(),
                );
            if let Some(p) = now.filter(|p| active && p.is_git) {
                title = title
                    .child(mono(format!("+{}", p.added), GREEN, 10.))
                    .child(mono(format!("−{}", p.deleted), RED, 10.));
            }
            list = list.child(
                row()
                    .group("proj")
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .when(active, |r| r.bg(rgb(RAISED)))
                    .child(title)
                    .child(
                        self.button(
                            ("remove", index),
                            Act::Modal(Dialog::Remove(root.clone())),
                            cx,
                        )
                        .invisible()
                        .group_hover("proj", |b| b.visible())
                        .size(px(23.))
                        .px_0()
                        .justify_center()
                        .child(icon("x", MUTED, 12.)),
                    ),
            );
            if active && let Some(p) = now {
                list = list.child(
                    self.button("show-changes", Act::Tab(p.is_git), cx)
                        .ml(px(18.))
                        .gap(px(8.))
                        .child(icon("diff", SUB, 14.))
                        .child(label("Files & Diff", SUB, 12.))
                        .child(grow())
                        .child(tag(p.changes.len().to_string())),
                );
                if p.is_git {
                    list = list.child(
                        self.button("wt-quick", Act::Modal(Dialog::Create), cx)
                            .ml(px(18.))
                            .child(icon("branch", MUTED, 14.))
                            .child(label("新建工作树", SUB, 12.))
                            .child(grow())
                            .child(icon("plus", MUTED, 12.)),
                    );
                }
            }
            let mut group = col()
                .ml(px(14.))
                .pl(px(11.))
                .mt(px(2.))
                .mb(px(6.))
                .border_l_1()
                .border_color(rgb(LINE))
                .gap(px(5.))
                .flex_shrink_0();
            let mut count = 0;
            for (i, depth) in panels::tree(&self.sessions, root) {
                let s = &self.sessions[i];
                count += 1;
                let p = preset(&s.agent);
                let selected = self.current == Some(s.id);
                let live = s.pid.is_some();
                let state = if let Some(code) = s.exit {
                    format!("{} · {code}", "已退出".ui_text())
                } else if !live {
                    "休眠 · 点击重启".into()
                } else if s.metrics.status.is_empty() {
                    "运行中".into()
                } else {
                    s.metrics.status.clone()
                };
                let relation = match (s.link.parent, s.link.kind.as_str()) {
                    (Some(n), "handoff") => format!("{} #{n}", "接棒".ui_text()),
                    (Some(n), "review") => format!("{} #{n}", "审查".ui_text()),
                    (Some(n), "fork") => format!("{} #{n}", "分叉".ui_text()),
                    _ if self
                        .sessions
                        .iter()
                        .any(|c| c.link.parent == Some(s.id) && c.link.kind == "handoff") =>
                    {
                        "已交棒".ui_text().to_string()
                    }
                    _ => String::new(),
                };
                let color = if state == "等待输入" {
                    GOLD
                } else if state == "输出中" {
                    BLUE
                } else if s.exit.is_some_and(|c| c != 0) {
                    RED
                } else if live {
                    GREEN
                } else {
                    MUTED
                };
                let state = crate::extensions::locale::translate(&state).unwrap_or(state);
                group = group.child(
                    row()
                        .ml(px(depth.min(3) as f32 * 9.))
                        .rounded(px(8.))
                        .border_1()
                        .h(px(54.))
                        .flex_shrink_0()
                        .border_color(rgb(if selected { 0x855e29 } else { BORDER }))
                        .bg(rgb(if selected { 0x211e1d } else { SURFACE }))
                        .child(
                            self.button(
                                ("session", s.id as usize),
                                if !live && s.metrics.transcript.is_some() {
                                    Act::History(s.id)
                                } else {
                                    Act::Session(s.id)
                                },
                                cx,
                            )
                            .on_drag(panes::Tab(s.id), |t, _, _, cx| cx.new(|_| *t))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(10.))
                            .child(icon(p.id, if live { p.color } else { MUTED }, 17.))
                            .child(
                                col()
                                    .gap(px(3.))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        row()
                                            .gap(px(7.))
                                            .child(
                                                label(p.name, if live { MAIN } else { SUB }, 13.)
                                                    .truncate(),
                                            )
                                            .child(mono(format!("#{}", s.id), MUTED, 10.))
                                            .when_some(self.hosts.name(s.id), |row, host| {
                                                row.child(
                                                    label(cut(host, 14), BLUE, 10.).truncate(),
                                                )
                                            }),
                                    )
                                    .child(
                                        row()
                                            .gap(px(6.))
                                            .child(dot(color))
                                            .when(!relation.is_empty(), |d| {
                                                d.child(label(relation, GOLD, 10.))
                                            })
                                            .child(
                                                label(
                                                    if !live && s.metrics.transcript.is_some() {
                                                        "休眠 · 回看".ui_text().to_string()
                                                    } else if s.link.profile != 0 {
                                                        format!(
                                                            "{} · {state}",
                                                            self.profile_label(s.link.profile)
                                                        )
                                                    } else {
                                                        state
                                                    },
                                                    SUB,
                                                    11.,
                                                )
                                                .truncate(),
                                            ),
                                    ),
                            ),
                        )
                        .child(
                            self.button(("stop", s.id as usize), Act::Close(Some(s.id)), cx)
                                .size(px(22.))
                                .mr(px(4.))
                                .px_0()
                                .justify_center()
                                .child(icon("x", MUTED, 12.)),
                        ),
                );
            }
            if count > 0 {
                list = list.child(group);
            }
        }
        if self.roots.is_empty() {
            list = list.child(
                self.button("add-directory", Act::Open, cx)
                    .child(icon("folder", SUB, 15.))
                    .child(label("打开本地目录", SUB, 13.)),
            );
        }
        base.child(
            row()
                .px(px(19.))
                .h(px(80.))
                .flex_shrink_0()
                .gap(px(11.))
                .child(icon("logo", GOLD, 30.))
                .child(
                    col()
                        .child(
                            label("Stars", MAIN, 20.)
                                .line_height(px(26.))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(label("Every agent in orbit", MUTED, 11.)),
                ),
        )
        .child(
            col()
                .px(px(13.))
                .gap(px(5.))
                .pb(px(15.))
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    self.button("new-session", Act::New, cx)
                        .bg(rgb(0x202738))
                        .h(px(34.))
                        .child(icon("plus", GOLD, 16.))
                        .child(label("新建会话", MAIN, 13.))
                        .child(grow())
                        .child(mono(format!("{MOD}N"), SUB, 11.)),
                )
                .child(
                    row()
                        .gap(px(3.))
                        .child(
                            self.button("observatory", Act::Dashboard, cx)
                                .flex_1()
                                .child(icon("activity", BLUE, 16.))
                                .child(label("观星台", MAIN, 13.))
                                .child(grow())
                                .child(mono("Observatory", MUTED, 10.)),
                        )
                        .child(self.glyph("accounts", "profile", Act::Modal(Dialog::Profiles), cx)),
                )
                .child(self.navigation(false, cx))
                .child(
                    self.button("quick-search", Act::Modal(Dialog::Jump), cx)
                        .h(px(32.))
                        .child(icon("search", SUB, 15.))
                        .child(label("快速跳转", SUB, 13.))
                        .child(grow())
                        .child(mono(format!("{MOD}K"), MUTED, 11.)),
                ),
        )
        .child(
            row()
                .h(px(46.))
                .flex_shrink_0()
                .px(px(16.))
                .gap(px(7.))
                .child(label("项目", SUB, 12.))
                .child(mono(self.roots.len().to_string(), MUTED, 11.))
                .child(grow())
                .child(self.glyph("open", "plus", Act::Open, cx)),
        )
        .child(list)
        .child(
            row()
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(BORDER))
                .px(px(12.))
                .h(px(45.))
                .child(
                    self.button("cycle", Act::Cycle, cx)
                        .flex_1()
                        .child(dot(if self.running() > 0 { GREEN } else { MUTED }))
                        .child(mono(
                            format!("{} {}", self.running(), "Running".ui_text()),
                            SUB,
                            12.,
                        ))
                        .child(grow())
                        .child(tag(format!("{MOD}."))),
                ),
        )
    }
    pub(super) fn viewport(&self, w: f32, h: f32, cx: &Cx) -> Div {
        let mut bar = row()
            .overflow_hidden()
            .h(px(44.))
            .flex_shrink_0()
            .px(px(if w < 480. { 6. } else { 12. }))
            .gap(px(if w < 620. { 3. } else { 6. }))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                self.button("terminal-tab", Act::Chat(Chat::Terminal), cx)
                    .px(px(6.))
                    .h(px(26.))
                    .when(self.preview.is_none() && !self.is_chat(), |d| {
                        d.bg(rgb(RAISED))
                    })
                    .child(icon("terminal", SUB, 14.))
                    .when_some(self.current, |el, id| {
                        el.on_drag(panes::Tab(id), |t, _, _, cx| cx.new(|_| *t))
                    })
                    .when(w > 510., |el| el.child(label("Terminal", MAIN, 12.))),
            );
        if let Some(s) = self.active() {
            let p = preset(&s.agent);
            bar = bar
                .child(
                    self.button("chat-tab", Act::Chat(Chat::Chat), cx)
                        .px(px(6.))
                        .h(px(26.))
                        .when(self.is_chat() && self.preview.is_none(), |d| {
                            d.bg(rgb(RAISED))
                        })
                        .child(icon("chat", if self.is_chat() { BLUE } else { SUB }, 14.))
                        .on_drag(panes::Tab(s.id), |t, _, _, cx| cx.new(|_| *t))
                        .when(w > 510., |el| el.child(label("Chat", MAIN, 12.))),
                )
                .when(w > 650., |d| {
                    d.child(self.glyph("pair", "pair", Act::Chat(Chat::Split), cx))
                })
                .child(
                    self.tab_handle(s.id, cx)
                        .child(icon(p.id, p.color, 14.))
                        .when(w > 510., |d| d.child(mono(format!("#{}", s.id), SUB, 11.))),
                );
            if let Some(v) = s.metrics.context_pct
                && w > 580.
            {
                bar = bar.child(mono(
                    format!("{v:.0}%"),
                    if v >= 80. { GOLD } else { SUB },
                    11.,
                ));
            }
            bar = bar
                .child(grow())
                .child(self.glyph(
                    "pane-right",
                    "split",
                    Act::Pane(panes::Action::Split(false)),
                    cx,
                ))
                .when(w > 330., |d| {
                    d.child(self.glyph(
                        "pane-down",
                        "stack",
                        Act::Pane(panes::Action::Split(true)),
                        cx,
                    ))
                })
                .when(w > 290., |d| {
                    d.child(self.glyph("pane-pop", "open", Act::Pane(panes::Action::Detach), cx))
                })
                .when(self.panes.multi(), |d| {
                    d.child(self.glyph("pane-zoom", "max", Act::Pane(panes::Action::Zoom), cx))
                });
            if s.link.kind == "review" && s.link.parent.is_some() {
                bar = bar.child(
                    self.button("return", Act::Chat(Chat::Return), cx)
                        .px(px(4.))
                        .child(label("回传", BLUE, 12.)),
                );
            }
            let warn = s.metrics.context_pct.is_some_and(|v| v >= 80.);
            for (key, title, symbol) in [
                ("handoff", if warn { "建议交接" } else { "交接" }, "handoff"),
                ("review", "审查", "review"),
                ("fork", "分叉", "branch"),
            ] {
                if w < 490. || (key == "fork" && w < 630.) {
                    continue;
                }
                bar = bar.child(
                    self.button(key, Act::Modal(Dialog::Branch(key)), cx)
                        .px(px(4.))
                        .child(icon(
                            symbol,
                            if key == "handoff" && warn { GOLD } else { SUB },
                            14.,
                        ))
                        .when(w > 890., |d| {
                            d.child(label(
                                title,
                                if key == "handoff" && warn { GOLD } else { SUB },
                                12.,
                            ))
                        }),
                );
            }
        }
        bar = bar
            .when(self.active().is_none(), |d| d.child(grow()))
            .when(self.checking || self.busy || self.pending.is_some(), |d| {
                d.child(label(
                    if self.checking {
                        "检查端口…"
                    } else {
                        "读取中…"
                    },
                    MUTED,
                    11.,
                ))
            })
            .when(w > 580., |d| {
                d.child(self.glyph("search-center", "search", Act::Modal(Dialog::Jump), cx))
            })
            .when(w > 325., |d| {
                d.child(self.glyph("new-agent", "plus", Act::Modal(Dialog::Quick), cx))
            })
            .when(self.panes.multi(), |d| {
                d.child(self.glyph("pane-close", "x", Act::Pane(panes::Action::Close), cx))
            });
        let mut main = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(CANVAS))
            .overflow_hidden()
            .child(bar);
        let content = div().relative().min_h_0().flex_1().overflow_hidden();
        main = if let Some(p) = &self.preview {
            main.child(content.child(self.preview_panel(p, cx)))
        } else if self.is_chat() && (!self.split || w < 620.) {
            main.child(content.child(self.chat_panel(w, cx)))
        } else if let Some(s) = self.active() {
            let mut term = content
                .bg(rgb(CODE))
                .p(px(13.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|ws, _, win, cx| ws.apply(Act::Chat(Chat::Focus(false)), win, cx)),
                )
                .child(self.terminal(cx));
            if s.exit.is_some() {
                term = term.child(
                    self.button("restart", Act::Session(s.id), cx)
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .bg(rgb(RAISED))
                        .child(icon("reload", GOLD, 14.))
                        .child(label("进程已退出，按回车重新启动", MAIN, 12.)),
                );
            } else if self.frame.scrolled && !self.frame.alternate {
                term = term.child(
                    self.button("resume", Act::ScrollEnd, cx)
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .bg(rgb(RAISED))
                        .child("回到底部"),
                );
            }
            if self.split && self.is_chat() {
                main.child(
                    row().flex_1().min_h_0().child(term.h_full()).child(
                        div()
                            .w(relative(0.50))
                            .h_full()
                            .border_l_1()
                            .border_color(rgb(LINE))
                            .child(self.chat_panel(w * 0.5, cx)),
                    ),
                )
            } else {
                main.child(term)
            }
        } else {
            main.child(content.child(self.launchpad(w, h, cx)))
        };
        let mut status = row()
            .flex_shrink_0()
            .h(px(30.))
            .border_t_1()
            .border_color(rgb(BORDER))
            .px(px(14.))
            .gap(px(8.));
        if let Some(p) = &self.project {
            status = status
                .child(icon(if p.is_git { "branch" } else { "folder" }, MUTED, 12.))
                .child(
                    mono(
                        if p.is_git {
                            p.branch.clone()
                        } else {
                            name(&p.root)
                        },
                        SUB,
                        11.,
                    )
                    .truncate(),
                );
        }
        status = status.child(grow());
        if let Some(s) = self.active()
            && let Some(pid) = s.pid
        {
            let (cols, rows) = self.last_size.get();
            status = status.child(mono(format!("PID {pid}   {cols} × {rows}"), MUTED, 11.));
        } else {
            status = status
                .child(icon("shield", GREEN, 12.))
                .child(label("本地运行", SUB, 11.));
        }
        main.child(status)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let b = window.bounds();
        let bounds =
            [b.origin.x, b.origin.y, b.size.width, b.size.height].map(|n| f32::from(n) as f64);
        let satellite = self.panes.parent.is_some();
        self.subscribe();
        if !satellite && self.host_bounds != Some(bounds) {
            self.host_bounds = Some(bounds);
            self.send(Cmd::Position(bounds));
        }
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        self.compact = width < 1100.;
        if self.run_preview.is_some()
            && (self.deck != Some(Deck::Runs) || self.compact || !self.runs.show_surface())
        {
            self.close_run_preview();
        }
        if !satellite
            && let Some(id) = self.current
            && let Some(handle) = self.panes.windows.remove(&id)
        {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, win, _| win.remove_window());
            });
        }
        let wide = self.sidebar.unwrap_or(!self.compact);
        let sw = if !wide {
            56.
        } else if width >= 1440. {
            260.
        } else {
            240.
        };
        let drawer = self.drawer.unwrap_or(!self.compact);
        let dw = if !drawer {
            0.
        } else if self.drawer_width > 0. {
            self.drawer_width
                .clamp(260., (width - sw - 360.).clamp(260., 480.))
        } else if width >= 1440. {
            340.
        } else {
            300.
        };
        let overlay = drawer && width - sw - dw < 338.;
        if width - sw - dw < 620. {
            self.chat_focus = true;
        }
        let body = if satellite {
            div()
                .min_h_0()
                .w_full()
                .flex_1()
                .bg(rgb(CODE))
                .p(px(11.))
                .child(self.terminal(cx))
        } else if let Some(deck) = self.deck {
            self.deck_page(deck, cx)
        } else if self.obs.visible {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.observatory(width, height - 44., cx))
        } else {
            let mut body = row()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.sidebar_panel(wide, sw, cx))
                .child(div().flex_1().min_w_0().h_full().child(self.tiling(
                    width - sw - if overlay { 0. } else { dw },
                    height - 44.,
                    cx,
                )));
            if drawer {
                let right = self.inspector(dw, cx);
                body = if overlay {
                    body.child(
                        div()
                            .id("overlay")
                            .absolute()
                            .right_0()
                            .top_0()
                            .h_full()
                            .occlude()
                            .child(right),
                    )
                } else {
                    body.child(right)
                };
            }
            body
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        col()
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(MAIN))
            .text_size(px(13.))
            .line_height(px(18.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(
                cx.listener(|w, e: &DragMoveEvent<panes::Tab>, _, cx| w.handle_drag(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|w, _, win, cx| w.drag_out(win, cx)),
            )
            .on_mouse_move(cx.listener(move |w, e: &MouseMoveEvent, _, cx| {
                w.adjust_divider(e, cx);
                if w.dragging && e.dragging() {
                    w.drawer_width = (width - f32::from(e.position.x)).clamp(260., 480.);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    w.end_drag(cx);
                    w.dragging = false;
                    w.selecting = false;
                }),
            )
            .child(if satellite {
                self.child_bar(cx).into_any_element()
            } else {
                self.header(width, cx).into_any_element()
            })
            .child(body)
            .children(self.dialog.as_ref().map(|d| self.modal(d, cx)))
            .children(self.error.as_ref().map(|err| {
                self.button("error", Act::Acknowledge, cx)
                    .absolute()
                    .bottom(px(43.))
                    .left(px(24.))
                    .h_auto()
                    .py(px(10.))
                    .max_w(px(width - 48.))
                    .bg(rgb(0x3a2129))
                    .border_1()
                    .border_color(rgb(0x7b3b42))
                    .child(icon("info", RED, 16.))
                    .child(div().text_color(rgb(0xffc7c7)).child(cut(err, 180)))
                    .child(icon("x", RED, 14.))
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(b, entity), cx)
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
