use super::{Action, *};

impl Workspace {
    fn terminal_sample(&self, width: f32, cx: &Cx) -> Div {
        let terminal = &self.settings.prefs.terminal;
        let size = f32::from(terminal.font_size);
        let advance = (size * 0.61).max(6.);
        let cursor = match terminal.cursor {
            CursorShape::Bar => div().w(px(2.)).h(px(size + 2.)),
            CursorShape::Block => div().w(px(advance)).h(px(size + 2.)),
            CursorShape::Underline => div().w(px(advance)).h(px(2.)).mt(px(size - 1.)),
        }
        .flex_shrink_0()
        .bg(caret::color());
        let example = if width > 26. * advance + 42. {
            "git status --short"
        } else {
            "ls"
        };
        let line = |text: &'static str, color| {
            self.terminal_preview(div())
                .text_color(rgb(color))
                .whitespace_nowrap()
                .child(text)
        };
        col()
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(CODE))
            .overflow_hidden()
            .child(
                item()
                    .py(px(8.))
                    .bg(rgb(SURFACE))
                    .child(icon("terminal", SUB, 15.))
                    .child(
                        label(self.terminal.font.clone(), MAIN, Role::Body)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(label(
                        format!("{} px", terminal.font_size),
                        SUB,
                        Role::Number,
                    ))
                    .child(grow())
                    .child(self.pref_button(
                        "prefs-terminal-font",
                        "调整字体",
                        Act::Settings(settings::Action::Open(Page::General)),
                        cx,
                    )),
            )
            .child(
                row()
                    .h(px((2.8 * size).max(64.)))
                    .px(px(16.))
                    .overflow_hidden()
                    .child(line("~ ", BLUE))
                    .child(line("❯ ", GREEN))
                    .child(line(example, MAIN))
                    .child(cursor),
            )
    }

    fn cursor_choices(&self, cx: &Cx) -> Div {
        let current = self.settings.prefs.terminal.cursor;
        let mut choices = row()
            .p(px(3.))
            .flex_shrink_0()
            .bg(rgb(CODE))
            .rounded(px(8.))
            .gap(px(2.));
        for (i, (shape, title)) in [
            (CursorShape::Bar, "竖线"),
            (CursorShape::Block, "方块"),
            (CursorShape::Underline, "下划线"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = current == shape;
            choices = choices.child(
                self.button(("prefs-cursor", i), more(Action::Cursor(shape)), cx)
                    .h(px(26.))
                    .px(px(9.))
                    .when(selected, |button| button.bg(rgb(RAISED)))
                    .child(label(
                        title,
                        if selected { GOLD } else { SUB },
                        if selected { Role::Emphasis } else { Role::Body },
                    )),
            );
        }
        choices
    }

    pub(super) fn terminal_preferences(&self, width: f32, cx: &Cx) -> Div {
        let t = &self.settings.prefs.terminal;
        let size = if t.scrollback_mb == 0 {
            "已关闭".ui_text()
        } else {
            format!("{} MB", t.scrollback_mb).into()
        };
        let path = self.launcher.launchers.get(SHELL.id);
        let command = path.map_or_else(
            || "使用系统默认 Shell".ui_text(),
            |p| p.to_string_lossy().into_owned().into(),
        );
        let shell_title = row()
            .gap(px(10.))
            .min_w_0()
            .flex_1()
            .child(SHELL.icon(18.))
            .child(detail("默认 Shell", command));
        let buttons = row()
            .gap(px(6.))
            .flex_shrink_0()
            .when(path.is_some(), |r| {
                r.child(self.pref_button("prefs-shell-reset", "重置", Act::Reset(SHELL.id), cx))
            })
            .child(self.pref_button("prefs-shell-pick", "选择程序", Act::Pick(SHELL.id), cx));
        let shell = if width < 425. {
            card()
                .child(item().child(shell_title))
                .child(item().pt_0().child(buttons))
        } else {
            card().child(item().child(shell_title).child(buttons))
        };
        let cursor = if width < 425. {
            col()
                .gap(px(8.))
                .child(section("光标样式"))
                .child(row().child(self.cursor_choices(cx)))
        } else {
            setting_row("光标样式", "终端默认光标").child(self.cursor_choices(cx))
        };
        body()
            .child(section("终端预览"))
            .child(self.terminal_sample(width, cx))
            .child(cursor)
            .child(section("输入与滚动"))
            .child(
                setting_row("选中即复制", "选取终端文本时自动复制到剪贴板。").child(
                    self.pref_switch(
                        "prefs-copy-selection",
                        t.copy_on_select,
                        more(Action::CopySelection),
                        cx,
                    ),
                ),
            )
            .child(
                setting_row(
                    "输入时滚动到底部",
                    "查看历史输出时，键入内容会返回最新一行。",
                )
                .child(self.pref_switch(
                    "prefs-scroll-input",
                    t.scroll_on_input,
                    more(Action::ScrollOnInput),
                    cx,
                )),
            )
            .child(
                setting_row("滚动缓冲区", "每个新会话的上限，设为 0 可关闭。").child(
                    self.pref_button("prefs-scrollback", size, more(Action::Scrollback), cx),
                ),
            )
            .child(section("新建会话"))
            .child(shell)
            .child(
                setting_row("运行环境", "为项目或工作树指定运行环境").child(
                    self.pref_button(
                        "prefs-hosts",
                        "管理运行环境",
                        Act::Deck(Some(Deck::Hosts)),
                        cx,
                    )
                    .debug_selector(|| "prefs-hosts".into())
                    .child(icon("right", SUB, 14.)),
                ),
            )
    }
}
