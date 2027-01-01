use super::*;
mod picker;

// A small, live representation of the workspace palette. Raw swatches deliberately
// bypass the current theme, so the light and dark samples keep their own colors.
fn miniature(light: Option<bool>, day: usize, night: usize, height: f32, chosen: bool) -> Div {
    let palette = THEMES[if light == Some(false) { night } else { day }].1;
    let c = palette.colors;
    let bg = gpui::rgb(c[0]);
    let track = if palette.light { 0xa6b0c1 } else { 0x495469 };
    let mut rail = col()
        .relative()
        .w(relative(0.31))
        .h_full()
        .px(px(9.))
        .pt(px(9.))
        .gap(px(height * 0.075))
        .rounded_l(px(7.))
        .bg(gpui::rgb(c[1]))
        .child(icon("logo", GOLD, height * 0.14).text_color(gpui::rgb(0xf5a623)));
    for (i, w) in [0.57, 0.88, 0.63, 0.75, 0.48].into_iter().enumerate() {
        rail = rail.child(
            row()
                .relative()
                .h(px(5.))
                .gap(px(5.))
                .when(i == 2, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(-4.))
                            .right(px(-4.))
                            .h(px(height * 0.092))
                            .rounded(px(3.))
                            .bg(gpui::rgba(0xf5a62342)),
                    )
                })
                .child(div().rounded_full().size(px(5.)).bg(gpui::rgb(track)))
                .child(
                    div()
                        .rounded(px(2.))
                        .h(px(4.))
                        .w(relative(w))
                        .bg(gpui::rgb(track)),
                ),
        );
    }
    let mut code = col()
        .relative()
        .flex_1()
        .h_full()
        .pt(px(height * 0.12))
        .px(px(12.))
        .gap(px(height * 0.075));
    if light.is_none() {
        code = code.child(
            canvas(
                |_, _, _| (),
                move |b, _, win, _| {
                    let mut path = PathBuilder::fill();
                    path.move_to(b.top_right() - point(b.size.width * 0.21, px(0.)));
                    let dx = point(px(7.), px(0.));
                    let dy = point(px(0.), px(7.));
                    path.line_to(b.top_right() - dx);
                    path.curve_to(b.top_right() + dy, b.top_right());
                    path.line_to(b.bottom_right() - dy);
                    path.curve_to(b.bottom_right() - dx, b.bottom_right());
                    path.line_to(b.bottom_left());
                    path.close();
                    if let Ok(shape) = path.build() {
                        win.paint_path(shape, gpui::rgb(THEMES[night].1.colors[0]));
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    }
    code = code.child(
        row()
            .w_full()
            .gap(px(6.))
            .pb(px(6.))
            .border_b_1()
            .border_color(gpui::rgba((track << 8) | 0x73))
            .children([0.20, 0.33].into_iter().map(|w| {
                div()
                    .h(px(5.))
                    .w(relative(w))
                    .rounded(px(2.))
                    .bg(gpui::rgb(track))
            })),
    );
    for (i, (w, ink)) in [
        (0.53, 0x9a8af8),
        (0.84, c[12]),
        (0.69, c[11]),
        (0.62, c[13]),
        (0.25, c[13]),
    ]
    .into_iter()
    .enumerate()
    {
        code = code.child(
            div()
                .h(px(4.))
                .w(relative(w))
                .ml(px(if matches!(i, 1 | 2) { 11. } else { 0. }))
                .rounded(px(3.))
                .bg(gpui::rgba((ink << 8) | 0xa6)),
        );
    }
    row()
        .relative()
        .w_full()
        .h(px(height))
        .rounded(px(9.))
        .overflow_hidden()
        .border_color(rgb(if chosen { GOLD } else { LINE }))
        .when(chosen, |d| d.border_2())
        .when(!chosen, |d| d.border_1())
        .bg(bg)
        .child(rail)
        .child(code)
        .when(chosen, |d| {
            d.child(
                row()
                    .absolute()
                    .right(px(7.))
                    .top(px(7.))
                    .size(px(23.))
                    .justify_center()
                    .rounded_full()
                    .bg(gpui::rgb(0xf5a623))
                    .child(icon("check", CANVAS, 14.).text_color(gpui::rgb(0x141822))),
            )
        })
}

impl Workspace {
    pub(super) fn general_page(&self, w: f32, h: f32, cx: &Cx) -> Div {
        let prefs = &self.settings.prefs;
        let p = &self.extensions.settings;
        let active = (!p.follow_system).then(themes::is_light);
        let spacious = w > 690.;
        let height = (w * 0.142).min(h * 0.16).clamp(92., 148.);
        let mut choices = row()
            .w_full()
            .gap(px(if spacious { 32. } else { 12. }))
            .justify_between();
        for (i, (mode, title, symbol)) in [
            (Some(true), "浅色", "sun"),
            (Some(false), "深色", "moon"),
            (None, "跟随系统", "auto"),
        ]
        .into_iter()
        .enumerate()
        {
            let chosen = active == mode;
            let tint = if chosen { GOLD } else { MAIN };
            choices = choices.child(
                self.button(("appearance", i), act(Action::Mode(mode)), cx)
                    .flex_col()
                    .h_auto()
                    .min_w_0()
                    .flex_1()
                    .max_w(px(295.))
                    .px(px(if spacious { 8. } else { 0. }))
                    .py(px(4.))
                    .gap(px(10.))
                    .child(miniature(
                        mode,
                        p.palette_index(true),
                        p.palette_index(false),
                        height,
                        chosen,
                    ))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon(symbol, if chosen { GOLD } else { SUB }, 17.))
                            .child(
                                label(
                                    title,
                                    tint,
                                    if chosen { Role::Emphasis } else { Role::Body },
                                )
                                .truncate(),
                            ),
                    ),
            );
        }
        let col_w = (w * 0.18).clamp(f32::from(Role::Body.width_for(14)), 178.);
        let field_w = (w - col_w - 10.).min(404.);
        let field = |title: &'static str, kind| {
            row()
                .gap(px(10.))
                .child(
                    label(title, MAIN, Role::Body)
                        .w(px(col_w))
                        .whitespace_normal(),
                )
                .child(self.selector(kind, field_w, cx))
        };
        let mut form = col().w_full().gap(px(12.));
        if p.follow_system {
            let title_width = Role::Body.width_for(14).max(px(128.));
            if px(w) > (title_width + Role::Body.width_for(31)) * 2. + px(40.) {
                form =
                    form.child(row().gap(px(24.)).children(
                        [(true, "浅色主题"), (false, "深色主题")].into_iter().map(
                            |(light, title)| {
                                row()
                                    .flex_1()
                                    .gap(px(8.))
                                    .child(
                                        label(title, MAIN, Role::Body)
                                            .w(title_width)
                                            .whitespace_normal(),
                                    )
                                    .child(self.selector(
                                        MenuKind::Theme(light),
                                        (w - 24.) / 2. - f32::from(title_width) - 8.,
                                        cx,
                                    ))
                            },
                        ),
                    ));
            } else {
                form = form
                    .child(field("浅色主题", MenuKind::Theme(true)))
                    .child(field("深色主题", MenuKind::Theme(false)));
            }
        } else {
            form = form.child(field("配色主题", MenuKind::Theme(themes::is_light())));
        }
        form = form.child(field("界面语言", MenuKind::Language));
        let gap = if h >= 800. { 21. } else { 16. };
        let group = || {
            col()
                .w_full()
                .pt(px(gap))
                .gap(px(14.))
                .border_t_1()
                .border_color(rgb(BORDER))
        };
        col()
            .w_full()
            .gap(px(gap))
            .child(
                col()
                    .gap(px(14.))
                    .child(section("外观与语言"))
                    .child(choices)
                    .child(form),
            )
            .child(self.background_settings(group(), w, h, col_w, cx))
            .child(
                group()
                    .child(section("字体"))
                    .child(self.font_rows(w, col_w, cx)),
            )
            .child(
                group()
                    .gap(px(6.))
                    .child(section("启动与退出"))
                    .child(
                        setting_row("启动时恢复上次工作区", "")
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .child(self.pref_switch(
                                "restore-recent",
                                prefs.restore,
                                act(Action::Restore),
                                cx,
                            )),
                    )
                    .child(
                        setting_row("有会话运行时，退出前确认", "").child(self.pref_switch(
                            "confirm-quit",
                            prefs.confirm_quit,
                            act(Action::ConfirmQuit),
                            cx,
                        )),
                    ),
            )
            .child(self.storage_settings(group(), cx))
    }

    fn font_rows(&self, w: f32, title_width: f32, cx: &Cx) -> Div {
        let prefs = &self.settings.prefs;
        let stacked = px(w) < (Role::Body.width_for(65) + px(190.)).max(px(745.));
        let left = if stacked { w } else { (w * 0.64).min(610.) };
        let field = |terminal: bool, title: &'static str, font_size: u8| {
            let stepper = row()
                .h(px(35.))
                .flex_shrink_0()
                .rounded(px(6.))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(LINE))
                .gap(px(3.))
                .child(self.glyph(
                    if terminal {
                        "terminal-smaller"
                    } else {
                        "ui-smaller"
                    },
                    "minus",
                    act(Action::Size {
                        terminal,
                        delta: -1,
                    }),
                    cx,
                ))
                .child(
                    label(format!("{font_size} px"), MAIN, Role::Number)
                        .w(px(56.))
                        .text_center(),
                )
                .child(self.glyph(
                    if terminal {
                        "terminal-bigger"
                    } else {
                        "ui-bigger"
                    },
                    "plus",
                    act(Action::Size { terminal, delta: 1 }),
                    cx,
                ));
            let above = px(left - title_width - 138.) < Role::Body.width_for(18);
            let controls = row()
                .gap(px(10.))
                .child(self.selector(
                    if terminal {
                        MenuKind::TerminalFont
                    } else {
                        MenuKind::UiFont
                    },
                    if above {
                        left - 128.
                    } else {
                        left - title_width - 138.
                    },
                    cx,
                ))
                .child(stepper);
            let name = label(title, MAIN, Role::Body).whitespace_normal();
            if above {
                col().gap(px(6.)).child(name).child(controls)
            } else {
                row()
                    .gap(px(10.))
                    .child(name.w(px(title_width)))
                    .child(controls)
            }
        };
        let preview = col()
            .min_w_0()
            .flex_1()
            .justify_center()
            .gap(px(7.))
            .px(px(18.))
            .py(px(10.))
            .bg(rgb(CODE))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(7.))
            .child(label("星辰大海   Aa   0123", MAIN, Role::Body).truncate())
            .child(
                self.terminal_preview(row())
                    .gap(px(6.))
                    .child(icon("right", GREEN, 15.))
                    .child(div().truncate().child("cargo run"))
                    .child(
                        div()
                            .h(px(prefs.terminal.font_size as f32 + 3.))
                            .w(px(2.))
                            .bg(caret::color()),
                    ),
            );
        div()
            .flex()
            .when(stacked, |d| d.flex_col())
            .gap(px(if stacked { 12. } else { 26. }))
            .child(
                col()
                    .w(px(left))
                    .gap(px(12.))
                    .child(field(false, "界面字体", prefs.ui_size))
                    .child(field(true, "终端字体", prefs.terminal.font_size)),
            )
            .child(preview)
    }
}
