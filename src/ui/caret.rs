//! Only the focused input places a caret. Blink above the cached workspace so
//! idle ticks do not reshape text, rebuild file rows or resize the PTY.
use super::*;
use std::{cell::RefCell, time::Duration};

const HALF_PERIOD: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
struct Placement {
    bounds: Bounds<Pixels>,
    color: Rgba,
    blink: bool,
}

#[derive(Default)]
pub(super) struct State {
    placement: Cell<Option<Placement>>,
    hidden: Cell<bool>,
    timer: RefCell<Option<Task<()>>>,
}

pub(super) fn color() -> Rgba {
    gpui::rgb(crate::extensions::themes::source().caret)
}

pub(super) fn place(bounds: Bounds<Pixels>, window: &Window, cx: &App) {
    place_colored(bounds, color(), window, cx);
}

pub(super) fn place_colored(bounds: Bounds<Pixels>, color: Rgba, window: &Window, cx: &App) {
    let Some(root) = window.root::<background::Desktop>().flatten() else {
        return;
    };
    let workspace = root.read(cx).workspace.read(cx);
    let clipped = bounds.intersect(&window.content_mask().bounds);
    if !clipped.is_empty() && workspace.focus.is_focused(window) {
        workspace.caret.placement.set(Some(Placement {
            bounds: clipped,
            color,
            blink: workspace.marked.is_empty()
                && !workspace.system_reduced_motion()
                && !workspace.background_options().reduced_motion,
        }));
    }
}

impl State {
    // A desktop-only redraw must reuse the last clipped position.
    pub(super) fn begin_frame(&self) {
        self.placement.set(None);
    }

