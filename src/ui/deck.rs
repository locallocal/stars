use super::*;
use crate::ui::settings::shortcuts::Binding;
impl Workspace {
    pub(super) fn open_run_preview(&mut self, session: i64, target: String) {
        self.run_bounds.set(None);
        self.run_preview = Some((session, target));
        self.send(Cmd::RunPreview(self.run_preview.clone()));
    }
    pub(super) fn close_run_preview(&mut self) {
        if self.run_preview.take().is_some() {
            self.send(Cmd::RunPreview(None));
        }
        self.run_bounds.set(None);
    }
    pub(super) fn run_surface(&self, _cx: &Cx) -> AnyElement {
        let tx = self.tx.clone();
        let last = self.run_bounds.clone();
        let show = self.dialog.active.is_none();
        let live = self.run_preview.is_some();
        col()
            .flex_1()
            .min_h_0()
            .relative()
            .justify_center()
            .items_center()
            .gap(px(9.))
            .bg(rgb(CODE))
            .rounded(px(7.))
            .child(icon("browser", if live { BLUE } else { MUTED }, 21.))
            .child(label(
                if live {
                    "在本机 WebKit 中预览"
                } else {
                    "选择 Worker 并打开本机页面"
                },
                SUB,
                Role::Hint,
            ))
            .when(live, |el| {
                el.child(
                    canvas(
                        |_, _, _| (),
                        move |area, _, win, _| {
                            let area = area.intersect(&win.content_mask().bounds);
                            let origin = win.bounds().origin + area.origin;
                            let bounds = if show
                                && area.size.height >= px(115.)
                                && area.size.width >= px(300.)
                            {
                                [origin.x, origin.y, area.size.width, area.size.height]
                                    .map(|n| f32::from(n) as f64)
                            } else {
                                [0.; 4]
                            };
                            if last.get() != Some(bounds)
                                && tx.try_send(Cmd::RunBounds(bounds)).is_ok()
                            {
                                last.set(Some(bounds));
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .into_any_element()
    }
    pub(super) fn field(&mut self, title: &str, value: &str, field: Field) {
        self.dialog.form = Default::default();
        self.dialog.form.insert(value);
        self.dialog.form_scroll = ScrollHandle::new();
        self.dialog.form_scroll.scroll_to_bottom();
        self.marked.clear();
        self.dialog.active = Some(Dialog::Field(title.into(), field));
    }
    pub(super) fn navigation(&self, compact: bool, cx: &Cx) -> Div {
        let items = [
            (Deck::Runs, "runs", "星阵编排", "", self.runs.needs()),
            (Deck::Race, "race", "竞速", "Race", 0),
            (Deck::Bots, "bots", "星使", "Bots", self.bots.needs()),
            (Deck::Issues, "issues", "任务", "Issues", 0),
        ];
        let mut list = col().gap(px(3.)).flex_shrink_0();
        for (d, symbol, label_cn, label_en, n) in items {
            let selected = self.deck == Some(d);
            let color = if n > 0 {
                GOLD
            } else if selected {
                BLUE
            } else {
                SUB
            };
            let caption = if d == Deck::Runs {
                self.shortcut_label(Binding::Runs)
            } else if d == Deck::Bots && self.bots.count() > 0 {
                format!("Bots · {}", self.bots.count())
            } else {
                label_en.into()
            };
            let action = if d == Deck::Bots && n > 0 && !selected {
                Act::Bots(bots::Action::Inbox)
            } else {
                Act::Deck((!selected).then_some(d))
            };
            list = list.child(
                self.button(symbol, action, cx)
                    .relative()
                    .when(selected, |el| el.bg(rgb(0x172a3a)))
                    .when(compact, |el| el.size(px(31.)).px_0().justify_center())
                    .child(icon(symbol, color, 16.))
                    .when(!compact, |el| {
                        let title = label_cn.ui_text();
                        let show_caption = n > 0
                            || d == Deck::Runs
                            || (title.as_ref() != caption && Role::Body.size() <= px(16.));
                        el.child(
                            label(
                                title,
                                if selected { BLUE } else { MAIN },
                                if selected { Role::Emphasis } else { Role::Body },
                            )
                            .truncate(),
                        )
                        .child(grow())
                        .when(show_caption, |el| {
                            el.child(
                                label(
                                    if n == 0 {
                                        caption
                                    } else {
                                        format!("{n} Needs You")
                                    },
                                    color,
                                    if n == 0 && d == Deck::Runs {
                                        Role::Key
                                    } else {
                                        Role::Caption
                                    },
                                )
                                .truncate(),
                            )
                        })
                    })
                    .when(compact && n > 0, |el| {
                        el.child(dot(GOLD).absolute().right(px(1.)).top(px(1.)))
                    }),
            );
        }
        let mut tools = if compact {
            col()
        } else {
            row().flex_wrap().justify_between().mt(px(3.))
        };
        for (d, symbol, title) in [
            (Deck::Hosts, "hosts", "主机"),
            (Deck::Remote, "phone", "接管"),
            (Deck::Extensions, "extensions", "扩展"),
        ] {
            let selected = self.deck == Some(d);
            let ink = if selected { BLUE } else { SUB };
            tools = tools.child(
                self.button(symbol, Act::Deck((!selected).then_some(d)), cx)
                    .gap(px(4.))
                    .px(px(5.))
                    .justify_center()
                    .when(selected, |el| el.bg(rgb(RAISED)))
                    .when(compact, |el| el.size(px(31.)).px_0())
                    .child(icon(symbol, ink, 15.))
                    .when(!compact, |el| {
                        el.child(label(title, ink, Role::Hint).truncate())
                    }),
            );
        }
        list.child(tools)
    }
    pub(super) fn deck_page(&mut self, deck: Deck, width: f32, height: f32, cx: &mut Cx) -> Div {
        let content = match deck {
            Deck::Settings => return self.settings_view(width, height, cx),
            Deck::Hosts => self.hosts_view(cx),
            Deck::Extensions => self.extensions_view(cx),
            Deck::Remote => self.remote_view(cx),
            Deck::Runs => self.runs_view(cx),
            Deck::Race => self.race_view(cx),
            Deck::Bots => self.bots_view(cx),
            Deck::Issues => self.issues_view(cx),
        };
        row()
            .min_h_0()
            .flex_1()
            .w_full()
            .child(
                col()
                    .items_center()
                    .pt(px(15.))
                    .w(px(56.))
                    .h_full()
                    .flex_shrink_0()
                    .gap(px(16.))
                    .bg(rgb(SIDE))
                    .border_r_1()
                    .border_color(rgb(BORDER))
                    .child(self.glyph("back-workspace", "back", Act::Deck(None), cx))
                    .child(self.navigation(true, cx))
                    .child(grow())
                    .child(keycap("Esc").mb(px(16.))),
            )
            .child(
                div()
                    .min_w_0()
                    .h_full()
                    .flex_1()
                    .overflow_hidden()
                    .child(content),
            )
    }
}
