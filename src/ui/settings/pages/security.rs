use super::{Action, *};
use crate::{
    extensions::Installed,
    remote::{DEFAULT_ADDR, Request},
};

fn permissions(entry: &Installed) -> SharedString {
    if entry.package.permissions.is_empty() {
        return "无需额外权限".ui_text();
    }
    entry
        .package
        .permissions
        .iter()
        .map(|permission| permission.name().ui_text().to_string())
        .collect::<Vec<_>>()
        .join(" · ")
        .into()
}

impl Workspace {
    pub(super) fn extension_preferences(&self, width: f32, cx: &Cx) -> Div {
        let installed = &self.extensions.settings.installed;
        let enabled = installed.values().filter(|p| p.enabled).count();
        let mut list = card();
        if installed.is_empty() {
            list = list.child(item().child(icon("extensions", MUTED, 20.)).child(hint(
                "尚未安装扩展。可在市场中添加检视面板、主题、语言包和工具适配器。",
            )));
        }
        for (index, entry) in installed.values().enumerate() {
            if index > 0 {
                list = list.child(divider());
            }
            list = list.child(self.extension_access(entry, index, width, cx));
        }
        let catalog = self.extensions.catalog_size();
        body()
            .child(heading("插件市场").child(tag(format!("{catalog} {}", "项可用".ui_text()))))
            .child(
                setting_row("浏览扩展", "安装前可查看来源、版本与所需权限。").child(
                    self.pref_button(
                        "prefs-market",
                        "打开市场",
                        more(Action::Extensions(market::Page::Market)),
                        cx,
                    ),
                ),
            )
            .child(
                setting_row(
                    "导入本地扩展",
                    "选择 JSON 文件或社区目录，载入后再确认安装。",
                )
                .child(self.pref_button(
                    "prefs-import",
                    "选择文件",
                    more(Action::Import),
                    cx,
                )),
            )
            .child(
                heading("已安装")
                    .child(tag(format!("{enabled} / {}", installed.len())))
                    .child(self.pref_button(
                        "prefs-installed",
                        "管理",
                        more(Action::Extensions(market::Page::Installed)),
                        cx,
                    )),
            )
            .child(list)
    }

    fn extension_access(&self, entry: &Installed, index: usize, width: f32, cx: &Cx) -> Div {
        let package = &entry.package;
        let toggle = if entry.enabled {
            Act::Extensions(market::Action::Disable(package.id.clone()))
        } else {
            more(Action::Enable(package.id.clone()))
        };
        let info = format!(
            "{}  ·  v{}  ·  {}",
            package.kind().ui_text(),
            package.version,
            package.author
        );
        let title = item()
            .child(icon(
                "extensions",
                if entry.enabled { GOLD } else { MUTED },
                18.,
            ))
            .child(detail(package.name.clone(), info))
            .when(width > 400., |el| {
                el.child(label(
                    if entry.enabled {
                        "已启用"
                    } else {
                        "已停用"
                    },
                    SUB,
                    Role::Badge,
                ))
            })
            .child(self.pref_switch(("prefs-extension", index), entry.enabled, toggle, cx));
        col().w_full().min_w_0().flex_shrink_0().child(title).child(
            item()
                .pt_0()
                .child(icon("shield", MUTED, 14.))
                .child(hint(permissions(entry)).flex_1()),
        )
    }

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
        let devices = heading("移动接管").child(self.pref_button(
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
            "本机服务",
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
                "尚无已配对设备。开启服务后，可在「管理设备」中生成配对码。",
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
                    "撤销访问",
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
