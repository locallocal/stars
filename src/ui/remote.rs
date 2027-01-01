use super::*;
use crate::remote::{DEFAULT_ADDR, Request};
fn section() -> Div {
    col()
        .w_full()
        .flex_shrink_0()
        .p(px(18.))
        .gap(px(12.))
        .rounded(px(12.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
}
fn hint(text: &'static str) -> Div {
    div()
        .text_color(rgb(SUB))
        .typography(Role::Hint)
        .child(text.ui_text())
}
impl Workspace {
    pub(super) fn remote_view(&self, cx: &Cx) -> AnyElement {
        let on = self.remote.address.is_some();
        let status = if on { GREEN } else { SUB };
        let header = row()
            .gap(px(10.))
            .child(icon("phone", GOLD, 22.))
            .child(label("移动端连接", MAIN, Role::Page))
            .child(grow())
            .child(dot(status))
            .child(label(
                if on { "已开启" } else { "未开启" },
                status,
                Role::Badge,
            ));
        let address = self.remote.address.as_deref().unwrap_or(DEFAULT_ADDR);
        let power = if on {
            Request::Stop
        } else {
            Request::Start(DEFAULT_ADDR.parse().unwrap())
        };
        let button = self
            .button("remote-power", Act::Remote(power), cx)
            .bg(rgb(RAISED))
            .child(if on {
                label("关闭远程访问", SUB, Role::Body)
            } else {
                label("开启远程访问", GOLD, Role::Emphasis)
            });
        let service_hint = "仅监听本机。请通过 Tailscale Serve 或可信 HTTPS 反向代理打开 Stars 移动端。关闭远程访问会断开设备连接，会话继续运行。";
        let service = section()
            .child(
                row()
                    .gap(px(8.))
                    .child(label("远程访问服务", MAIN, Role::Heading))
                    .child(grow())
                    .child(button),
            )
            .child(label(format!("http://{address}"), BLUE, Role::Code))
            .child(hint(service_hint));
        let pairing_hint = "配对后可查看任务摘要和暂存区变更，向 Agent 下发指令，审批任务、切换账号和提交 Git。仅向可信设备提供一次性配对码。";
        let pairing = section()
            .child(
                row()
                    .gap(px(8.))
                    .child(label("配对新设备", MAIN, Role::Heading))
                    .child(grow())
                    .when(on, |r| {
                        r.child(
                            self.button("new-code", Act::Remote(Request::Pair), cx)
                                .bg(rgb(RAISED))
                                .child(label("生成配对码", GOLD, Role::Emphasis)),
                        )
                    }),
            )
            .when_some(self.remote.code.clone(), |d, code| {
                d.child(
                    row()
                        .gap(px(14.))
                        .child(label(
                            format!("{}  {}", &code[..4], &code[4..]),
                            GOLD,
                            Role::Metric,
                        ))
                        .child(tag("3 min · 1×")),
                )
            })
            .child(hint(pairing_hint));
        let mut devices = section().child(
            row()
                .gap(px(8.))
                .child(label("已配对设备", MAIN, Role::Heading))
                .child(tag(self.remote.devices.len().to_string()))
                .child(grow())
                .child(self.glyph("refresh-device", "reload", Act::Remote(Request::Status), cx)),
        );
        if self.remote.devices.is_empty() {
            devices = devices.child(hint("暂无设备"));
        }
        for (id, name) in &self.remote.devices {
            devices = devices.child(
                row()
                    .gap(px(9.))
                    .child(icon("phone", BLUE, 16.))
                    .child(label(name.clone(), MAIN, Role::Emphasis).truncate())
                    .child(keycap(format!("#{id}")))
                    .child(grow())
                    .child(
                        self.button(
                            ("unpair", *id as usize),
                            Act::Remote(Request::Revoke(*id)),
                            cx,
                        )
                        .child(label("取消设备授权", GOLD, Role::Body)),
                    ),
            );
        }
        let bridge_hint = "微信（企业微信机器人）、Slack、飞书可使用独立桥接进程。配置允许的会话和成员后，用配对码绑定。";
        let bridge = section()
            .child(label("消息平台集成", MAIN, Role::Heading))
            .child(hint(bridge_hint))
            .child(label("docs/bridge.md", BLUE, Role::Code));
        col()
            .id("remote-page")
            .size_full()
            .overflow_y_scroll()
            .p(px(24.))
            .gap(px(16.))
            .child(header)
            .child(service)
            .child(pairing)
            .child(devices)
            .child(bridge)
            .into_any_element()
    }
}
