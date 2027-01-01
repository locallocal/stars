use super::{Action, *};

impl Workspace {
    pub(super) fn privacy_preferences(&self, cx: &Cx) -> Div {
        let shown = self.settings.pages.show_data_path;
        let folder = self.settings_directory();
        let storage = match folder {
            Some(path) if shown => path.to_string_lossy().into_owned().into(),
            Some(_) => "完整路径已隐藏".ui_text(),
            None => "应用数据目录不可用".ui_text(),
        };
        let mut page = body().child(section("本地数据"));
        if folder.is_some() {
            page = page.child(
                setting_row(
                    "显示数据目录路径",
                    "离开此页后会再次隐藏。可在通用设置中查看和更改目录。",
                )
                .child(self.pref_switch(
                    "prefs-data-visible",
                    shown,
                    more(Action::ShowPath),
                    cx,
                )),
            );
        }
        let location = col()
            .gap(px(7.))
            .min_w_0()
            .flex_1()
            .child(label("Stars 数据目录", MAIN, Role::Body))
            .child(
                div()
                    .id("prefs-data-location")
                    .w_full()
                    .overflow_x_scroll()
                    .child(label(storage, SUB, Role::Code)),
            );
        let mut card_body = item().child(location);
        if folder.is_some() {
            card_body = card_body.child(self.pref_button(
                "prefs-data-open",
                "打开目录",
                more(Action::OpenFolder),
                cx,
            ));
        }
        page = page
            .child(card().child(card_body))
            .child(hint(
                "项目索引、账号预算和会话用量保存在本机。Stars 不保存终端原始输出。原生对话日志由各 CLI 管理。",
            ))
            .child(
                setting_row(
                    "新会话读取 CLI 日志",
                    "关闭后，新会话不再自动读取对话和用量日志。运行中的会话不受影响。",
                )
                .child(self.pref_switch(
                    "prefs-native-logs",
                    self.settings.prefs.terminal.native_logs,
                    more(Action::NativeLogs),
                    cx,
                )),
            );
        page.child(section("扩展权限")).child(
            setting_row(
                "已授权扩展",
                "查看已安装扩展的权限，停用或移除不再使用的扩展。",
            )
            .child(self.pref_button(
                "prefs-permissions",
                "查看权限",
                Act::Settings(settings::Action::Open(Page::Extensions)),
                cx,
            )),
        )
    }
}
