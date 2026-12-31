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
    pub(super) fn navigation(&self, sidebar: Option<layout::Sidebar>, cx: &Cx) -> Div {
        let mut list = layout::Sidebar::section().flex_shrink_0();
        for (deck, symbol, title, needs) in [
            (Deck::Runs, "runs", "星阵编排", self.runs.needs()),
            (Deck::Race, "race", "竞速", 0),
            (Deck::Bots, "bots", "星使", self.bots.needs()),
            (Deck::Issues, "issues", "任务", 0),
            (Deck::Hosts, "hosts", "主机", 0),
            (Deck::Remote, "phone", "接管", 0),
            (Deck::Extensions, "extensions", "扩展", 0),
        ] {
            let selected = self.deck == Some(deck);
            let action = if deck == Deck::Bots && needs > 0 && !selected {
                Act::Bots(bots::Action::Inbox)
            } else {
                Act::Deck((!selected).then_some(deck))
            };
            let button = self.button(symbol, action, cx);
            let item = if let Some(sidebar) = sidebar {
                let entry = layout::Sidebar::item(button, symbol, title, selected);
                if needs > 0 {
                    entry.child(label(needs.to_string(), GOLD, Role::Number))
                } else if deck == Deck::Runs {
                    sidebar.with_shortcut(entry, self.shortcut_label(Binding::Runs))
                } else if deck == Deck::Bots && self.bots.count() > 0 {
                    entry.child(tag(self.bots.count().to_string()))
                } else {
                    entry
                }
            } else {
                button
                    .relative()
                    .size(px(31.))
                    .px_0()
                    .justify_center()
                    .when(selected, |el| el.bg(rgb(RAISED)))
                    .child(icon(
                        symbol,
                        if needs > 0 {
                            GOLD
                        } else if selected {
                            BLUE
                        } else {
                            SUB
                        },
                        16.,
                    ))
                    .when(needs > 0, |el| {
                        el.child(dot(GOLD).absolute().right(px(1.)).top(px(1.)))
                    })
            };
            list = list.child(item);
        }
        list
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
                    .child(self.navigation(None, cx))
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
