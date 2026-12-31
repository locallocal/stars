//! Bounded blocking receive with deadlines for drawing, telemetry and initial
//! prompts. Check timers after each command so heavy PTY traffic cannot starve them.
use super::{Command, Core, Live, Ui, Update, project::Scan};
use crate::{
    jobs::{self, Owner},
    session::Message,
    store::Store,
};
use anyhow::Result;
use std::{
    ops::ControlFlow,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

const DRAW_INTERVAL: Duration = Duration::from_millis(8);
const POLL_INTERVAL: Duration = Duration::from_millis(1500);

impl Core {
    fn next_deadline(&self, tick: Instant, draw: Instant) -> Instant {
        let due = if self.views.dirty() {
            draw.min(tick)
        } else {
            tick
        };
        self.live
            .values()
            .filter_map(|l| l.initial.as_ref().map(|p| p.at))
            .fold(due, Instant::min)
    }

    pub(super) fn run(&mut self, rx: Receiver<Command>) {
        let mut system = sysinfo::System::new();
        let mut tick = Instant::now();
        let mut draw = tick;
        while !self.ui.is_closed() {
            let due = self.next_deadline(tick, draw);
            match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(cmd) => match self.dispatch(cmd) {
                    Ok(ControlFlow::Break(())) => break,
                    Ok(ControlFlow::Continue(())) => (),
                    Err(e) => self.error(format!("{e:#}")),
                },
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => (),
            }
            self.flush_initial();
            if self.views.dirty() && Instant::now() >= draw {
                if let Err(e) = self.publish_frames() {
                    self.error(e.to_string());
                }
                draw = Instant::now() + DRAW_INTERVAL;
            }
            if Instant::now() >= tick {
                if let Err(e) = self.poll(&mut system) {
                    self.error(e.to_string());
                }
                tick = Instant::now() + POLL_INTERVAL;
            }
        }
    }

    fn poll(&mut self, system: &mut sysinfo::System) -> Result<()> {
        system.refresh_cpu_usage();
        system.refresh_memory();
        self.send(Update::Health(
            system.global_cpu_usage(),
            system.used_memory() as f64 / 1_073_741_824.,
        ));
        self.mobile.tick(&self.db)?;
        let mut changed = false;
        for (&id, live) in &mut self.live {
            let bot = live.owner.filter(|o| matches!(o, Owner::Bot(_)));
            let prior = bot.and_then(|_| live.approval().cloned());
            changed |= live.sample(&self.db, &self.ui, id, None)?;
            if let Some(owner) = bot {
                let current = live.approval();
                if current != prior.as_ref() {
                    let msg = current.cloned().unwrap_or_else(|| Message {
                        role: "system".into(),
                        title: "approval_resolved".into(),
                        ..Default::default()
                    });
                    self.services.event(owner, jobs::Event::Message(msg));
                }
            }
        }
        if changed || self.quota_refresh.elapsed() > Duration::from_secs(30) {
            self.quota_refresh = Instant::now();
            self.send(Update::Limits(self.db.limits()?));
        }
        if !self.refresh_inflight
            && let Some(root) = self.refresh.take()
        {
            self.jobs.send(Scan::Read(root, false))?;
            self.refresh_inflight = true;
        }
        Ok(())
    }
}

impl Live {
    pub(super) fn approval(&self) -> Option<&Message> {
        self.messages.iter().rev().find(|m| m.role == "approval")
    }

    pub(super) fn sample(
        &mut self,
        db: &Store,
        ui: &Ui,
        id: i64,
        exit: Option<i64>,
    ) -> Result<bool> {
        self.stats.poll();
        let messages = self.stats.messages();
        if messages != self.messages {
            self.messages = messages.clone();
            let _ = ui.send_blocking(Update::Messages(id, messages));
        }
        let m = self.stats.snapshot();
        let changed = m.tokens != self.last.tokens
            || m.five_hour != self.last.five_hour
            || m.seven_day != self.last.seven_day;
        if m != self.last || exit.is_some() {
            db.record(self.run, &mut self.accounted, &m, exit)?;
            self.last = m.clone();
            let _ = ui.send_blocking(Update::Metrics(id, m));
        }
        Ok(changed)
    }
}
