use super::{Action, *};
use crate::remote::{DEFAULT_ADDR, Request};

impl Workspace {
    pub(super) fn privacy_preferences(&self, width: f32, cx: &Cx) -> Div {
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
                setting_row("显示数据目录路径", "仅在此页面显示完整路径。").child(
                    self.pref_switch("prefs-data-visible", shown, more(Action::ShowPath), cx),
                ),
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
        let devices = heading("移动端连接").child(self.pref_button(
            "prefs-devices",
            "管理设备",
            Act::Deck(Some(Deck::Remote)),
            cx,
        ));
        page = page
            .child(card().child(card_body))
            .child(hint(
                "项目索引、账号预算和会话用量保存在本机。Stars 不保存终端原始输出。原生对话日志由各 CLI 管理。",
            ))
            .child(setting_row("新会话读取 CLI 日志", "关闭后，新会话不再自动读取对话和用量日志。运行中的会话不受影响。")
                .child(self.pref_switch("prefs-native-logs",self.settings.prefs.terminal.native_logs,more(Action::NativeLogs),cx)))
            .child(devices);
        let on = self.remote.address.is_some();
        let address = self.remote.address.as_deref().unwrap_or(DEFAULT_ADDR);
        let service = setting_row(
            "远程访问服务",
            format!(
                "{}  ·  {address}",
                if on {
                    "已开启".ui_text()
                } else {
                    "未开启".ui_text()
                }
            ),
        );
        if let Ok(addr) = DEFAULT_ADDR.parse() {
            let toggle = Act::Remote(if on {
                Request::Stop
            } else {
                Request::Start(addr)
            });
            page = page.child(service.child(self.pref_switch("prefs-service", on, toggle, cx)));
        }
        if self.remote.devices.is_empty() {
            page = page.child(hint(
                "尚无已配对设备。开启远程访问后，可在「管理设备」中生成配对码。",
            ));
        } else {
            page = page.child(self.device_access(width, cx));
        }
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

    fn device_access(&self, width: f32, cx: &Cx) -> Div {
        let mut devices = card();
        for (i, (id, name)) in self.remote.devices.iter().enumerate() {
            let confirming = self.settings.pages.pending_revoke == Some(*id);
            let title = item()
                .child(icon("phone", SUB, 18.))
                .child(detail(name.clone(), format!("#{id}")));
            let actions = if confirming {
                row()
                    .gap(px(6.))
                    .child(self.pref_button(
                        "prefs-cancel-revoke",
                        "取消",
                        more(Action::ConfirmRevoke(None)),
                        cx,
                    ))
                    .child(
                        self.button("prefs-confirm-revoke", more(Action::Revoke(*id)), cx)
                            .bg(rgb(RAISED))
                            .child(label("确认撤销", RED, Role::Body)),
                    )
            } else {
                row().child(self.pref_button(
                    ("prefs-revoke", i),
                    "取消设备授权",
                    more(Action::ConfirmRevoke(Some(*id))),
                    cx,
                ))
            };
            if i > 0 {
                devices = devices.child(divider());
            }
            devices = if confirming && width < 400. {
                devices.child(title).child(item().pt_0().child(actions))
            } else {
                devices.child(title.child(actions))
            };
        }
        devices
    }
}
