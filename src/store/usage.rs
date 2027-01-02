//! A launch can span models and days. Persist only differences between
//! consecutive cumulative samples and advance the checkpoint after commit.
use super::{Store, sessions::write_metrics};
use crate::{
    ledger::{Bucket, Limits},
    session::{Metrics, Quota},
};
use anyhow::Result;
use chrono::Local;
use rusqlite::{OptionalExtension, params};

impl Store {
    pub fn begin_run(&self, session: i64) -> Result<i64> {
        let t = Local::now().timestamp();
        let tx = self.0.unchecked_transaction()?;
        let run: i64 = tx.query_row(
            "INSERT INTO launches(session,profile,agent,root,started,last_seen,bot)
             SELECT s.id,d.profile,s.agent,s.root,?2,?2,(SELECT bot FROM session_bot WHERE session=s.id)
             FROM session s JOIN session_detail d ON s.id=d.session WHERE s.id=?1
             RETURNING id",
            params![session, t],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO usage_minute VALUES(?1,?2,'',0,0,0,0,NULL)",
            params![run, t / 60 * 60],
        )?;
        write_metrics(&tx, session, &Metrics::default())?;
        tx.commit()?;
        Ok(run)
    }

    pub fn record(
        &self,
        run: i64,
        last: &mut Metrics,
        m: &Metrics,
        exit: Option<i64>,
    ) -> Result<()> {
        let now = Local::now().timestamp();
        let tx = self.0.unchecked_transaction()?;
        let session = tx.query_row(
            "UPDATE launches SET last_seen=?2,exit=?3,response=coalesce(?4,response)
             WHERE id=?1 RETURNING session",
            params![run, now, exit, m.response_ms],
            |row| row.get(0),
        )?;
        write_metrics(&tx, session, m)?;
        let delta = [
            m.input.saturating_sub(last.input),
            m.output.saturating_sub(last.output),
            m.cache_read.saturating_sub(last.cache_read),
            m.cache_write.saturating_sub(last.cache_write),
        ];
        let usd = m
            .cost_usd
            .map(|v| (v - last.cost_usd.unwrap_or_default()).max(0.));
        if delta.iter().any(|&d| d > 0)
            || usd.is_some_and(|v| v > 0.)
            || (last.cost_usd.is_none() && usd.is_some())
        {
            tx.execute("INSERT INTO usage_minute VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
            ON CONFLICT(run,stamp,model) DO UPDATE SET i=i+excluded.i,o=o+excluded.o,r=r+excluded.r,w=w+excluded.w,
            usd=CASE WHEN usd IS NULL AND excluded.usd IS NULL THEN NULL ELSE coalesce(usd,0)+coalesce(excluded.usd,0) END",
            params![run,now/60*60,m.model,delta[0],delta[1],delta[2],delta[3],usd])?;
        }
        for (h, quota, previous) in [
            (5, m.five_hour, last.five_hour),
            (168, m.seven_day, last.seven_day),
        ] {
            if quota != previous
                && let Some(q) = quota
            {
                tx.execute("INSERT OR REPLACE INTO account_limits SELECT profile,agent,?2,?3,?4 FROM launches WHERE id=?1",params![run,h,q.used_pct,q.resets_at])?;
            }
        }
        tx.commit()?;
        // Keep the high water mark across log rotation or temporary read failures.
        let mut next = m.clone();
        next.input = last.input.max(m.input);
        next.output = last.output.max(m.output);
        next.cache_read = last.cache_read.max(m.cache_read);
        next.cache_write = last.cache_write.max(m.cache_write);
        next.cost_usd = match (last.cost_usd, m.cost_usd) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        *last = next;
        Ok(())
    }
    pub fn limits(&self) -> Result<Vec<Limits>> {
        let now = Local::now().timestamp();
        let profiles = self.profiles()?;
        let mut stmt=self.0.prepare("SELECT DISTINCT profile,agent FROM launches WHERE agent!='shell' UNION SELECT profile,agent FROM account_limits ORDER BY 1,2")?;
        let mut limits = Vec::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (profile, agent) = row?;
            let Some(p) = profiles.iter().find(|p| p.id == profile) else {
                continue;
            };
            let mut l = Limits {
                profile,
                agent,
                ..Default::default()
            };
            for (k, h, cap) in [(0, 5, p.short), (1, 168, p.long)] {
                let (used, first): (u64, Option<i64>) = self.0.query_row(
                    "SELECT coalesce(sum(i+o+r+w),0),min(stamp)
                     FROM usage_minute u JOIN launches l ON u.run=l.id
                     WHERE l.profile=?1 AND agent=?2 AND stamp>?3 AND (i+o+r+w)>0",
                    params![profile, l.agent, now - h * 3600],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                l.spent[k] = used;
                let mut quota = self
                    .0
                    .query_row(
                        "SELECT used,reset FROM account_limits
                     WHERE profile=?1 AND agent=?2 AND hours=?3 AND (reset>?4 OR reset=0)",
                        params![profile, l.agent, h, now],
                        |r| {
                            Ok(Quota {
                                used_pct: r.get(0)?,
                                resets_at: r.get(1)?,
                            })
                        },
                    )
                    .optional()?;
                if quota.is_none() && cap > 0 {
                    l.local[k] = true;
                    quota = Some(Quota {
                        used_pct: 100. * used as f64 / cap as f64,
                        resets_at: first.map_or(0, |t| t + h * 3600),
                    });
                }
                if k == 0 {
                    l.five = quota
                } else {
                    l.week = quota
                }
            }
            limits.push(l);
        }
        Ok(limits)
    }
    pub fn buckets(&self) -> Result<Vec<Bucket>> {
        let mut stmt=self.0.prepare("SELECT run,date(stamp,'unixepoch','localtime') AS day,profile,coalesce(p.parent,p.root),agent,model,started,last_seen,exit,response,sum(i),sum(o),sum(r),sum(w),sum(usd),l.bot
        FROM usage_minute u JOIN launches l ON l.id=u.run JOIN current_project p ON p.root=l.root GROUP BY run,day,model ORDER BY day,run")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Bucket {
                    bot: r.get(15)?,
                    run: r.get(0)?,
                    day: r.get(1)?,
                    profile: r.get(2)?,
                    root: r.get(3)?,
                    agent: r.get(4)?,
                    model: r.get(5)?,
                    start: r.get(6)?,
                    stop: r.get(7)?,
                    exit: r.get(8)?,
                    response: r.get(9)?,
                    input: r.get(10)?,
                    output: r.get(11)?,
                    read: r.get(12)?,
                    write: r.get(13)?,
                    cost: r.get(14)?,
                })
            })?
            .collect::<Result<_, _>>()?)
    }
}
