//! Transfer session views between the workspace and detached GPUI windows.
use super::*;
use crate::ui::settings::shortcuts::Binding;

impl Workspace {
    pub(in crate::ui) fn sync_children(&mut self, cx: &mut Cx) {
        self.panes.windows.retain(|id, handle| {
            let session = self.library.items.iter().find(|s| s.id == *id).cloned();
            let retain = session.is_some();
            let ok = handle
                .update(cx, |w, win, cx| {
                    if let Some(mut s) = session {
                        s.link.chat = false;
                        w.library.items = vec![s];
                        cx.notify();
                    } else {
                        win.remove_window()
                    }
                })
                .is_ok();
            ok && retain
        });
    }
    pub(in crate::ui) fn reclaim(&mut self, id: i64, cx: &mut Cx) {
        if let Some(win) = self.panes.windows.remove(&id) {
            let _ = win.update(cx, |_, window, _| window.remove_window());
            self.panes.sizes.borrow_mut().remove(&id);
        }
    }
    pub(in crate::ui) fn return_to_dock(&mut self, cx: &mut Cx) {
        if let (Some(parent), Some(id)) = (self.panes.parent.clone(), self.library.current) {
            cx.defer(move |cx| {
                let _ = parent.update(cx, |ws, cx| {
                    if ws.panes.windows.remove(&id).is_some() {
                        ws.panes.sizes.borrow_mut().remove(&id);
                        if ws.library.current.is_none() {
                            ws.switch(Some(id));
                        } else if !ws.panes.root.has(Some(id)) {
                            ws.panes
                                .root
                                .split(ws.library.current, Some(id), Edge::Right);
                        }
                        ws.panes.zoom = false;
                        if let Some(s) = ws.library.items.iter().find(|s| s.id == id)
                            && s.pid.is_some()
                            && ws.library.current == Some(id)
                            && ws.root().as_ref() != Some(&s.root)
                        {
                            ws.send(Cmd::Inspect(s.root.clone()));
                        }
                        cx.notify();
                    }
                });
            });
        }
    }
    pub(super) fn detach(&mut self, id: i64, cx: &mut Cx) {
        if self.panes.windows.contains_key(&id) || self.panes.parent.is_some() {
            return;
        }
        let Some(mut session) = self
            .library
            .items
            .iter()
            .find(|s| s.id == id && s.pid.is_some())
            .cloned()
        else {
            self.error = Some("请选择正在运行的会话".ui_text().to_string());
            return;
        };
        session.link.chat = false;
        let frame = self.library.frames.get(&id).cloned().unwrap_or_default();
        let tx = self.tx.clone();
        let parent = cx.weak_entity();
        let preferences = self.settings.prefs.clone();
        let appearance = self.extensions.settings.clone();
        let bounds = Bounds::centered(None, size(px(780.), px(510.)), cx);
        match cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(230.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("Stars · {} #{id}", preset(&session.agent).name).into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(14.), px(14.))),
                }),
                ..Default::default()
            },
            move |win, cx| {
                let workspace = cx.new(|cx| {
                    let mut ws = Workspace::for_window(tx, win, cx);
                    ws.panes.parent = Some(parent);
                    // The live workspace is authoritative, including unsaved
                    // edits. Only the main window configures the shared PTYs.
                    ws.settings.prefs = preferences;
                    ws.extensions.settings = appearance;
                    ws.extensions.settings.apply();
                    ws.init_settings(cx);
                    ws.library.items.push(session);
                    ws.library.current = Some(id);
                    ws.library.frames.insert(id, frame);
                    ws
                });
                cx.new(|cx| background::Desktop::new(workspace, win, cx))
            },
        ) {
            Ok(handle) => {
                self.panes.windows.insert(id, background::Handle(handle));
                self.unpin(Some(id));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub(in crate::ui) fn child_bar(&self, cx: &Cx) -> Div {
        let id = self.library.current.unwrap_or_default();
        let active = self.library.active();
        let p = active
            .map(|s| preset(&s.agent))
            .unwrap_or_else(|| preset("shell"));
        row()
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .pl(px(83.))
            .pr(px(12.))
            .gap(px(10.))
            .bg(self.background_options().surface(SIDE))
            .window_control_area(WindowControlArea::Drag)
            .child(
                self.tab_handle(id, p)
                    .min_w_0()
                    .child(p.icon(15.))
                    .child(label(format!("{}  #{id}", p.name), MAIN, Role::Emphasis).truncate()),
            )
            .child(
                label(
                    active.and_then(|s| s.pid).map_or_else(
                        || "进程已退出".ui_text().to_string(),
                        |pid| format!("PID {pid}"),
                    ),
                    SUB,
                    if active.is_some_and(|s| s.pid.is_some()) {
                        Role::Number
                    } else {
                        Role::Caption
                    },
                )
                .min_w_0()
                .truncate(),
            )
            .child(grow())
            .child(
                self.button("reattach", Act::Pane(Action::Dock), cx)
                    .tooltip(layout::action_hint("移回主窗", Some(Binding::Close), cx))
                    .child(icon("back", BLUE, 14.))
                    .child(label("移回主窗", BLUE, Role::Body)),
            )
    }
}
