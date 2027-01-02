//! In-app notifications. Never retain conversation text, command lines or diffs.
//! The first automation snapshot is a baseline, not a stream of new events.
use super::*;
use crate::runs::{Mode, Stage};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::ui) struct Notifications {
    completion: bool,
    approval: bool,
    sound: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            completion: true,
            approval: true,
            sound: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Done,
    Waiting,
    Test,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Target {
    Session(i64, &'static str),
    Bot(i64),
    Run(i64, Option<String>),
    Preview,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Notice {
    kind: Kind,
    target: Target,
}

impl Notice {
    fn enabled(&self, prefs: &Notifications) -> bool {
        match self.kind {
            Kind::Done => prefs.completion,
            Kind::Waiting => prefs.approval,
            Kind::Test => true,
        }
    }

    fn description(&self) -> String {
        match &self.target {
            Target::Session(id, agent) => format!("{agent}  ·  #{id}"),
            Target::Bot(id) => tr!("助手任务 #{0}", id),
            Target::Run(id, _) => tr!("编排 #{0}", id),
            Target::Preview => "此通知仅在当前窗口显示".ui_text().to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Turn {
    Active,
    Waiting,
    Done,
    Failed,
}

#[derive(Default)]
pub(in crate::ui) struct State {
    turns: HashMap<i64, Turn>,
    native_approvals: HashSet<i64>,
    bots: Option<HashSet<Notice>>,
    runs: Option<HashSet<Notice>>,
    banners: Vec<(u64, Notice)>,
    next_id: u64,
    last_sound: Option<Instant>,
}

#[derive(Clone)]
pub(in crate::ui) enum Action {
    Completion,
    Approval,
    Sound,
    Test,
    Dismiss(u64),
    Open(u64),
}

fn act(action: Action) -> Act {
    Act::Settings(settings::Action::Notification(action))
}

fn bot_notices(data: &crate::bots::Data) -> HashSet<Notice> {
    data.jobs
        .iter()
        .filter_map(|job| {
            let kind = if job.waiting() {
                Kind::Waiting
            } else if job.state == "done" {
                Kind::Done
            } else {
                return None;
            };
            Some(Notice {
                kind,
                target: Target::Bot(job.id),
            })
        })
        .collect()
}

fn run_notices(runs: &[crate::runs::Run]) -> HashSet<Notice> {
    let mut notices = HashSet::new();
    for run in runs {
        if run.mode == Mode::Completed {
            notices.insert(Notice {
                kind: Kind::Done,
                target: Target::Run(run.id, None),
            });
        } else if !run.terminal() {
            for task in &run.tasks {
                if matches!(task.stage, Stage::Gate | Stage::Question) {
                    notices.insert(Notice {
                        kind: Kind::Waiting,
                        target: Target::Run(run.id, Some(task.spec.id.clone())),
                    });
                }
            }
        }
    }
    notices
}

impl State {
    fn snapshot(&mut self, incoming: HashSet<Notice>, bots: bool) -> Vec<Notice> {
        let prior = if bots { &mut self.bots } else { &mut self.runs };
        let new = prior.as_ref().map_or_else(Vec::new, |old| {
            self.banners
                .retain(|(_, n)| !old.contains(n) || incoming.contains(n));
            incoming.difference(old).cloned().collect()
        });
        *prior = Some(incoming);
        new
    }

    fn transition(&mut self, session: &Session, turn: Turn) -> Option<Notice> {
        let id = session.id;
        let old = self.turns.insert(id, turn);
        if old == Some(turn) {
            return None;
        }
        let target = Target::Session(id, preset(&session.agent).name);
        self.banners.retain(|(_, n)| n.target != target);
        let kind = match turn {
            Turn::Active | Turn::Failed => return None,
            Turn::Waiting => Kind::Waiting,
            // An idle worker stops animating. Only its scheduler announces completion.
            Turn::Done if session.link.kind == "run" => return None,
            Turn::Done => Kind::Done,
        };
        Some(Notice { kind, target })
    }

    fn session_event(&mut self, session: &Session, event: &Update) -> Option<Notice> {
        // Bot snapshots cover both native and worker events. For Runs, the
        // scheduler owns gates and completion, not native CLI permissions.
        if session.pid.is_none() || session.agent == SHELL.id || session.link.kind == "bot" {
            return None;
        }
        let worker = session.link.kind == "run";
        let id = session.id;
        let turn = match event {
            Update::Hook(_, m) => match (m.role.as_str(), m.title.as_str()) {
                ("approval", _)
                | ("system", "approval" | "waiting_user" | "decision" | "permission") => {
                    Turn::Waiting
                }
                ("system", "question") if !worker => Turn::Waiting,
                ("system", "worker_done") if !worker => Turn::Done,
                ("system", "approval_resolved") => Turn::Active,
                _ => return None,
            },
            Update::Messages(_, messages) if messages.iter().any(|m| m.role == "approval") => {
                self.native_approvals.insert(id);
                Turn::Waiting
            }
            Update::Messages(..) if self.native_approvals.remove(&id) => Turn::Active,
            Update::Sent(..) => Turn::Active,
            Update::Metrics(_, m)
                if self.native_approvals.contains(&id)
                    || m.status == session.metrics.status && m.output == session.metrics.output =>
            {
                return None;
            }
            Update::Metrics(_, m) => match m.status.as_str() {
                "运行中" | "思考中" | "执行中" | "输出中" => Turn::Active,
                "等待输入" => Turn::Waiting,
                "命令失败" | "出错" => Turn::Failed,
                "空闲" if matches!(self.turns.get(&id), Some(Turn::Active | Turn::Waiting)) => {
                    Turn::Done
                }
                _ => return None,
            },
            _ => return None,
        };
        self.transition(session, turn)
    }

    fn observe(&mut self, event: &Update, library: &sessions::State) -> Vec<Notice> {
        match event {
            Update::Runs(crate::runs::Event::Snapshot(runs)) => {
                return self.snapshot(run_notices(runs), false);
            }
            Update::Bots(crate::bots::Event::Snapshot(data)) => {
                return self.snapshot(bot_notices(data), true);
            }
            Update::Started(s) => {
                self.turns.remove(&s.id);
                self.native_approvals.remove(&s.id);
                self.banners
                    .retain(|(_, n)| !matches!(n.target, Target::Session(id,_) if id == s.id));
            }
            Update::Library(_, sessions) => {
                let live: HashSet<_> = sessions
                    .iter()
                    .filter(|s| s.pid.is_some())
                    .map(|s| s.id)
                    .collect();
                self.turns.retain(|id, _| live.contains(id));
                self.native_approvals.retain(|id| live.contains(id));
                self.banners.retain(|(_, n)| match n.target {
                    Target::Session(id, _) if n.kind == Kind::Waiting => live.contains(&id),
                    Target::Session(id, _) => sessions.iter().any(|s| s.id == id),
                    _ => true,
                });
            }
            Update::Exited(id, _) => {
                self.turns.remove(id);
                self.native_approvals.remove(id);
                self.banners.retain(|(_, n)| {
                    !(n.kind == Kind::Waiting && matches!(n.target, Target::Session(s,_) if s==*id))
                });
            }
            Update::Hook(id, _)
            | Update::Messages(id, _)
            | Update::Sent(id, _)
            | Update::Metrics(id, _) => {
                if let Some(s) = library.items.iter().find(|s| s.id == *id)
                    && let Some(n) = self.session_event(s, event)
                {
                    return vec![n];
                }
            }
            _ => {}
        }
        vec![]
    }
}

// Use the configured system alert sound; no audio device or volume changes.
#[cfg(target_os = "macos")]
fn play_sound(_: &Cx) {
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        fn NSBeep();
    }
    // SAFETY: AppKit's void NSBeep(void) is called on GPUI's main thread.
    unsafe { NSBeep() };
}

#[cfg(windows)]
fn play_sound(_: &Cx) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBeep(kind: u32) -> i32;
    }
    // SAFETY: MB_OK (0) is a valid category. This function takes no pointers.
    unsafe {
        MessageBeep(0);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn play_sound(cx: &Cx) {
    cx.background_spawn(async {
        use std::process::{Command, Stdio};
        for (path, args) in [
            ("/usr/bin/canberra-gtk-play", &["-i", "message"][..]),
            (
                "/usr/bin/pw-play",
                &["/usr/share/sounds/freedesktop/stereo/message.oga"][..],
            ),
            (
                "/usr/bin/paplay",
                &["/usr/share/sounds/freedesktop/stereo/message.oga"][..],
            ),
        ] {
            if Command::new(path)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return;
            }
        }
    })
    .detach();
}

impl Workspace {
    // Native approvals and completion hooks can arrive without a metrics change.
    pub(in crate::ui) fn observed_turn(&self, id: i64) -> Option<Turn> {
        let state = &self.settings.notifications;
        if state.native_approvals.contains(&id) {
            Some(Turn::Waiting)
        } else {
            state.turns.get(&id).copied()
        }
    }

    pub(in crate::ui) fn clear_notices(&mut self) {
        let next_id = self.settings.notifications.next_id;
        self.settings.notifications = State {
            next_id,
            ..State::default()
        };
    }

    pub(in crate::ui) fn observe_notification(&mut self, event: &Update, cx: &mut Cx) {
        for notice in self.settings.notifications.observe(event, &self.library) {
            self.show_notification(notice, cx);
        }
    }

    fn show_notification(&mut self, notice: Notice, cx: &mut Cx) {
        let prefs = &self.settings.prefs.notifications;
        if !notice.enabled(prefs) {
            return;
        }
        let state = &mut self.settings.notifications;
        if prefs.sound
            && (notice.kind == Kind::Test
                || state
                    .last_sound
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(2)))
        {
            state.last_sound = Some(Instant::now());
            if !cfg!(test) {
                play_sound(cx);
            }
        }
        state.next_id += 1;
        let key = state.next_id;
        let preview = notice.kind == Kind::Test;
        state.banners.retain(|(_, n)| n.target != notice.target);
        state.banners.insert(0, (key, notice));
        state.banners.truncate(3);
        let timer = cx
            .background_executor()
            .timer(Duration::from_secs(if preview { 4 } else { 7 }));
        cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |w, cx| {
                if w.settings.notifications.remove(key).is_some() {
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn open_notification(&mut self, notice: Notice, cx: &mut Cx) {
        if self.dialog.active.is_some() || self.deck == Some(Deck::Settings) {
            return;
        }
        self.obs.visible = false;
        match notice.target {
            Target::Session(id, _) => {
                let Some(s) = self.library.items.iter().find(|s| s.id == id) else {
                    return;
                };
                let live = s.pid.is_some();
                self.deck = None;
                self.reclaim(id, cx);
                if live {
                    self.activate(id);
                    if notice.kind == Kind::Waiting {
                        self.change_view(false, false);
                    }
                } else {
                    self.history(id);
                }
            }
            Target::Run(id, task) => {
                self.deck = Some(Deck::Runs);
                self.runs_action(runs::Action::Select(id), cx);
                if let Some(task) = task {
                    self.runs_action(runs::Action::Focus(task), cx);
                }
            }
            Target::Bot(_) => self.bots_action(
                if notice.kind == Kind::Waiting {
                    bots::Action::Inbox
                } else {
                    bots::Action::History
                },
                cx,
            ),
            Target::Preview => {}
        }
    }

    pub(super) fn notification_action(&mut self, action: Action, cx: &mut Cx) {
        match action {
            Action::Completion => self.change_prefs(cx, |p| {
                p.notifications.completion = !p.notifications.completion
            }),
            Action::Approval => {
                self.change_prefs(cx, |p| p.notifications.approval = !p.notifications.approval)
            }
            Action::Sound => {
                self.change_prefs(cx, |p| p.notifications.sound = !p.notifications.sound)
            }
            Action::Test => self.show_notification(
                Notice {
                    kind: Kind::Test,
                    target: Target::Preview,
                },
                cx,
            ),
            Action::Dismiss(id) => {
                self.settings.notifications.remove(id);
            }
            Action::Open(id) => {
                if let Some(notice) = self.settings.notifications.remove(id) {
                    self.open_notification(notice, cx);
                }
            }
        }
        self.settings
            .notifications
            .banners
            .retain(|(_, n)| n.enabled(&self.settings.prefs.notifications));
        cx.notify();
    }

    pub(in crate::ui) fn notification_overlay(&self, cx: &Cx) -> Option<Div> {
        let banners = &self.settings.notifications.banners;
        if banners.is_empty() {
            return None;
        }
        let can_open = self.deck != Some(Deck::Settings) && self.dialog.active.is_none();
        let mut stack = col()
            .absolute()
            .right(px(18.))
            .top(px(55.))
            .w(px(324.))
            .gap(px(8.));
        for (id, notice) in banners {
            let (symbol, title, ink) = match notice.kind {
                Kind::Test => ("info", "通知测试", BLUE),
                Kind::Done => ("check", "任务已完成", GREEN),
                Kind::Waiting => ("shield", "需要确认或回复", GOLD),
            };
            let mut banner = row()
                .id(("notice", *id as usize))
                .occlude()
                .child(self.caret.cover())
                .w_full()
                .gap(px(10.))
                .rounded(px(11.))
                .shadow_lg()
                .bg(rgb(RAISED))
                .border_1()
                .border_color(rgb(BORDER))
                .pl(px(13.))
                .pr(px(7.))
                .py(px(12.))
                .child(
                    row()
                        .size(px(30.))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(SIDE))
                        .child(icon(symbol, ink, 17.)),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(label(title, MAIN, Role::Emphasis).truncate())
                        .child(label(notice.description(), SUB, Role::Hint).truncate()),
                );
            if notice.kind != Kind::Test && can_open {
                banner = banner.child(
                    self.button(("notice-open", *id as usize), act(Action::Open(*id)), cx)
                        .child(label("查看", BLUE, Role::Emphasis)),
                );
            }
            banner = banner.child(
                self.button(
                    ("notice-close", *id as usize),
                    act(Action::Dismiss(*id)),
                    cx,
                )
                .w(px(24.))
                .px_0()
                .justify_center()
                .child(icon("x", SUB, 13.)),
            );
            stack = stack.child(banner);
        }
        Some(stack)
    }

    pub(super) fn notifications_page(&self, _width: f32, cx: &Cx) -> Div {
        let prefs = &self.settings.prefs.notifications;
        col()
            .min_w_0()
            .w_full()
            .flex_shrink_0()
            .gap(px(12.))
            .child(section("应用内通知"))
            .child(
                setting_row(
                    "任务完成",
                    "Agent 完成本轮操作、助手完成任务或任务编排结束时提醒。",
                )
                .child(self.pref_switch(
                    "notify-completion",
                    prefs.completion,
                    act(Action::Completion),
                    cx,
                )),
            )
            .child(
                setting_row(
                    "审批与回复",
                    "Agent 请求确认、助手等待答复或编排任务需要人工审批时提醒。",
                )
                .child(self.pref_switch(
                    "notify-approval",
                    prefs.approval,
                    act(Action::Approval),
                    cx,
                )),
            )
            .child(section("提示音").mt(px(14.)))
            .child(
                setting_row("播放提示音", "有新通知时播放系统提示音。两秒内只响一次。")
                    .child(self.pref_switch("notify-sound", prefs.sound, act(Action::Sound), cx)),
            )
            .child(section("预览").mt(px(14.)))
            .child(
                setting_row("发送测试通知", "在当前窗口预览提醒，使用上方的提示音设置。")
                    .child(self.pref_button("notify-test", "发送测试", act(Action::Test), cx)),
            )
            .child(
                row()
                    .mt(px(14.))
                    .gap(px(7.))
                    .items_start()
                    .child(icon("shield", MUTED, 14.))
                    .child(
                        deck_text(
                            "仅在 Stars 内显示。通知不包含对话、命令或代码，不会发送至其他设备。",
                            MUTED,
                        )
                        .flex_1(),
                    ),
            )
    }
}

impl State {
    fn remove(&mut self, key: u64) -> Option<Notice> {
        let i = self.banners.iter().position(|(id, _)| *id == key)?;
        Some(self.banners.remove(i).1)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Kind, Mode, Notice, Stage, State, Target, act};
    use crate::ui::{
        Act, Cmd, Message, Update, sessions,
        settings::{self, Page},
    };
    use crate::{
        session::Metrics,
        ui::tests::{act as apply, fixture},
    };
    use gpui::TestAppContext;
    use std::time::Duration;

    fn metrics(status: &str) -> Update {
        Update::Metrics(
            7,
            Metrics {
                status: status.into(),
                ..Default::default()
            },
        )
    }

    #[test]
    fn bot_history_and_repeated_snapshots_do_not_repeat_alerts() {
        use crate::bots::{Data, Event, Record};
        let mut state = State::default();
        let library = sessions::State::default();
        let jobs = |status: &str| {
            let job = Record {
                root: "/test".into(),
                position: 0,
                dependencies: vec![],
                parent: None,
                id: 13,
                bot: 5,
                session: Some(7),
                state: status.into(),
                name: "agent".into(),
                source: String::new(),
                detail: String::new(),
                started: 0,
                batch: None,
                goal: String::new(),
            };
            Update::Bots(Event::Snapshot(Box::new(Data {
                jobs: vec![job],
                ..Default::default()
            })))
        };
        assert!(state.observe(&jobs("done"), &library).is_empty());
        assert!(state.observe(&jobs("running"), &library).is_empty());
        assert_eq!(
            state.observe(&jobs("approval"), &library),
            [Notice {
                kind: Kind::Waiting,
                target: Target::Bot(13)
            }]
        );
        assert!(state.observe(&jobs("approval"), &library).is_empty());
        assert_eq!(
            state.observe(&jobs("done"), &library),
            [Notice {
                kind: Kind::Done,
                target: Target::Bot(13)
            }]
        );
    }

    #[test]
    fn automation_snapshot_only_reports_new_gates_and_completion() {
        use crate::runs::{Dispatch, Event, Run};
        let mut state = State::default();
        let library = sessions::State::default();
        let mut run = Run::new(
            42,
            Dispatch {
                root: "/test".into(),
                goal: "checkout".into(),
                profile: 0,
                agent: "codex".into(),
                parallel: 1,
                plan: Some(r#"[{"id":"tax","prompt":"验证运费"}]"#.into()),
            },
            "head".into(),
        )
        .unwrap();
        let snapshot = |r: &Run| Update::Runs(Event::Snapshot(vec![r.clone()]));
        run.tasks[0].stage = Stage::Gate;
        assert!(state.observe(&snapshot(&run), &library).is_empty());
        run.tasks[0].stage = Stage::Running;
        assert!(state.observe(&snapshot(&run), &library).is_empty());
        run.tasks[0].stage = Stage::Question;
        let expected = Notice {
            kind: Kind::Waiting,
            target: Target::Run(42, Some("tax".into())),
        };
        assert_eq!(state.observe(&snapshot(&run), &library), [expected]);
        assert!(state.observe(&snapshot(&run), &library).is_empty());
        run.mode = Mode::Completed;
        let done = state.observe(&snapshot(&run), &library);
        assert_eq!(
            done,
            [Notice {
                kind: Kind::Done,
                target: Target::Run(42, None)
            }]
        );
    }

    #[gpui::test]
    fn permission_signals_are_coalesced_and_navigation_sends_no_input(cx: &mut TestAppContext) {
        let (view, cx, commands) = fixture(cx);
        let msg = Message {
            role: "approval".into(),
            text: "private command".into(),
            ..Default::default()
        };
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                for event in [
                    metrics("空闲"),
                    metrics("思考中"),
                    Update::Messages(7, vec![msg.clone()]),
                    Update::Hook(7, msg),
                    metrics("等待输入"),
                ] {
                    w.update(event, window, cx);
                }
                assert_eq!(w.settings.notifications.next_id, 1);
                let notice = &w.settings.notifications.banners[0].1;
                assert_eq!(notice.kind, Kind::Waiting);
                assert!(!notice.description().contains("private"));
                cx.notify();
            })
        });
        cx.run_until_parked();
        apply(&view, cx, act(Action::Open(1)));
        view.read_with(cx, |w, _| {
            assert_eq!(w.library.current, Some(7));
            assert!(w.settings.notifications.banners.is_empty());
        });
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Messages(7, Vec::new()), window, cx);
                for status in ["输出中", "空闲", "空闲", "执行中", "出错", "空闲"] {
                    w.update(metrics(status), window, cx);
                }
                assert_eq!(w.settings.notifications.next_id, 2);
                assert!(w.settings.notifications.banners.is_empty());
                cx.notify();
            })
        });
        assert!(
            !commands
                .try_iter()
                .any(|m| matches!(m, Cmd::Input(..) | Cmd::Deliver(..)))
        );
    }

    #[gpui::test]
    fn disabled_categories_stay_silent_and_local_preview_expires(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        apply(
            &view,
            cx,
            Act::Settings(settings::Action::Open(Page::Notifications)),
        );
        for a in [Action::Completion, Action::Approval, Action::Sound] {
            apply(&view, cx, act(a));
        }
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                for status in ["思考中", "等待输入", "输出中", "空闲"] {
                    w.update(metrics(status), window, cx);
                }
                assert!(w.settings.notifications.banners.is_empty());
                assert!(w.settings.notifications.last_sound.is_none());
            })
        });
        apply(&view, cx, act(Action::Test));
        view.read_with(cx, |w, _| {
            assert!(w.settings.notifications.last_sound.is_some());
            assert_eq!(
                w.settings.notifications.banners[0].1.target,
                Target::Preview
            );
        });
        cx.cx
            .background_executor
            .advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(view.read_with(cx, |w, _| w.settings.notifications.banners.is_empty()));
    }
}
