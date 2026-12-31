use super::*;
use crate::extensions::themes::NAV_ACCENT;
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
    pub(super) fn navigation(&self, sidebar: Option<layout::Sidebar>, cx: &Cx) -> Stateful<Div> {
        let mut list = layout::Sidebar::section()
            .id("workspace-page-links")
            .flex_shrink_0();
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
            let button = self
                .plain_button(symbol, action, cx)
                .debug_selector(move || format!("nav-{symbol}"));
            let item = if let Some(sidebar) = sidebar {
                let entry = layout::Sidebar::item(button, symbol, title, selected);
                if needs > 0 {
                    entry.child(label(needs.to_string(), NAV_ACCENT, Role::Number))
                } else if deck == Deck::Runs {
                    sidebar.with_shortcut(entry, self.shortcut_label(Binding::Runs))
                } else if deck == Deck::Bots && self.bots.count() > 0 {
                    entry.child(tag(self.bots.count().to_string()))
                } else {
                    entry
                }
            } else {
                layout::Sidebar::rail_item(button, symbol, title, selected).when(needs > 0, |el| {
                    el.child(dot(NAV_ACCENT).absolute().right(px(1.)).top(px(1.)))
                })
            };
            list = list.child(item);
        }
        list
    }
}
