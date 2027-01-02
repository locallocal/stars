//! A main window owns the event task. Detached windows only receive the
//! session frames forwarded by their parent and never shut down the engine.
use super::*;
impl Drop for Workspace {
    fn drop(&mut self) {
        if self.panes.parent.is_none() {
            let _ = self.tx.try_send(Cmd::Shutdown);
        }
    }
}

impl Workspace {
    pub(super) fn new(
        tx: engine::Sender,
        events: async_channel::Receiver<Update>,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let mut this = Self::for_window(tx, window, cx);
        this.init_terminal_settings(cx);
        #[cfg(target_os = "macos")]
        if crate::extensions::locale::active_index() != 0 {
            this.send(Cmd::PreviewLanguage(
                crate::extensions::locale::active_index(),
            ));
        }
        this.event_task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |w, window, cx| {
                        let mut redraw = false;
                        let pending = std::iter::from_fn(|| events.try_recv().ok());
                        for event in std::iter::once(event).chain(pending) {
                            redraw |= !matches!(event, Update::CheckPreview(_));
                            w.update(event, window, cx);
                        }
                        if redraw {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        this
    }

    pub(super) fn for_window(tx: engine::Sender, window: &mut Window, cx: &mut Cx) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        cx.observe_window_bounds(window, |w, _, cx| {
            w.dropdown = None;
            cx.notify();
        })
        .detach();
        let handle = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            handle
                .update(cx, |this, cx| {
                    if this.disconnected && this.inspector.unsaved_paths().is_empty() {
                        return true;
                    }
                    if this.panes.parent.is_some() {
                        this.return_to_dock(cx);
                        true
                    } else {
                        this.request_close(None, cx);
                        false
                    }
                })
                .unwrap_or(true)
        });
        settings::set_appearance(window);
        cx.observe_window_activation(window, |w, window, cx| {
            w.sync_window_activity(window, cx);
            if window.is_window_active() {
                w.refresh_motion_preference(cx);
            }
            if !window.is_window_active() {
                w.dropdown = None;
                w.layout.peek.close();
                w.finish_background_intensity(cx);
                w.finish_resize(cx);
            } else if w.panes.parent.is_none()
                && w.extensions.settings.follow_system_language
                && w.extensions.settings.custom_language.is_none()
            {
                let index = crate::extensions::locale::system_language();
                if index != crate::extensions::locale::active_index() {
                    crate::extensions::locale::activate(index, Default::default());
                    w.language_changed(cx);
                    cx.refresh_windows();
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |w, window, cx| {
            settings::set_appearance(window);
            if w.panes.parent.is_none() && w.extensions.settings.follow_system {
                w.apply_appearance(cx);
            }
        })
        .detach();
        let mut this = Self {
            extensions: Default::default(),
            settings: settings::State::load(cx),
            library: Default::default(),
            dialog: Default::default(),
            workspace: Default::default(),
            dropdown: None,
            inspector: Default::default(),
            terminal: Default::default(),
            caret: Default::default(),
            layout: Default::default(),
            launcher: Default::default(),
            event_task: None,
            deck: None,
            hosts: Default::default(),
            remote: Default::default(),
            run_preview: None,
            run_bounds: Default::default(),
            runs: Default::default(),
            bots: Default::default(),
            race: Default::default(),
            issues: Default::default(),
            issue_cache: Default::default(),
            panes: Default::default(),
            disconnected: false,
            split: false,
            chat_focus: true,
            obs: Default::default(),
            buckets: vec![],
            limits: vec![],
            profiles: vec![],
            profile: 0,
            last_report: std::time::Instant::now(),
            tx,
            focus,
            roots: vec![],
            project: None,
            marked: String::new(),
            error: None,
            busy: false,
            checking: false,
            health: Default::default(),
        };
        this.init_settings(cx);
        this.refresh_motion_preference(cx);
        this
    }

    fn sync_window_activity(&mut self, window: &mut Window, cx: &mut Cx) {
        if self.panes.parent.is_none()
            && let Err(std::sync::mpsc::TrySendError::Full(_)) = self
                .tx
                .try_send(Cmd::WindowActive(window.is_window_active()))
        {
            // A busy PTY queue must not leave the foreground window paused.
            cx.on_next_frame(window, Self::sync_window_activity);
        }
    }

    pub(super) fn send(&mut self, cmd: Cmd) {
        use std::sync::mpsc::TrySendError;
        // A launcher reopened by the worktree picker must not start in the
        // previous checkout while the selected directory is being inspected.
        let switching = matches!(cmd, Cmd::Inspect(_) | Cmd::Create(..));
        let Err(error) = self.tx.try_send(cmd) else {
            if switching {
                self.launcher.loading_project = true;
            }
            return;
        };
        // Backpressure on an unrelated command must not cancel a pending edit or preview.
        match error {
            TrySendError::Disconnected(_) => {
                self.disconnected = true;
                self.operation_failed("后台已停止，请重新打开工作台".ui_text().to_string());
            }
            TrySendError::Full(cmd) => {
                self.error = Some("后台忙，请重试".ui_text().to_string());
                match cmd {
                    Cmd::Check(_) => self.checking = false,
                    Cmd::Start(..)
                    | Cmd::Branch(..)
                    | Cmd::Inspect(_)
                    | Cmd::Create(..)
                    | Cmd::Issues(crate::integrations::Request::Create(..)) => self.busy = false,
                    Cmd::Deliver(id, ..) => {
                        if let Some(feed) = self.library.feeds.get_mut(&id) {
                            feed.sending = false;
                        }
                    }
                    Cmd::Preview(_, path, diff)
                        if self
                            .inspector
                            .pending
                            .as_ref()
                            .is_some_and(|(file, mode)| *file == path && *mode == diff) =>
                    {
                        self.inspector.pending = None
                    }
                    _ => {}
                }
            }
        }
    }
    pub(super) fn operation_failed(&mut self, message: String) {
        self.error = Some(crate::extensions::locale::diagnostic(&message));
        self.workspace.pending = None;
        self.note_failed();
        self.launcher.loading_project = false;
        self.busy = false;
        self.checking = false;
        self.inspector.pending = None;
        for feed in self.library.feeds.values_mut() {
            feed.sending = false;
        }
    }
    pub(super) fn request_close(&mut self, target: Option<i64>, cx: &mut Cx) {
        if target.is_none() {
            self.save_space_view();
        }
        if target.is_none() && !self.inspector.unsaved_paths().is_empty() {
            if self.inspector.saving() {
                self.error = Some("正在保存文件，请稍候".ui_text().to_string());
            } else {
                self.open_dialog(Dialog::FileChanges(None), cx);
            }
            cx.notify();
            return;
        }
        self.check_close(target, cx)
    }
    pub(super) fn check_close(&mut self, target: Option<i64>, cx: &mut Cx) {
        if self.disconnected && target.is_none() {
            cx.quit();
            return;
        }
        if !self.checking {
            self.checking = true;
            self.send(Cmd::Check(target));
        }
        cx.notify();
    }
}
