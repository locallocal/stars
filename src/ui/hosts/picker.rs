use super::*;

pub(super) struct ProjectPicker {
    anchor: Bounds<Pixels>,
    index: usize,
    scroll: ScrollHandle,
}

impl Workspace {
    pub(super) fn host_project_field(&self, draft: &Draft, cx: &Cx) -> Div {
        if draft.root.as_os_str().is_empty() {
            return col()
                .gap(px(7.))
                .child(label("工作区", MAIN, Role::Emphasis))
                .child(
                    label("可在添加项目后设置目录映射".ui_text(), SUB, Role::Hint)
                        .whitespace_normal(),
                );
        }
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measured = bounds.clone();
        let trigger = editor::control("host-project", self.hosts.picker.is_some(), false)
            .relative()
            .debug_selector(|| "host-project".into())
            .cursor_pointer()
            .child(
                canvas(|_, _, _| (), move |b, _, _, _| measured.set(b))
                    .absolute()
                    .inset_0(),
            )
            .child(icon("folder", NAV_ACCENT, 18.))
            .child(fitted_label(name(&draft.root), MAIN, Role::Body))
            .child(icon("down", SUB, 16.))
            .on_click(cx.listener(move |w, _, _, cx| {
                let Some(draft) = &w.hosts.draft else { return };
                let index = w
                    .roots
                    .iter()
                    .position(|p| *p == draft.root)
                    .unwrap_or_default();
                w.hosts.input.blur();
                w.marked.clear();
                let scroll = ScrollHandle::new();
                scroll.scroll_to_item(index);
                w.hosts.picker = Some(ProjectPicker {
                    anchor: bounds.get(),
                    index,
                    scroll,
                });
                cx.stop_propagation();
                cx.notify();
            }));
        let path = draft.root.display().to_string();
        col()
            .min_w_0()
            .gap(px(7.))
            .child(
                label("绑定项目或工作树", MAIN, Role::Emphasis)
                    .w_full()
                    .whitespace_normal(),
            )
            .child(trigger)
            .child(
                label(path.clone(), SUB, Role::Code)
                    .id("host-project-path")
                    .debug_selector(|| "host-project-path".into())
                    .w_full()
                    .h(Role::Code.line_height())
                    .truncate()
                    .tooltip(layout::hint(path.into(), None)),
            )
    }

    pub(super) fn host_picker_key(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        let Some(picker) = self.hosts.picker.as_mut() else {
            return false;
        };
        let count = self.roots.len();
        match k.key.as_str() {
            "up" | "down" if count > 0 => {
                let delta = if k.key == "up" { count - 1 } else { 1 };
                picker.index = (picker.index + delta) % count;
                picker.scroll.scroll_to_item(picker.index);
            }
            "enter" => {
                if let Some(root) = self.roots.get(picker.index) {
                    self.hosts_action(Action::Bind(root.clone()), cx);
                } else {
                    self.hosts.picker = None;
                }
            }
            "tab" if self.hosts.mapping.is_some() => self.host_edit(
                if self
                    .hosts
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.kind == Kind::Starsd)
                {
                    Edit::Session
                } else {
                    Edit::Directory
                },
            ),
            "tab" => self.host_edit(if k.modifiers.shift {
                Edit::Name
            } else {
                Edit::Target
            }),
            "escape" => self.hosts.picker = None,
            _ => return false,
        }
        true
    }

    pub(super) fn host_project_menu(
        &self,
        menu: &ProjectPicker,
        draft: &Draft,
        cx: &Cx,
    ) -> Stateful<Div> {
        let mut options = col()
            .id("host-project-list")
            .max_h(px(246.))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll);
        for (i, root) in self.roots.iter().enumerate() {
            let path = root.display().to_string();
            let option = self
                .plain_button(("host-root", i), Act::Hosts(Action::Bind(root.clone())), cx)
                .debug_selector(|| format!("host-root-{i}"))
                .h(Role::Body.line_height() + Role::Code.line_height() + px(17.))
                .tooltip(layout::hint(path.clone().into(), None))
                .child(icon("folder", SUB, 16.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(label(name(root), MAIN, Role::Emphasis).truncate())
                        .child(label(path, SUB, Role::Code).truncate()),
                )
                .when(*root == draft.root, |d| {
                    d.child(icon("check", NAV_ACCENT, 15.))
                });
            options = options.child(layout::Sidebar::interactive(option, i == menu.index));
        }
        let panel = deck_card()
            .id("host-project-menu")
            .w(menu.anchor.size.width.max(px(320.)))
            .p(px(5.))
            .border_color(rgb(LINE))
            .rounded(px(9.))
            .shadow_lg()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(options)
            .when(self.roots.is_empty(), |el| {
                el.child(label("请先打开一个项目或工作树", SUB, Role::Hint).m(px(8.)))
            });
        div()
            .id("host-picker-layer")
            .absolute()
            .inset_0()
            .occlude()
            .on_click(cx.listener(|w, _, _, cx| {
                w.hosts.picker = None;
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                anchored()
                    .position(menu.anchor.bottom_left() + point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(12.))
                    .child(panel),
            )
    }
}
