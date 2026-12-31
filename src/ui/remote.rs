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
        .text_size(ui_px(12.))
        .line_height(px(20.))
        .child(text.ui_text())
}
impl Workspace {
    pub(super) fn remote_view(&self, cx: &Cx) -> AnyElement {
        let on = self.remote.address.is_some();
        let status = if on { GREEN } else { SUB };
        let mut page=col().id("remote-page").size_full().overflow_y_scroll().p(px(24.)).gap(px(16.))
            .child(row().gap(px(10.)).child(icon("phone",GOLD,22.)).child(label("移动接管",MAIN,19.).font_weight(FontWeight::SEMIBOLD))
                .child(grow()).child(dot(status)).child(label(if on{"已开启"}else{"未开启"},status,12.)))
            .child(section()
                .child(row().gap(px(8.)).child(label("本机服务",MAIN,14.)).child(grow())
                    .child(self.button("remote-power",Act::Remote(if on{Request::Stop}else{Request::Start(DEFAULT_ADDR.parse().unwrap())}),cx)
                    .bg(rgb(RAISED)).child(label(if on{"停止服务"}else{"开启服务"},if on{SUB}else{GOLD},13.))))
                .child(mono(format!("http://{}",self.remote.address.as_deref().unwrap_or(DEFAULT_ADDR)),BLUE,14.))
                .child(hint("仅监听本机。手机请通过 Tailscale Serve 或可信 HTTPS 反向代理打开伴侣。停止服务会断开接管，会话继续运行。")))
            .child(section()
                .child(row().gap(px(8.)).child(label("配对新设备",MAIN,14.)).child(grow())
                    .when(on,|e|e.child(self.button("new-code",Act::Remote(Request::Pair),cx).bg(rgb(RAISED)).child(label("生成配对码",GOLD,13.)))))
                .when_some(self.remote.code.clone(),|e,code|e.child(row().gap(px(14.)).child(mono(format!("{}  {}",&code[..4],&code[4..]),GOLD,25.)).child(tag("3 min · 1×"))))
                .child(hint("配对后可查看任务摘要和暂存区 Diff，向 Agent 下发指令，审批任务、切换账号和提交 Git。仅向可信设备提供一次性配对码。")));
        let mut devices = section().child(
            row()
                .gap(px(8.))
                .child(label("已配对设备", MAIN, 14.))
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
                    .child(label(name.clone(), MAIN, 13.).truncate())
                    .child(tag(format!("#{id}")))
                    .child(grow())
                    .child(
                        self.button(
                            ("unpair", *id as usize),
                            Act::Remote(Request::Revoke(*id)),
                            cx,
                        )
                        .child(label("撤销访问", GOLD, 12.)),
                    ),
            );
        }
        page=page.child(devices).child(section().child(label("消息桥接",MAIN,14.)).child(hint("微信（企业微信机器人）、Slack、飞书可使用独立桥接进程。配置允许的会话和成员后，用配对码绑定。")).child(mono("docs/bridge.md",BLUE,12.)));
        page.into_any_element()
    }
}
