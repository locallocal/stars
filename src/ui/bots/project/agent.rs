//! The project coordinator runs in the scheduler, outside the ordinary pane
//! tree. Viewing its terminal must not select, resume or create a session.
use super::*;
use crate::ui::settings::shortcuts::Binding;

impl Workspace {
    pub(super) fn open_project_agent(&mut self) {
        self.route_deck(Some(Deck::ProjectAgent));
        self.bots.conversation.show_chat = false;
        self.bots.project_scroll.scroll_to_bottom();
    }

    pub(in crate::ui) fn set_project_agent_tab(&mut self, chat: bool) {
        if self.deck == Some(Deck::ProjectAgent) {
            self.bots.conversation.show_chat = chat;
            if chat {
                self.bots.project_scroll.scroll_to_bottom();
            }
        }
    }

    pub(in crate::ui) fn project_live_session(&self) -> Option<&Session> {
        if !self.on_project() {
            return None;
        }
        self.status_session()
            .filter(|s| s.pid.is_some() && s.exit.is_none())
    }

    // Keep the workspace's selected session and split layout parked. Resolve
    // the PTY again for every input event, including after a delayed paste.
    pub(in crate::ui) fn terminal_session(&self) -> Option<&Session> {
        if self.deck != Some(Deck::ProjectAgent) {
            return self.library.active();
        }
        if self.bots.conversation.show_chat || self.inspector.preview.is_some() {
            return None;
        }
        self.project_live_session()
    }

    pub(in crate::ui) fn terminal_frame(&self) -> &Frame {
        self.library
            .frame_for(self.terminal_session().map(|s| s.id))
    }

    pub(in crate::ui) fn project_terminal_visible(&self) -> bool {
        self.deck == Some(Deck::ProjectAgent) && self.terminal_session().is_some()
    }

    pub(in crate::ui) fn sync_project_terminal(&mut self) -> Option<i64> {
        let id = if self.deck == Some(Deck::ProjectAgent) {
            self.terminal_session().map(|s| s.id)
        } else {
            None
        };
        if self.bots.conversation.terminal_id != id {
            self.reset_terminal_input();
            self.bots.conversation.terminal_id = id;
        }
        id
    }

    pub(in crate::ui) fn project_agent(
        &self,
        page: deck::PageLayout,
        height: f32,
        cx: &Cx,
    ) -> AnyElement {
        let live = self.project_live_session();
        let terminal = live.is_some() && !self.bots.conversation.show_chat;
        let mut bar = row()
            .debug_selector(|| "project-agent-bar".into())
            .flex_none()
            .h(button_height().max(px(32.)) + px(12.))
            .px(px(12.))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(BORDER));

        for (chat, key, symbol, name, hint) in [
            (false, "terminal-tab", "terminal", "终端", "切换到终端"),
            (true, "chat-tab", "chat", "对话", "切换到对话"),
        ] {
            let disabled = !chat && live.is_none();
            let selected = chat != terminal;
            let tooltip = if disabled {
                "发送消息启动项目 Agent 后可查看终端"
            } else {
                hint
            };
            let ink = if disabled {
                MUTED
            } else if selected {
                NAV_ACCENT
            } else {
                SUB
            };
            let button = if disabled {
                row()
                    .id(key)
                    .gap(px(7.))
                    .rounded(px(6.))
                    .flex_shrink_0()
                    .opacity(0.65)
            } else {
                self.button(key, action(Chat::Tab(chat)), cx)
            }
            .debug_selector(move || key.into())
            .tooltip(layout::action_hint(
                tooltip,
                (!disabled && !selected).then_some(Binding::Chat),
                cx,
            ))
            .px(px(7.))
            .h(button_height())
            .when(selected, |d| d.bg(rgb(RAISED)))
            .child(icon(symbol, ink, 14.))
            .when(page.width > 460., |d| d.child(label(name, ink, Role::Body)));
            bar = bar.child(button);
        }
        let bot = self.home_coordinator();
        bar = bar
            .when_some(bot, |d, bot| {
                let agent = preset(&bot.agent);
                d.child(div().w(px(1.)).h(px(16.)).mx(px(4.)).bg(rgb(BORDER)))
                    .child(agent.icon(16.))
                    .child(fitted_label(
                        format!(
                            "{}  ·  {}",
                            self.workspace.project_name(&bot.root),
                            self.bot_agent_title(bot)
                        ),
                        MAIN,
                        Role::Body,
                    ))
                    .when_some(live.filter(|_| page.width > 650.), |d, s| {
                        d.child(label(format!("#{}", s.id), SUB, Role::Key))
                    })
            })
            .when(bot.is_none(), |d| d.child(grow()))
            .child(
                self.page_secondary("project-agent-back", Act::Deck(Some(Deck::ProjectHome)), cx)
                    .debug_selector(|| "project-agent-back".into())
                    .tooltip(layout::action_hint("返回项目", Some(Binding::Close), cx))
                    .child(icon("back", NAV_ACCENT, 16.))
                    .when(page.width > 400., |d| {
                        d.child(label("返回项目", MAIN, Role::Body))
                    }),
            );
        let mut root = self.bot_notices(deck::page().child(bar), page, cx);
        if terminal {
            let term = div()
                .debug_selector(|| "project-agent-terminal".into())
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .p(px(13.))
                .bg(rgb(CODE))
                .child(self.terminal(cx));
            let frame = self.terminal_frame();
            root = root.child(term.when(frame.scrolled && !frame.alternate, |d| {
                d.child(
                    self.button("resume", Act::ScrollEnd, cx)
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .bg(rgb(RAISED))
                        .child(label("回到底部", MAIN, Role::Body)),
                )
            }));
        } else if let Some(bot) = bot {
            root = root
                .when(live.is_none(), |d| {
                    d.child(
                        row()
                            .mx(px(page.inset))
                            .pt(px(10.))
                            .gap(px(6.))
                            .child(icon("terminal", MUTED, 14.))
                            .child(
                                label("发送消息启动项目 Agent 后可查看终端", SUB, Role::Hint)
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal(),
                            ),
                    )
                })
                .child(self.project_history(bot, page.inset, cx))
                .child(
                    self.project_composer(bot, page.width, height, cx)
                        .mx(px(page.inset)),
                );
        } else {
            root = root.child(info("bots", "项目管理 Bot", "正在准备项目助手…"));
        }
        self.bot_overlays(root, cx)
    }
}
