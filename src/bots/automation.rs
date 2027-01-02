//! Time and event triggers claim their occurrence before dispatching a job.
use super::{Desk, Plan, clean, now, prompt, schedule};
use crate::redaction::sensitive;
use anyhow::{Context, Result, ensure};
use rusqlite::params;

impl Desk {
    pub(super) fn add_plan(
        &self,
        bot: i64,
        rule: &str,
        goal: &str,
        filter: &str,
        root: &std::path::Path,
    ) -> Result<String> {
        let target = self.bot(bot)?;
        ensure!(!target.is_project(), "请选择工作区助手");
        self.validate_root(root, target.workspace)?;
        let goal = prompt(goal)?;
        let filter = filter.trim();
        let rule = schedule::normalize(rule)?;
        ensure!(
            filter.is_empty()
                || (rule.starts_with("event:")
                    && filter.len() <= 200
                    && !filter.contains(char::is_control)
                    && !sensitive(filter)),
            "事件筛选词必须是普通短文本"
        );
        let now = now();
        let anchor = (now / 60 + 1) * 60;
        let next = schedule::next(&rule, anchor, now)?;
        ensure!(
            next.is_some() || rule.starts_with("event:"),
            "规则没有未来触发时间"
        );
        self.db
            .execute(
                "INSERT INTO bot_plan(bot,rule,goal,filter,anchor,next,root) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![bot, rule, goal, filter, anchor, next,root.to_string_lossy()],
            )
            .context("无法保存，请检查是否已有相同的自动化")?;
        Ok(format!(
            "已启用自动化 #{} · {}",
            self.db.last_insert_rowid(),
            schedule::label(&rule)
        ))
    }
    pub(super) fn set_plan(&self, id: i64, enabled: bool) -> Result<String> {
        let plan = self.plan(id)?;
        let next = if enabled {
            schedule::next(&plan.rule, plan.anchor, now())?
        } else {
            None
        };
        ensure!(
            !enabled || plan.rule.starts_with("event:") || next.is_some(),
            "规则已到期，请创建新的自动化"
        );
        self.db.execute(
            "UPDATE bot_plan SET enabled=?1,next=?2 WHERE id=?3",
            params![enabled, next, id],
        )?;
        Ok(if enabled {
            "自动化已启用"
        } else {
            "自动化已暂停"
        }
        .into())
    }

    pub(super) fn fire(&self, plan: &Plan, event: Option<&str>) -> Result<String> {
        let bot = self.worker(plan.bot)?;
        self.launch(
            vec![bot],
            &plan.goal,
            &format!("计划 #{} · {}", plan.id, schedule::label(&plan.rule)),
            None,
            event,
            &plan.root,
        )
    }
    fn log_fire(&self, plan: &Plan, ts: i64, event: Option<&str>) -> Result<()> {
        let note = self
            .fire(plan, event)
            .unwrap_or_else(|e| clean(&format!("跳过 · {e:#}"), 200));
        self.db.execute(
            "UPDATE bot_plan SET last=?1,note=?2 WHERE id=?3",
            params![ts, note, plan.id],
        )?;
        Ok(())
    }
    pub(super) fn trigger(&self, kind: &str, summary: &str, ts: i64) -> Result<bool> {
        use sha2::{Digest, Sha256};
        ensure!(
            schedule::TRIGGERS.iter().any(|(name, _)| *name == kind),
            "未知自动化事件"
        );
        let event = clean(summary, 2048);
        let receipt = Sha256::digest(event.as_bytes());
        let key = format!("event:{kind}");
        let mut any = false;
        for plan in self
            .plans()?
            .into_iter()
            .filter(|p| p.enabled && p.rule == key && event.contains(&p.filter))
        {
            // Capture only a digest. A repeated delivery must not launch the
            // same plan twice; an explicitly different event may still run.
            let claimed = self.db.execute(
                "UPDATE bot_plan SET receipt=?1,last=?2 WHERE id=?3 AND enabled=1
                AND bot IN (SELECT id FROM bot_config WHERE enabled=1 AND archived=0)
                AND (receipt IS NULL OR receipt!=?1 OR last < ?2 - 60)",
                params![&receipt[..], ts, plan.id],
            )?;
            if claimed == 1 {
                self.log_fire(&plan, ts, Some(&event))?;
                any = true;
            }
        }
        Ok(any)
    }
    pub(super) fn deadline(&self) -> Result<Option<i64>> {
        Ok(self.db.query_row(
            "SELECT min(p.next) FROM bot_plan p JOIN bot_config b ON b.id=p.bot
            WHERE p.enabled=1 AND b.enabled=1 AND b.archived=0",
            [],
            |r| r.get(0),
        )?)
    }
    pub(super) fn advance(&self, ts: i64, restart: bool) -> Result<bool> {
        if self.deadline()?.is_none_or(|due| due > ts) {
            return Ok(false);
        }
        let mut any = false;
        for plan in self
            .read_plans(None)?
            .into_iter()
            .filter(|p| p.enabled && p.next.is_some_and(|due| due <= ts))
        {
            let Some(due) = plan.next else { continue };
            let (next, note) = match schedule::next(&plan.rule, plan.anchor, ts) {
                Ok(next) => (next, None),
                Err(e) => (None, Some(clean(&format!("规则已停用 · {e}"), 180))),
            };
            let skip = restart || ts - due >= 60 || note.is_some();
            let reason = note.unwrap_or_else(|| {
                if skip {
                    "离线期间已错过，不补发".into()
                } else {
                    "正在分配".into()
                }
            });
            // Claim *before* any child can start. A crash between statement and
            // dispatch may skip work, but never replays an expensive prompt.
            let claimed = self.db.execute(
                "UPDATE bot_plan SET next=?1,enabled=?2,note=?3 WHERE id=?4 AND enabled=1 AND next=?5
                AND bot IN (SELECT id FROM bot_config WHERE enabled=1 AND archived=0)",
                params![next,next.is_some(),reason,plan.id,due],
            )?;
            if claimed == 1 {
                if !skip {
                    self.log_fire(&plan, ts, None)?;
                }
                any = true;
            }
        }
        Ok(any)
    }
}
