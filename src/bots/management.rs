//! Configuration changes shared by the desktop and command line.
use super::{Bot, Change, Desk, Receipt, memory, now, prompt, schedule};
use crate::{agents::is_agent, redaction::sensitive};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use std::path::Path;

pub(crate) fn validate_name(value: &str) -> Result<&str> {
    let name = value.trim();
    ensure!(
        (1..=24).contains(&name.chars().count())
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            && !name.eq_ignore_ascii_case("everyone")
            && !sensitive(name),
        "名称限 1–24 个字母、汉字、数字、短横线或下划线，everyone 为保留名"
    );
    Ok(name)
}

struct Template {
    handle: String,
    soul: Option<String>,
    goal: String,
}

impl Desk {
    pub(super) fn add(&self, name: &str, root: &Path, agent: &str, profile: i64) -> Result<String> {
        self.change(Change::Create {
            name: name.into(),
            root: root.into(),
            agent: agent.into(),
            profile,
            template: String::new(),
            soul: None,
            goal: String::new(),
        })
    }

    fn create(
        &self,
        name: &str,
        root: &Path,
        agent: String,
        profile: i64,
        template: Template,
    ) -> Result<Bot> {
        let name = validate_name(name)?;
        let Template { handle, soul, goal } = template;
        ensure!(
            handle.len() <= 64
                && handle
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                && !sensitive(&handle),
            "星使模板无效"
        );
        let goal = if goal.is_empty() {
            goal
        } else {
            prompt(&goal)?
        };
        ensure!(is_agent(&agent), "请选择一个 Agent，不支持 Shell 自动执行");
        let root = root.canonicalize().context("项目目录不可用")?;
        let path = root.to_str().context("项目目录不是 UTF-8")?;
        ensure!(
            root.is_dir() && !path.contains(char::is_control),
            "请选择有效的项目目录或工作树"
        );
        // Reserve the write before allocating an id so a concurrent workspace
        // update cannot invalidate a deferred read snapshot in WAL mode.
        let t = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        ensure!(
            t.query_row(
                "SELECT EXISTS(SELECT 1 FROM profile WHERE id=?1)",
                [profile],
                |r| r.get::<_, bool>(0)
            )?,
            "账号不存在"
        );
        let mut id: i64 = t.query_row("SELECT coalesce(max(id),0)+1 FROM bot_config", [], |r| {
            r.get(0)
        })?;
        while memory::directory(&self.base, id).symlink_metadata().is_ok() {
            id += 1;
        }
        let inserted = t.execute(
            "INSERT INTO bot_config(id,name,root,agent,profile) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(name) DO NOTHING",
            params![id, name, path, agent, profile],
        )?;
        ensure!(inserted == 1, "Bot 名称重复，归档名称也会保留");
        if !handle.is_empty() || !goal.is_empty() {
            t.execute(
                "INSERT INTO bot_template(bot,handle,goal) VALUES(?1,?2,?3)",
                params![id, handle, goal],
            )?;
        }
        let dir = memory::create(&self.base, id, name, soul.as_deref())?;
        t.commit()?;
        Ok(Bot {
            id,
            name: name.into(),
            root,
            agent,
            profile,
            enabled: true,
            home: dir.keep(),
            template: handle,
            goal,
        })
    }
    pub(super) fn add_crew(&self, name: &str, mut ids: Vec<i64>) -> Result<String> {
        let name = validate_name(name)?;
        ids.sort_unstable();
        ids.dedup();
        ensure!((2..=16).contains(&ids.len()), "请选择 2–16 位不同的 Bot");
        for id in &ids {
            self.bot(*id)?;
        }
        let t = self.db.unchecked_transaction()?;
        t.execute("INSERT INTO bot_crew(name) VALUES(?1)", [name])
            .context("已有同名 Crew")?;
        let id = t.last_insert_rowid();
        for bot in ids {
            t.execute("INSERT INTO bot_member VALUES(?1,?2)", params![id, bot])?;
        }
        t.commit()?;
        Ok(format!("已创建 Crew · {name}"))
    }
    pub(super) fn change(&self, change: Change) -> Result<String> {
        Ok(match self.apply(change)? {
            Receipt::Created(bot) => format!("已创建 @{} · #{}", bot.name, bot.id),
            Receipt::Saved(_, _, notice) | Receipt::Notice(notice) => notice,
        })
    }

