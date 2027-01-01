use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::remote::{DEFAULT_ADDR, Request};

fn section(symbol: &'static str, text: &'static str, accent: u32) -> Div {
    deck::card().child(
        row()
            .gap(px(10.))
            .child(deck::tile(symbol, accent))
            .child(deck_title(text).whitespace_normal()),
    )
}

impl Workspace {
    fn remote_header(&self, on: bool, cx: &Cx) -> Div {
        let button = if on {
            self.page_secondary("remote-power", Act::Remote(Request::Stop), cx)
                .child(label("关闭远程访问", MAIN, Role::Body))
        } else {
            let start = Request::Start(DEFAULT_ADDR.parse().expect("valid default listen address"));
            self.page_primary("remote-power", Act::Remote(start), cx)
                .child(icon("globe", CANVAS, 16.))
                .child(label("开启远程访问", CANVAS, Role::Emphasis))
        };
        deck::header(
            "phone",
            "移动端连接",
            "从手机查看会话、发送指令，管理已配对的设备。",
        )
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(self.page_refresh("refresh-device", Act::Remote(Request::Status), cx))
        .child(
            button
                .debug_selector(|| "remote-power".into())
                .h(deck::button_height() + px(4.)),
        )
    }

    fn remote_service(&self, width: f32) -> Div {
        let on = self.remote.address.is_some();
        let address = self.remote.address.as_deref().unwrap_or(DEFAULT_ADDR);
        let status = if on { GREEN } else { SUB };
        let service_hint = "仅监听本机。请通过 Tailscale Serve 或可信 HTTPS 反向代理打开 Stars 移动端。关闭远程访问会断开设备连接，会话继续运行。";
        let info = col()
            .flex_1()
            .min_w_0()
            .gap(px(9.))
            .child(
                row()
                    .gap(px(12.))
                    .flex_wrap()
                    .child(label("远程访问服务", MAIN, Role::Page).whitespace_normal())
                    .child(row().gap(px(6.)).child(dot(status)).child(label(
                        if on { "已开启" } else { "未开启" },
                        status,
                        Role::Hint,
                    ))),
            )
            .child(label(format!("http://{address}"), NAV_ACCENT, Role::Code))
            .child(deck_text(service_hint, SUB));
        deck::intro()
            .debug_selector(|| "remote-service".into())
            .child(info)
            .when(px(width) >= Role::Body.width_for(48) + px(350.), |d| {
                d.child(deck::orbit(
                    ["terminal", "phone", "chat"]
                        .map(|name| icon(name, NAV_ACCENT, 18.).into_any_element()),
                ))
            })
    }

    fn remote_pairing(&self, cx: &Cx) -> Div {
        let pairing_hint = "配对后可查看任务摘要和暂存区变更，向 Agent 下发指令，审批任务、切换账号和提交 Git。仅向可信设备提供一次性配对码。";
        section("pair", "配对新设备", BLUE)
            .child(deck_text(pairing_hint, SUB))
            .when_some(self.remote.code.as_ref(), |d, code| {
                d.child(
                    row()
                        .gap(px(14.))
                        .flex_wrap()
                        .child(label(
                            format!("{}  {}", &code[..4], &code[4..]),
                            NAV_ACCENT,
                            Role::Metric,
                        ))
                        .child(tag("3 min · 1×")),
                )
            })
            .when(self.remote.address.is_some(), |d| {
                d.child(
                    row().child(
                        self.page_primary("new-code", Act::Remote(Request::Pair), cx)
                            .debug_selector(|| "new-code".into())
                            .child(icon("plus", CANVAS, 15.))
                            .child(label("生成配对码", CANVAS, Role::Emphasis)),
                    ),
                )
            })
    }

    fn remote_devices(&self, cx: &Cx) -> Div {
        let mut devices = deck::card().flex_none().child(
            row()
                .gap(px(10.))
                .child(deck::tile("phone", GREEN))
                .child(deck_title("已配对设备"))
                .child(tag(self.remote.devices.len().to_string())),
        );
        if self.remote.devices.is_empty() {
            devices = devices.child(deck_text("暂无设备", MUTED));
        }
        for (id, name) in &self.remote.devices {
            devices = devices.child(
                row()
                    .gap(px(9.))
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .pt(px(12.))
                    .child(icon("phone", SUB, 16.))
                    .child(
                        label(name.clone(), MAIN, Role::Emphasis)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(keycap(format!("#{id}")).flex_none())
                    .child(grow())
                    .child(
                        self.page_secondary(
                            ("unpair", *id as usize),
                            Act::Remote(Request::Revoke(*id)),
                            cx,
                        )
                        .child(label("取消设备授权", RED, Role::Body)),
                    ),
            );
        }
        devices
    }

    pub(super) fn remote_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let bridge_hint = "微信（企业微信机器人）、Slack、飞书可使用独立桥接进程。配置允许的会话和成员后，用配对码绑定。";
        let bridge = section("chat", "消息平台集成", NAV_ACCENT)
            .child(deck_text(bridge_hint, SUB))
            .child(label("docs/bridge.md", BLUE, Role::Code));
        let available = width - 2. * deck::INSET;
        let pairing = self.remote_pairing(cx);
        let cards = if px(available) >= Role::Body.width_for(76) + px(96.) {
            div()
                .flex()
                .flex_row()
                .flex_none()
                .gap(px(deck::GAP))
                .child(pairing.flex_1())
                .child(bridge.flex_1())
        } else {
            col()
                .flex_none()
                .gap(px(deck::GAP))
                .child(pairing)
                .child(bridge)
        };
        deck::page()
            .child(self.remote_header(self.remote.address.is_some(), cx))
            .child(scrollbars::page_viewport(
                deck::body("remote-page")
                    .child(self.remote_service(available))
                    .child(cards)
                    .child(self.remote_devices(cx)),
                cx,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Cmd, Deck, Request};
    use crate::ui::tests::{act, fixture};
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, point, px, size};

    #[gpui::test]
    fn mobile_controls_stay_above_a_scrolling_device_list(cx: &mut TestAppContext) {
        let (view, cx, commands) = fixture(cx);
        cx.simulate_resize(size(px(1360.), px(780.)));
        act(&view, cx, Act::Deck(Some(Deck::Remote)));
        let power = cx.debug_bounds("remote-power").unwrap();
        cx.simulate_click(power.center(), Modifiers::none());
        assert!(
            commands
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Remote(Request::Start(_))))
        );

        view.update(cx, |workspace, cx| {
            workspace.remote.address = Some("127.0.0.1:7827".into());
            workspace.remote.devices = (1..=24).map(|id| (id, format!("Device {id}"))).collect();
            cx.notify();
        });
        cx.run_until_parked();
        let power = cx.debug_bounds("remote-power").unwrap();
        let service = cx.debug_bounds("remote-service").unwrap();
        let pair = cx.debug_bounds("new-code").unwrap();
        cx.simulate_click(pair.center(), Modifiers::none());
        assert!(
            commands
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Remote(Request::Pair)))
        );
        cx.simulate_event(ScrollWheelEvent {
            position: service.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-180.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("remote-service").unwrap().top() < service.top());
        assert_eq!(cx.debug_bounds("remote-power").unwrap(), power);
        let refresh = cx.debug_bounds("tool-refresh").unwrap();
        cx.simulate_click(refresh.center(), Modifiers::none());
        assert!(
            commands
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Remote(Request::Status)))
        );
        cx.simulate_click(power.center(), Modifiers::none());
        assert!(
            commands
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Remote(Request::Stop)))
        );
    }
}
