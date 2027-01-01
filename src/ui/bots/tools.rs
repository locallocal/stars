//! Views contain names only. Never show raw MCP configuration or parser errors.
use super::*;
use crate::bots::tools::{Inventory, inventory};

pub(super) struct Panel {
    pub(super) id: i64,
    pub(super) result: Option<Result<Inventory, ()>>,
    _read: Task<()>,
}

#[derive(Clone, Copy)]
pub(in crate::ui) enum Folder {
    Skills,
    Mcp,
}

impl Workspace {
    pub(super) fn show_bot_tools(&mut self, id: i64, cx: &mut Cx) {
        let Some(bot) = self.bots.data.bot(id) else {
            return;
        };
        let (home, agent) = (bot.home.clone(), bot.agent.clone());
        let read = cx.background_spawn(async move { inventory(&home, &agent).map_err(|_| ()) });
        // Dropping the panel cancels the previous refresh, including a refresh
        // of the same bot. A late reply must never replace another bot's list.
        let task = cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |w, cx| {
                if let Some(panel) = w.bots.tools.as_mut().filter(|p| p.id == id) {
                    panel.result = Some(result);
                    cx.notify();
                }
            });
        });
        self.bots.tools = Some(Panel {
            id,
            result: None,
            _read: task,
        });
    }

    pub(super) fn open_bot_tool_folder(&self, folder: Folder, cx: &Cx) {
        if let Some(Ok(items)) = self.bots.tools.as_ref().and_then(|p| p.result.as_ref()) {
            cx.open_with_system(match folder {
                Folder::Skills => &items.skills_dir,
                Folder::Mcp => &items.mcp_dir,
            });
        }
    }

    pub(super) fn add_bot_tool(&mut self, cx: &mut Cx) {
        let Some(panel) = self.bots.tools.take() else {
            return;
        };
        if let Some(job) = self.bots.active_job(panel.id) {
            if let Some(session) = job.session {
                self.deck = None;
                self.reclaim(session, cx);
                self.activate(session);
            }
        } else if let Some(bot) = self.bots.data.bot(panel.id).filter(|b| b.enabled) {
            // Use the normal task confirmation. Never send the template goal
            // or start an installation just because the settings were opened.
            self.field(
                &tr!("给 @{0} 添加 Skill 或 MCP · 输入名称和来源", bot.name),
                "",
                Field::Bots(Action::Run(bot.id)),
            );
        }
    }

    fn tool_names(&self, folder: Folder, names: &[String], cx: &Cx) -> Div {
        let (key, glyph, heading, empty, caption) = match folder {
            Folder::Skills => (
                "bot-skills",
                "sparkle",
                "Skill",
                "尚未安装 Skill",
                "将技能保存到 skills/<技能名>/SKILL.md。",
            ),
            Folder::Mcp => (
                "bot-mcp",
                "extensions",
                "MCP 服务",
                "尚未配置 MCP 服务",
                "在助手会话中提供服务器地址或启动命令。请勿在聊天中粘贴密钥。",
            ),
        };
        let list = row()
            .gap(px(6.))
            .w_full()
            .flex_wrap()
            .when(names.is_empty(), |d| {
                d.child(label(empty, MUTED, Role::Hint).whitespace_normal())
            })
            .children(names.iter().map(|name| {
                label(name.clone(), MAIN, Role::Code)
                    .truncate()
                    .max_w_full()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(rgb(RAISED))
            }));
        col()
            .flex_none()
            .min_w_0()
            .gap(px(9.))
            .p(px(13.))
            .rounded(px(9.))
            .bg(rgb(CODE))
            .child(
                row()
                    .gap(px(7.))
                    .child(icon(glyph, NAV_ACCENT, 16.))
                    .child(label(heading, MAIN, Role::Emphasis).whitespace_normal())
                    .child(tag(names.len().to_string()))
                    .child(grow())
                    .child(
                        self.nav_glyph(key, "folder", Act::Bots(Action::ToolFolder(folder)), cx)
                            .debug_selector(move || key.into())
                            .tooltip(layout::hint("打开目录".ui_text(), None)),
                    ),
            )
            .child(list)
            .child(label(caption, SUB, Role::Hint).whitespace_normal())
    }

    pub(super) fn bot_tools(&self, bot: &Bot, panel: &Panel, cx: &Cx) -> Stateful<Div> {
        let header = row()
            .flex_none()
            .gap(px(10.))
            .child(preset(&bot.agent).icon(24.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(title("Skill 与 MCP"))
                    .child(label(format!("@{}", bot.name), SUB, Role::Caption).truncate()),
            )
            .child(
                self.nav_glyph(
                    "bot-tools-refresh",
                    "reload",
                    Act::Bots(Action::Tools(bot.id)),
                    cx,
                )
                .debug_selector(|| "bot-tools-refresh".into())
                .tooltip(layout::hint("刷新".ui_text(), None)),
            )
            .child(self.nav_glyph("bot-tools-close", "x", Act::Bots(Action::Cancel), cx));
        let body = col()
            .id(("bot-tools-body", bot.id as usize))
            .debug_selector(|| "bot-tools-body".into())
            .min_h_0()
            .max_h(px(425.))
            .overflow_y_scroll()
            .gap(px(12.))
            .child(
                label(
                    "仅此助手的会话共享这些 Skill 和 MCP 服务。更改在新会话中生效。",
                    SUB,
                    Role::Body,
                )
                .flex_none()
                .whitespace_normal(),
            );
        let body = match &panel.result {
            Some(Ok(items)) => body
                .child(self.tool_names(Folder::Skills, &items.skills, cx))
                .child(self.tool_names(Folder::Mcp, &items.servers, cx)),
            Some(Err(())) => body.child(
                deck_text("无法读取助手的工具。请检查目录和配置后刷新。", RED)
                    .debug_selector(|| "bot-tools-error".into()),
            ),
            None => body.child(deck_text("读取中…", SUB)),
        };
        let mut footer = row()
            .flex_none()
            .gap(px(8.))
            .flex_wrap()
            .justify_end()
            .child(
                self.bot_btn("bot-tools-done", Action::Cancel, "完成", SUB, cx)
                    .debug_selector(|| "bot-tools-done".into()),
            );
        let action = match self.bots.active_job(bot.id) {
            Some(job) => job.session.map(|_| "打开会话"),
            None => bot.enabled.then_some("在会话中添加"),
        };
        if let Some(text) = action {
            footer = footer.child(
                self.bot_main("bot-tools-chat", Action::AddTool, text, cx)
                    .debug_selector(|| "bot-tools-chat".into()),
            );
        }
        deck_overlay("bot-tools-overlay")
            .bg(black().opacity(if themes::is_light() { 0.25 } else { 0.52 }))
            .child(
                card()
                    .debug_selector(|| "bot-tools-panel".into())
                    .w(px(540.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.9))
                    .p(px(20.))
                    .gap(px(14.))
                    .border_color(rgb(LINE))
                    .shadow_lg()
                    .child(header)
                    .child(body)
                    .child(footer),
            )
    }
}
