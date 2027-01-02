use super::*;
use crate::ui::{chat::Action as Chat, settings::shortcuts::Binding};

impl Workspace {
    pub(in crate::ui) fn viewport(&self, w: f32, h: f32, cx: &Cx) -> Div {
        // A split can temporarily fit just one pane. Keep input routed to the
        // same side as the visible view without changing the user's focus.
        let chat = self.is_chat();
        let split = self.split && chat && w >= 620.;
        let show_chat = chat && (!self.split || self.chat_focus);
        let tool_hint = |title, key| action_hint(title, key, cx);
        let pane_button = |id: &'static str, symbol, action, title, key| {
            self.glyph(id, symbol, Act::Pane(action), cx)
                .debug_selector(move || id.into())
                .tooltip(tool_hint(title, Some(key)))
        };
        let mut bar = row()
            .overflow_hidden()
            .h(px(44.))
            .flex_shrink_0()
            .px(px(if w < 480. { 6. } else { 12. }))
            .gap(px(if w < 620. { 3. } else { 6. }))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                self.button(
                    ("terminal-tab", usize::from(chat)),
                    Act::Chat(Chat::Terminal),
                    cx,
                )
                .debug_selector(|| "terminal-tab".into())
                .tooltip(tool_hint("切换到终端", chat.then_some(Binding::Chat)))
                .px(px(6.))
                .h(px(26.))
                .when(self.inspector.preview.is_none() && !show_chat, |d| {
                    d.bg(rgb(RAISED))
                })
                .child(icon("terminal", SUB, 14.))
                .when_some(self.library.active(), |el, s| {
                    el.on_drag(panes::Tab(s.id, preset(&s.agent)), |t, _, _, cx| {
                        cx.new(|_| *t)
                    })
                })
                .when(w > 510., |el| el.child(label("终端", MAIN, Role::Body))),
            );
        if let Some(s) = self.library.active() {
            let p = preset(&s.agent);
            bar = bar
                .child(
                    self.button(("chat-tab", usize::from(chat)), Act::Chat(Chat::Chat), cx)
                        .debug_selector(|| "chat-tab".into())
                        .tooltip(tool_hint("切换到对话", (!chat).then_some(Binding::Chat)))
                        .px(px(6.))
                        .h(px(26.))
                        .when(show_chat && self.inspector.preview.is_none(), |d| {
                            d.bg(rgb(RAISED))
                        })
                        .child(icon("chat", if show_chat { BLUE } else { SUB }, 14.))
                        .on_drag(panes::Tab(s.id, p), |t, _, _, cx| cx.new(|_| *t))
                        .when(w > 510., |el| el.child(label("对话", MAIN, Role::Body))),
                )
                .when(w > 650., |d| {
                    let (id, title) = if self.split {
                        ("unpair", "仅显示对话")
                    } else {
                        ("pair", "并排显示终端与对话")
                    };
                    d.child(
                        self.glyph(id, "pair", Act::Chat(Chat::Split), cx)
                            .debug_selector(|| "pair".into())
                            .tooltip(tool_hint(title, None)),
                    )
                })
                .child(
                    self.tab_handle(s.id, p)
                        .child(p.icon(14.))
                        .when(w > 510., |d| {
                            d.child(label(format!("#{}", s.id), SUB, Role::Key))
                        }),
                );
            let warn = suggest_handoff(s);
            if let Some(v) = s.metrics.context_pct
                && w > 580.
            {
                bar = bar.child(label(
                    format!("{v:.0}%"),
                    if warn { GOLD } else { SUB },
                    Role::Number,
                ));
            }
            bar = bar
                .child(grow())
                .child(pane_button(
                    "pane-right",
                    "split",
                    panes::Action::Split(false),
                    "左右分屏",
                    Binding::Split,
                ))
                .when(w > 330., |d| {
                    d.child(pane_button(
                        "pane-down",
                        "stack",
                        panes::Action::Split(true),
                        "上下分屏",
                        Binding::Stack,
                    ))
                })
                .when(w > 290., |d| {
                    d.child(pane_button(
                        "pane-pop",
                        "open",
                        panes::Action::Detach,
                        "移至独立窗口",
                        Binding::Detach,
                    ))
                })
                .when(self.panes.multi(), |d| {
                    let (id, title) = if self.panes.zoomed() {
                        ("pane-restore", "还原分屏布局")
                    } else {
                        ("pane-zoom", "放大当前分屏")
                    };
                    d.child(
                        self.glyph(id, "max", Act::Pane(panes::Action::Zoom), cx)
                            .debug_selector(|| "pane-zoom".into())
                            .tooltip(tool_hint(title, None)),
                    )
                });
            if s.link.kind == "review" && s.link.parent.is_some() {
                bar = bar.child(
                    self.button("return", Act::Chat(Chat::Return), cx)
                        .debug_selector(|| "return".into())
                        .tooltip(tool_hint("发回审查报告", None))
                        .px(px(4.))
                        .child(label("发回审查报告", BLUE, Role::Body)),
                );
            }
            for (key, title, symbol, tip, binding) in [
                (
                    "handoff",
                    if warn {
                        "建议交接会话"
                    } else {
                        "会话交接"
                    },
                    "handoff",
                    "会话交接",
                    Some(Binding::Handoff),
                ),
                (
                    "review",
                    "审查",
                    "review",
                    "跨 Agent 审查",
                    Some(Binding::Review),
                ),
                ("fork", "分支会话", "branch", "新建分支会话", None),
            ] {
                if w < 490. || (key == "fork" && w < 630.) {
                    continue;
                }
                bar = bar.child(
                    self.button(key, Act::Modal(Dialog::Branch(key)), cx)
                        .debug_selector(move || key.into())
                        .tooltip(tool_hint(tip, binding))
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
                                Role::Body,
                            ))
                        }),
                );
            }
        }
        bar = bar
            .when(self.library.active().is_none(), |d| d.child(grow()))
            .when(
                self.checking || self.busy || self.inspector.pending.is_some(),
                |d| {
                    d.child(label(
                        if self.checking {
                            "检查端口…"
                        } else {
                            "读取中…"
                        },
                        MUTED,
                        Role::Caption,
                    ))
                },
            )
            .when(self.panes.multi(), |d| {
                d.child(pane_button(
                    "pane-close",
                    "x",
                    panes::Action::Close,
                    "关闭当前分屏",
                    Binding::Close,
                ))
            });
        let mut main = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(bar);
        let content = div().relative().min_h_0().flex_1().overflow_hidden();
        main = if let Some(p) = &self.inspector.preview {
            main.child(content.child(self.preview_panel(p, cx)))
        } else if show_chat && !split {
            main.child(content.child(self.chat_panel(w, cx)))
        } else if let Some(s) = self.library.active() {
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
                        .debug_selector(|| "restart".into())
                        .tooltip(tool_hint("重新启动会话", None))
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .bg(rgb(RAISED))
                        .child(icon("reload", GOLD, 14.))
                        .child(label("进程已退出，按回车重新启动", MAIN, Role::Body)),
                );
            } else if self.library.frame().scrolled && !self.library.frame().alternate {
                term = term.child(
                    self.button("resume", Act::ScrollEnd, cx)
                        .debug_selector(|| "resume".into())
                        .tooltip(tool_hint("回到底部", None))
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .bg(rgb(RAISED))
                        .child(label("回到底部", MAIN, Role::Body)),
                );
            }
            if split {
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
                    label(
                        if p.is_git {
                            p.branch.clone()
                        } else {
                            name(&p.root)
                        },
                        SUB,
                        Role::Key,
                    )
                    .truncate(),
                );
        }
        status = status.child(grow());
        if let Some(s) = self.library.active()
            && let Some(pid) = s.pid
        {
            let (cols, rows) = self.terminal.last_size.get();
            status = status.child(label(
                format!("PID {pid}   {cols} × {rows}"),
                MUTED,
                Role::Key,
            ));
        } else {
            status = status.child(icon("shield", GREEN, 12.)).child(label(
                "本地运行",
                SUB,
                Role::Caption,
            ));
        }
        main.child(status)
    }
}
