//! One activity signal drives the pill, session label, rail badge and project track.
use super::*;
use crate::extensions::themes::{self, color, mix};
use crate::ui::settings::notifications::Turn;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Activity {
    Running,
    Thinking,
    Streaming,
    Waiting,
    Idle,
    Failed,
    Stopped,
}

// Icon-only views can classify every session without translating labels or
// allocating strings for exit codes and host-provided status text.
enum Caption<'a> {
    Key(&'static str),
    Exit(u32),
    Host(&'a str),
}

impl Workspace {
    pub(in crate::ui) fn system_reduced_motion(&self) -> bool {
        self.layout.motion.reduced
    }

    // The current chat turn shares the sidebar's clock and reduced-motion policy.
    pub(in crate::ui) fn chat_activity(&self, session: &Session) -> Option<Div> {
        let (state, status) = self.session_status(session);
        if !state.active()
            || session.metrics.status.is_empty() && self.observed_turn(session.id).is_none()
        {
            return None;
        }
        let signal = state.signal(preset(&session.agent), session.id);
        Some(
            row()
                .gap(px(5.))
                .flex_none()
                .child(signal.indicator(11., &self.layout.motion))
                .child(label(status, SUB, Role::Caption).text_color(signal.ink)),
        )
    }

    pub(super) fn session_status(&self, s: &Session) -> (Activity, SharedString) {
        let (state, caption) = self.classify_session(s);
        let text = match caption {
            Caption::Key(key) => key.ui_text(),
            Caption::Exit(code) => tr!("已退出 · {0}", code).into(),
            Caption::Host(text) => text.to_owned().into(),
        };
        (state, text)
    }

    pub(super) fn session_activity(&self, s: &Session) -> Activity {
        self.classify_session(s).0
    }

    fn classify_session<'s>(&self, s: &'s Session) -> (Activity, Caption<'s>) {
        use Activity::*;
        if s.pid.is_none() && s.metrics.transcript.is_some() && s.exit.unwrap_or(0) == 0 {
            return (Stopped, Caption::Key("已停止 · 查看历史"));
        }
        if let Some(code) = s.exit {
            let state = if code == 0 { Stopped } else { Failed };
            return (state, Caption::Exit(code));
        }
        if s.pid.is_none() {
            return (Stopped, Caption::Key("已停止 · 点击重启"));
        }
        let turn = self.observed_turn(s.id);
        let (state, text) = match s.metrics.status.as_str() {
            _ if turn == Some(Turn::Waiting) => (Waiting, "等待输入"),
            _ if turn == Some(Turn::Done) => (Idle, "空闲"),
            // A sent prompt or a resolved approval can arrive before fresh metrics.
            "空闲" | "等待输入" | "命令失败" | "出错" if turn == Some(Turn::Active) => {
                (Running, "运行中")
            }
            "" if s.agent == SHELL.id => (Idle, "空闲"),
            "" | "运行中" => (Running, "运行中"),
            "执行中" => (Running, "执行中"),
            "思考中" => (Thinking, "思考中"),
            "输出中" => (Streaming, "输出中"),
            "等待输入" => (Waiting, "等待输入"),
            "空闲" => (Idle, "空闲"),
            "命令失败" => (Failed, "命令失败"),
            "出错" => (Failed, "出错"),
            // Host-provided labels are data and must not pass through localization.
            other => return (Stopped, Caption::Host(other)),
        };
        (state, Caption::Key(text))
    }

    #[cfg(not(target_os = "linux"))]
    pub(in crate::ui) fn refresh_motion_preference(&mut self, _: &mut Cx) {
        self.layout.motion.reduced = motion_preference::reduced();
    }

    #[cfg(target_os = "linux")]
    pub(in crate::ui) fn refresh_motion_preference(&mut self, cx: &mut Cx) {
        let preference = cx.background_spawn(async { motion_preference::reduced() });
        cx.spawn(async move |weak, cx| {
            let reduced = preference.await;
            let _ = weak.update(cx, |w, cx| {
                w.layout.motion.reduced = reduced;
                cx.notify();
            });
        })
        .detach();
    }
}

impl Activity {
    pub(super) fn active(self) -> bool {
        matches!(self, Self::Running | Self::Thinking | Self::Streaming)
    }

