use super::{Action, *};
use crate::extensions::themes::NAV_ACCENT;
use crate::remote::{DEFAULT_ADDR, Request};

impl Workspace {
    // Keep the service switch reachable while scrolling through paired devices.
    pub(in crate::ui::settings) fn remote_controls(&self, cx: &Cx) -> Div {
        let on = self.remote.address.is_some();
        let mut controls = row()
            .flex_none()
            .gap(px(10.))
            .child(self.page_refresh("refresh-device", Act::Remote(Request::Status), cx))
            .child(div().w(px(1.)).h(px(18.)).bg(rgb(BORDER)))
            .child(label(
                if on { "已开启" } else { "未开启" },
                if on { GREEN } else { SUB },
                Role::Body,
            ));
        if let Ok(addr) = DEFAULT_ADDR.parse() {
            let request = if on {
                Request::Stop
            } else {
                Request::Start(addr)
            };
            let title = if on {
                "关闭远程访问"
            } else {
                "开启远程访问"
            };
            controls = controls.child(
                self.pref_switch("remote-power", on, Act::Remote(request), cx)
                    .debug_selector(|| "remote-power".into())
                    .tooltip(layout::hint(title.ui_text(), None)),
            );
        }
        controls
    }

    pub(super) fn remote_preferences(&self, width: f32, cx: &Cx) -> Div {
        let address = self.remote.address.as_deref().unwrap_or(DEFAULT_ADDR);
        let service_hint = "仅监听本机。请通过 Tailscale Serve 或可信 HTTPS 反向代理打开 Stars 移动端。关闭远程访问会断开设备连接，会话继续运行。";
        let service = card()
            .debug_selector(|| "remote-service".into())
            .child(item().child(icon("globe", NAV_ACCENT, 18.)).child(label(
                format!("http://{address}"),
                MAIN,
                Role::Code,
            )))
            .child(item().pt_0().child(hint(service_hint)));
        let bridge_hint = "微信（企业微信机器人）、Slack、飞书可使用独立桥接进程。配置允许的会话和成员后，用配对码绑定。";
        let bridge = card().child(
            item()
                .flex_wrap()
                .child(hint(bridge_hint).flex_1().min_w(px(220.)))
                .child(
                    self.pref_button(
                        "bridge-guide",
                        "查看配置文档",
                        more(Action::BridgeGuide),
                        cx,
                    )
                    .child(icon("open", SUB, 13.)),
                ),
        );
        body()
            .child(section("远程访问服务"))
            .child(service)
            .child(section("配对新设备"))
            .child(self.pairing_preferences(cx))
            .child(
                row()
                    .gap(px(8.))
                    .child(section("已配对设备"))
                    .child(tag(self.remote.devices.len().to_string())),
            )
            .child(self.device_access(width, cx))
            .child(section("消息平台集成"))
            .child(bridge)
    }

    fn pairing_preferences(&self, cx: &Cx) -> Div {
        let pairing_hint = "配对后可查看任务摘要和暂存区变更，向 Agent 下发指令，审批任务、切换账号和提交 Git。仅向可信设备提供一次性配对码。";
        let pairing = card().child(item().child(hint(pairing_hint)));
        if self.remote.address.is_none() {
            return pairing.child(
                item()
                    .pt_0()
                    .child(hint("开启远程访问后，即可生成一次性配对码。")),
            );
        }
        let mut actions = item().pt_0().flex_wrap().child(
            self.pref_button("new-code", "生成配对码", Act::Remote(Request::Pair), cx)
                .debug_selector(|| "new-code".into())
                .child(icon("plus", NAV_ACCENT, 14.)),
        );
        if let Some((left, right)) = self
            .remote
            .code
            .as_deref()
            .and_then(|code| code.split_at_checked(4))
        {
            actions = actions
                .child(
                    label(format!("{left}  {right}"), NAV_ACCENT, Role::Metric)
                        .debug_selector(|| "pairing-code".into()),
                )
                .child(hint("3 分钟内有效，仅可使用一次"));
        }
        pairing.child(actions)
    }

    fn device_access(&self, width: f32, cx: &Cx) -> Div {
        let mut devices = card().debug_selector(|| "paired-devices".into());
        if self.remote.devices.is_empty() {
            return devices.child(item().child(hint("暂无设备")));
        }
        for (i, (id, name)) in self.remote.devices.iter().enumerate() {
            let id = *id;
            if i > 0 {
                devices = devices.child(divider());
            }
            let confirming = self.settings.pages.pending_revoke == Some(id);
            let title = item()
                .child(icon("phone", SUB, 18.))
                .child(detail(name.clone(), format!("#{id}")));
            let actions = if confirming {
                row()
                    .gap(px(6.))
                    .child(
                        self.pref_button(
                            "prefs-cancel-revoke",
                            "取消",
                            more(Action::ConfirmRevoke(None)),
                            cx,
                        )
                        .debug_selector(|| "prefs-cancel-revoke".into()),
                    )
                    .child(
                        self.pref_control("prefs-confirm-revoke", more(Action::Revoke(id)), cx)
                            .debug_selector(|| "prefs-confirm-revoke".into())
                            .child(label("确认撤销", RED, Role::Body)),
                    )
            } else {
                row().child(
                    self.pref_button(
                        ("prefs-revoke", id as usize),
                        "取消设备授权",
                        more(Action::ConfirmRevoke(Some(id))),
                        cx,
                    )
                    .debug_selector(move || format!("prefs-revoke-{id}")),
                )
            };
            devices = if confirming && px(width) < Role::Body.width_for(43) + px(115.) {
                devices
                    .child(title)
                    .child(item().pt_0().child(actions.flex_wrap()))
            } else {
                devices.child(title.child(actions.flex_none()))
            };
        }
        devices
    }
}