    pub(super) fn apply(&self, change: Change) -> Result<Receipt> {
        let notice = match change {
            Change::Create {
                name,
                root,
                agent,
                profile,
                template,
                soul,
                goal,
            } => {
                let preset = Template {
                    handle: template,
                    soul,
                    goal,
                };
                return self
                    .create(&name, &root, agent, profile, preset)
                    .map(Receipt::Created);
            }
            Change::Toggle(id, enabled) => self.toggle(id, enabled),
            Change::Archive(id) => self.archive(id),
            Change::Save {
                bot,
                doc,
                original,
                text,
            } => {
                self.bot(bot)?;
                memory::save(&self.base, bot, doc, &original, &text)?;
                return Ok(Receipt::Saved(
                    bot,
                    doc,
                    format!("已更新 {}，下次派发时生效", doc.name()),
                ));
            }
            Change::Run(id, goal) => self.launch(vec![self.bot(id)?], &goal, "手动", None, None),
            Change::Reply(id, text) => self.reply(id, &text),
            Change::Crew(name, ids) => self.add_crew(&name, ids),
            Change::Group(id, text) => self.group(id, &text),
            Change::Disband(id) => {
                ensure!(
                    self.db.execute("DELETE FROM bot_crew WHERE id=?1", [id])? == 1,
                    "Crew 不存在"
                );
                Ok("已解散 Crew，保留成员和执行记录".into())
            }
            Change::Schedule {
                bot,
                goal,
                rule,
                filter,
            } => self.add_plan(bot, &rule, &goal, &filter),
            Change::Enable(id, on) => self.set_plan(id, on),
            Change::Remove(id) => {
                ensure!(
                    self.db.execute("DELETE FROM bot_plan WHERE id=?1", [id])? == 1,
                    "计划不存在"
                );
                Ok("已移除计划".into())
            }
            Change::Fire(id) => self.fire(&self.plan(id)?, None),
        }?;
        Ok(Receipt::Notice(notice))
    }

    fn toggle(&self, id: i64, enabled: bool) -> Result<String> {
        self.bot(id)?;
        let t = self.db.unchecked_transaction()?;
        if enabled {
            for plan in self
                .plans()?
                .into_iter()
                .filter(|p| p.bot == id && p.enabled && p.next.is_some())
            {
                let next = schedule::next(&plan.rule, plan.anchor, now())?;
                t.execute(
                    "UPDATE bot_plan SET next=?1,enabled=?2 WHERE id=?3",
                    params![next, next.is_some(), plan.id],
                )?;
            }
        }
        t.execute(
            "UPDATE bot_config SET enabled=?1 WHERE id=?2",
            params![enabled, id],
        )?;
        t.commit()?;
        Ok(if enabled {
            "Bot 已启用"
        } else {
            "Bot 已暂停，已派发任务继续运行"
        }
        .into())
    }

    fn archive(&self, id: i64) -> Result<String> {
        self.bot(id)?;
        ensure!(!self.busy(id)?, "还有未完成任务，请先处理或关闭对应会话");
        ensure!(
            !self.crews()?.iter().any(|c| c.members.contains(&id)),
            "请先解散包含此 Bot 的 Crew"
        );
        let t = self.db.unchecked_transaction()?;
        t.execute("DELETE FROM bot_plan WHERE bot=?1", [id])?;
        t.execute(
            "UPDATE bot_config SET enabled=0,archived=1 WHERE id=?1",
            [id],
        )?;
        t.commit()?;
        Ok("已归档，保留认知文件与运行记录".into())
    }
}