    pub(super) fn signal(self, agent: Preset, id: i64) -> Signal {
        // Keep semantic amber distinct from GOLD, which is violet in Iris.
        let accent = match self {
            Self::Waiting => 0xf5ae3c,
            Self::Idle => mix(color(MUTED), color(GREEN), 38),
            Self::Failed => color(RED),
            Self::Stopped => color(MUTED),
            _ if agent.id == "codex" => 0x72aaff,
            _ => agent.color,
        };
        Signal {
            state: self,
            ink: gpui::rgb(themes::activity_ink(accent)).into(),
            id,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Signal {
    pub state: Activity,
    pub ink: Hsla,
    id: i64,
}

impl Signal {
    pub(super) fn phase(self, seconds: f64, track: bool) -> f32 {
        let (spin, travel) = match self.state {
            Activity::Thinking => (1.68, 2.4),
            Activity::Streaming => (0.84, 1.8),
            _ => (1.2, 2.1),
        };
        let offset = self.id.rem_euclid(97) as f64 * 0.382;
        ((seconds / if track { travel } else { spin } + offset).fract()) as f32
    }

    pub(super) fn rail_ring(self, motion: &Motion, reduce: bool) -> impl IntoElement {
        // Reuse the indicator clock, including its reduced-motion policy.
        let motion = (self.state.active() && !reduce).then(|| motion.clone());
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                if !bounds.intersects(&window.content_mask().bounds) {
                    return;
                }
                let r = bounds.size.width * 0.5;
                let active = self.state.active();
                window.paint_quad(
                    fill(bounds, transparent_black())
                        .corner_radii(r)
                        .border_widths(px(if active { 2. } else { 1. }))
                        .border_color(self.ink.opacity(if active { 0.32 } else { 0.45 })),
                );
                if !active {
                    return;
                }
                let phase = motion
                    .as_ref()
                    .filter(|_| window.is_window_active())
                    .and_then(|clock| clock.time(window, false))
                    .map_or(0., |t| self.phase(t, false));
                let (sin, cos) = (std::f32::consts::TAU * phase).sin_cos();
                let r = r - px(1.);
                let center = bounds.center();
                let mut arc = PathBuilder::stroke(px(2.));
                arc.move_to(center + point(r * sin, -r * cos));
                arc.arc_to(
                    point(r, r),
                    px(0.),
                    false,
                    true,
                    center + point(r * cos, r * sin),
                );
                if let Ok(path) = arc.build() {
                    window.paint_path(path, self.ink);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn indicator(self, side: f32, motion: &Motion) -> impl IntoElement {
        let motion = motion.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                if !bounds.intersects(&window.content_mask().bounds) {
                    return;
                }
                let center = bounds.center();
                let unit = bounds.size.width / 12.;
                let block = |window: &mut Window, x, y, w, h, alpha| {
                    let bounds = Bounds::centered_at(
                        center + point(unit * x, unit * y),
                        size(unit * w, unit * h),
                    );
                    window.paint_quad(
                        fill(bounds, self.ink.opacity(alpha)).corner_radii(unit * 0.45),
                    );
                };
                match self.state {
                    Activity::Waiting => {
                        for x in [-2.2, 2.2] {
                            block(window, x, 0., 2.5, 9., 1.);
                        }
                    }
                    Activity::Failed => {
                        block(window, 0., -2., 2.5, 6., 1.);
                        block(window, 0., 3.75, 2.5, 2.5, 1.);
                    }
                    Activity::Idle | Activity::Stopped => {
                        let dot = Bounds::centered_at(center, size(unit * 6., unit * 6.));
                        window.paint_quad(fill(dot, self.ink).corner_radii(unit * 3.));
                    }
                    _ => {
                        let phase = motion
                            .time(window, false)
                            .map_or(0., |t| self.phase(t, false));
                        for (i, (x, y)) in RING.iter().copied().enumerate() {
                            block(window, x, y, 3., 3., intensity(phase, i));
                        }
                    }
                }
            },
        )
        .size(px(side))
        .flex_none()
    }
}

const RING: [(f32, f32); 8] = [
    (0., -4.),
    (4., -4.),
    (4., 0.),
    (4., 4.),
    (0., 4.),
    (-4., 4.),
    (-4., 0.),
    (-4., -4.),
];

fn intensity(phase: f32, index: usize) -> f32 {
    let lag = (phase * 8. - index as f32).rem_euclid(8.);
    // Fade the next tile in during the last step, including across the seam.
    0.19 + 0.81 * (1. - lag / 6.).max(lag - 7.).max(0.).powi(2)
}

#[derive(Clone, Default)]
pub(super) struct Motion {
    reduced: bool,
    now: f64,
    due: Rc<Cell<Option<Instant>>>,
}

impl Motion {
    pub(super) fn begin_frame(&mut self) {
        static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
        self.now = START.elapsed().as_secs_f64();
    }

    // Only visible, painted activity requests another frame. Coalesce all rows
    // and both spinners onto the window's display link, including on ProMotion.
    pub(super) fn time(&self, window: &Window, track: bool) -> Option<f64> {
        if self.reduced || (!cfg!(target_os = "macos") && !window.is_window_active()) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(if track { 32 } else { 65 });
        match self.due.get() {
            None => {
                self.due.set(Some(deadline));
                schedule(window, window.current_view(), self.due.clone());
            }
            Some(old) if old > deadline => self.due.set(Some(deadline)),
            _ => {}
        }
        Some(self.now)
    }
}

fn schedule(window: &Window, view: EntityId, due: Rc<Cell<Option<Instant>>>) {
    window.on_next_frame(move |window, cx| {
        if due.get().is_some_and(|deadline| Instant::now() < deadline) {
            schedule(window, view, due);
        } else {
            due.set(None);
            cx.notify(view);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        Activity, Message, Motion, RAISED, Rgba, SIDE, SURFACE, Update, color, intensity, preset,
        programs, rgb, themes,
    };
    use crate::session::Metrics;
    use crate::ui::tests::fixture;
    use gpui::TestAppContext;

    #[test]
    fn spinners_move_clockwise_and_tracks_are_staggered() {
        let running = Activity::Running.signal(preset("claude"), 0);
        for step in 0..8 {
            let phase = running.phase(1.2 * step as f64 / 8., false);
            let peak = (0..8)
                .max_by(|&a, &b| intensity(phase, a).total_cmp(&intensity(phase, b)))
                .unwrap();
            assert_eq!(peak, step);
        }
        let other = Activity::Running.signal(preset("claude"), 1);
        assert_ne!(running.phase(0., true), other.phase(0., true));
        for (state, spin, travel) in [
            (Activity::Running, 1.2, 2.1),
            (Activity::Streaming, 0.84, 1.8),
            (Activity::Thinking, 1.68, 2.4),
        ] {
            let signal = state.signal(preset("codex"), 0);
            assert_eq!(signal.phase(spin * 0.5, false), 0.5);
            assert_eq!(signal.phase(travel * 0.5, true), 0.5);
        }
    }

    #[test]
    fn status_inks_follow_theme_changes_on_cards_and_capsules() {
        let custom = themes::Palette::imported(
            &["#595959", "#595959", "#595959", "#ffffff", "#ffffff"].map(String::from),
        )
        .unwrap();
        for (name, palette) in themes::THEMES.into_iter().chain([("custom", custom)]) {
            themes::activate(palette);
            for agent in programs() {
                for state in [
                    Activity::Running,
                    Activity::Idle,
                    Activity::Waiting,
                    Activity::Failed,
                    Activity::Stopped,
                ] {
                    let ink = state.signal(*agent, 1).ink;
                    let capsule = rgb(RAISED).blend(ink.opacity(0.14).into());
                    let fg = u32::from(Rgba::from(ink)) >> 8;
                    for bg in [
                        color(SURFACE),
                        color(SIDE),
                        themes::navigation().selected,
                        themes::navigation().selected_pressed,
                        u32::from(capsule) >> 8,
                    ] {
                        assert!(
                            themes::contrast(fg, bg) >= 4.5,
                            "{name} {} {state:?} {fg:x} on {bg:x}",
                            agent.id
                        );
                    }
                }
            }
        }
        themes::activate(themes::THEMES[0].1);
    }

    #[gpui::test]
    fn hooks_metrics_and_exit_drive_the_same_activity(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                let metrics = |status: &str| {
                    Update::Metrics(
                        7,
                        Metrics {
                            status: status.into(),
                            transcript: Some("/tmp/transcript".into()),
                            ..Default::default()
                        },
                    )
                };
                let approval = Message {
                    role: "approval".into(),
                    ..Default::default()
                };
                use Activity::*;
                for (event, expected) in [
                    (metrics("思考中"), Thinking),
                    (Update::Messages(7, vec![approval]), Waiting),
                    (metrics("执行中"), Waiting),
                    (Update::Messages(7, vec![]), Running),
                    (metrics("输出中"), Streaming),
                    (metrics("等待输入"), Waiting),
                    (metrics("运行中"), Running),
                    (metrics("空闲"), Idle),
                    (metrics("运行中"), Running),
                    (metrics("命令失败"), Failed),
                    (metrics("出错"), Failed),
                    (metrics("执行中"), Running),
                    (Update::Exited(7, 17), Failed),
                ] {
                    w.update(event, window, cx);
                    let session = w.library.active().unwrap();
                    assert_eq!(w.session_activity(session), expected);
                    assert_eq!(w.session_status(session).0, expected);
                }
                let mut s = w.library.active().unwrap().clone();
                s.exit = None;
                assert_eq!(w.session_status(&s).0, Stopped);
                s.pid = Some(41);
                s.metrics.status = "Custom status".into();
                let (activity, caption) = w.session_status(&s);
                assert!(!activity.active());
                assert_eq!(caption.as_str(), "Custom status");
            })
        });
    }

    #[gpui::test]
    fn run_worker_idle_stops_animation_without_a_completion_notice(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.library.items[0].link.kind = "run".into();
                use Activity::*;
                for (status, state) in [
                    ("执行中", Running),
                    ("空闲", Idle),
                    ("等待输入", Waiting),
                    ("空闲", Idle),
                ] {
                    w.update(
                        Update::Metrics(
                            7,
                            Metrics {
                                status: status.into(),
                                ..Default::default()
                            },
                        ),
                        window,
                        cx,
                    );
                    assert_eq!(w.session_status(w.library.active().unwrap()).0, state);
                }
            })
        });
    }

    #[gpui::test]
    fn reduced_motion_never_schedules_a_frame(cx: &mut TestAppContext) {
        let (_, cx, _rx) = fixture(cx);
        cx.update(|window, _| {
            let motion = Motion {
                reduced: true,
                ..Default::default()
            };
            assert!(motion.time(window, false).is_none());
            assert!(motion.time(window, true).is_none());
            assert!(motion.due.get().is_none());
        });
    }
}