    // Floating siblings are outside the field's scroll mask. Keep an input
    // behind a drawer or banner from painting through it.
    pub(super) fn cover(self: &Rc<Self>) -> impl IntoElement + use<> {
        let state = self.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, _, _| {
                if state
                    .placement
                    .get()
                    .is_some_and(|p| bounds.intersects(&p.bounds))
                {
                    state.placement.set(None);
                }
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn restart(&self) -> bool {
        self.hidden.set(false);
        self.timer.take().is_some()
    }

    fn start(self: &Rc<Self>, desktop: EntityId, cx: &mut App) {
        if self.timer.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.timer.replace(Some(cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(HALF_PERIOD).await;
                let Some(state) = weak.upgrade() else { break };
                state.hidden.set(!state.hidden.get());
                if cx.update(|cx| cx.notify(desktop)).is_err() {
                    break;
                }
            }
        })));
    }

    pub(super) fn layer(self: &Rc<Self>, desktop: EntityId) -> impl IntoElement + use<> {
        let state = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let Some(target) = state.placement.get().filter(|_| window.is_window_active())
                else {
                    state.restart();
                    return;
                };
                if target.blink {
                    state.start(desktop, cx);
                } else {
                    state.restart();
                }
                if !state.hidden.get() {
                    window.paint_quad(fill(target.bounds, target.color));
                }
                let state = state.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && state.restart() {
                        cx.notify(desktop);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Dialog, HALF_PERIOD, State, Workspace, chat};
    use crate::ui::{
        Frame,
        inspector::FileAction,
        layout::SidebarMode,
        tests::{act, fixture},
    };
    use gpui::{
        Entity, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, px, size,
    };
    use std::{rc::Rc, sync::Arc};

    fn activate(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> Rc<State> {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let caret = view.update(cx, |w, cx| {
            // Keep the clock independent of the host's motion preferences.
            w.layout = Default::default();
            cx.notify();
            w.caret.clone()
        });
        cx.run_until_parked();
        caret
    }

    fn tick(cx: &mut VisualTestContext) {
        cx.cx.background_executor.advance_clock(HALF_PERIOD);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn file_editing_blinks_only_at_the_insertion_point(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        let caret = activate(&view, cx);
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("text.txt"), "Stars").unwrap();
        view.update(cx, |w, cx| {
            Arc::make_mut(w.project.as_mut().unwrap()).root = root.path().canonicalize().unwrap();
            w.inspector.pending = Some(("text.txt".into(), false));
            assert!(
                w.inspector
                    .accept_preview("text.txt".into(), false, "Stars")
            );
            cx.notify();
        });
        cx.run_until_parked();
        assert!(caret.placement.get().is_none());
        act(&view, cx, Act::EditFile(FileAction::Edit));
        let initial = view.read_with(cx, |w, _| w.source_caret().unwrap());
        assert_eq!(caret.placement.get().unwrap().bounds.origin, initial.origin);
        tick(cx);
        assert!(caret.hidden.get());
        assert_eq!(view.read_with(cx, |w, _| w.source_caret()), Some(initial));
        cx.simulate_keystrokes("right");
        assert!(!caret.hidden.get());
        assert!(caret.placement.get().unwrap().bounds.left() > initial.left());
        cx.simulate_keystrokes("secondary-a");
        assert!(caret.placement.get().is_none() && caret.timer.borrow().is_none());
        cx.simulate_input("文件");
        assert!(caret.timer.borrow().is_some() && !caret.hidden.get());
    }

    #[gpui::test]
    fn terminal_cursor_respects_the_floating_drawer_and_pty_visibility(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        let caret = activate(&view, cx);
        cx.simulate_resize(size(px(800.), px(640.)));
        view.update(cx, |w, cx| {
            w.layout.sidebar_mode = Some(SidebarMode::Full);
            w.layout.drawer = Some(false);
            w.library.frames.insert(
                7,
                Arc::new(Frame {
                    cursor: Some((40, 2)),
                    ..Default::default()
                }),
            );
            cx.notify();
        });
        cx.run_until_parked();
        tick(cx);
        assert!(caret.hidden.get());
        act(&view, cx, Act::ToggleDrawer);
        assert!(caret.placement.get().is_none() && caret.timer.borrow().is_none());
        act(&view, cx, Act::ToggleDrawer);
        assert!(caret.timer.borrow().is_some() && !caret.hidden.get());
        view.update(cx, |w, cx| {
            w.library.frames.insert(7, Arc::new(Frame::default()));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(caret.placement.get().is_none() && caret.timer.borrow().is_none());
    }

    #[gpui::test]
    fn blinking_reuses_the_workspace_and_input_restarts_the_clock(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        let caret = activate(&view, cx);
        act(&view, cx, Act::Modal(Dialog::Address));
        assert!(caret.timer.borrow().is_some() && !caret.hidden.get());
        let initial = caret.placement.get().unwrap().bounds;
        assert!(
            view.update(cx, |w, _| w.layout.host_bounds.take())
                .is_some()
        );
        tick(cx);
        assert!(caret.hidden.get());
        let ime = cx.update(|win, app| {
            view.update(app, |w, cx| w.bounds_for_range(0..0, win.bounds(), win, cx))
        });
        assert_eq!(ime, Some(initial));
        tick(cx);
        assert!(!caret.hidden.get());
        assert!(view.read_with(cx, |w, _| w.layout.host_bounds.is_none()));
        tick(cx);
        cx.simulate_input("abc");
        assert!(!caret.hidden.get());
        assert!(caret.placement.get().unwrap().bounds.left() > initial.left());
        tick(cx);
        assert!(caret.hidden.get());
        cx.simulate_keystrokes("left");
        assert!(!caret.hidden.get());
        tick(cx);
        cx.simulate_click(initial.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(!caret.hidden.get());
        assert_eq!(caret.placement.get().unwrap().bounds, initial);
        cx.deactivate_window();
        cx.run_until_parked();
        assert!(caret.timer.borrow().is_none());
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(caret.timer.borrow().is_some() && !caret.hidden.get());
        act(&view, cx, Act::Dismiss);
        assert!(caret.timer.borrow().is_none() && caret.placement.get().is_none());
    }

    #[gpui::test]
    fn composer_and_launcher_share_focus_and_pause_for_ime_and_reduced_motion(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, _rx) = fixture(cx);
        let caret = activate(&view, cx);
        act(&view, cx, Act::Chat(chat::Action::Chat));
        let composer = caret.placement.get().unwrap().bounds;
        tick(cx);
        assert!(caret.hidden.get());
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            })
        });
        cx.run_until_parked();
        assert!(caret.timer.borrow().is_none() && !caret.hidden.get());
        assert!(caret.placement.get().unwrap().bounds.left() > composer.left());
        cx.simulate_input("你");
        tick(cx);
        assert!(caret.hidden.get());
        act(&view, cx, Act::Modal(Dialog::Quick));
        assert!(caret.timer.borrow().is_none() && caret.placement.get().is_none());
        let search = cx.debug_bounds("quick-search-field").unwrap();
        cx.simulate_click(search.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(search.contains(&caret.placement.get().unwrap().bounds.center()));
        tick(cx);
        assert!(caret.hidden.get());
        view.update(cx, |w, cx| {
            w.change_prefs(cx, |p| p.background.reduced_motion = true)
        });
        cx.run_until_parked();
        tick(cx);
        assert!(caret.timer.borrow().is_none() && !caret.hidden.get());
        assert!(caret.placement.get().is_some());
    }
}
