//! A deliberately small remote command vocabulary. Client data never selects
//! executable names, IPC methods, filesystem paths or terminal control bytes.
use super::*;
use crate::runs::{Mode as RunMode, Run, Stage};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
pub(super) fn hostname() -> String {
    std::env::var("STARS_HOST_NAME")
        .ok()
        .or_else(sysinfo::System::host_name)
        .map(|s| summary(&s))
        .unwrap_or_else(|| "Stars".into())
}
fn send(tx: &Sender, cmd: Command) -> Result<()> {
    tx.try_send(cmd)
        .map_err(|_| anyhow::anyhow!("工作台忙，请稍后再试"))
}
pub(super) fn active(tx: &Sender) -> Result<HashMap<i64, Info>> {
    let (ch, rx) = mpsc::channel();
    send(tx, Command::Mobile(Mobile::Snapshot(ch)))?;
    Ok(rx
        .recv_timeout(Duration::from_secs(4))?
        .into_iter()
        .map(|s| (s.id, s))
        .collect())
}
pub(super) fn cards(db: &Store, live: &HashMap<i64, Info>) -> Result<Vec<Value>> {
    let mut all = vec![];
    let mut owned = HashSet::new();
    let mut stmt=db.0.prepare("SELECT r.plan FROM rc_runs r JOIN current_project p ON p.root=r.root
        WHERE r.closed=0 OR r.id IN (SELECT k.id FROM rc_runs k JOIN current_project q ON q.root=k.root
        WHERE k.closed=1 ORDER BY k.id DESC LIMIT 24) ORDER BY r.id DESC")?;
    for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let r: Run = serde_json::from_str(&row?)?;
        if r.mode == RunMode::Cancelled {
            continue;
        }
        for t in r.tasks {
            if let Some(s) = t.session {
                owned.insert(s);
            }
            let kind = if t.pending() {
                "gate"
            } else if t.stage == Stage::Done {
                "done"
            } else {
                continue;
            };
            let body = if !t.note.is_empty() {
                &t.note
            } else {
                t.spec.gate.as_ref().unwrap_or(&t.spec.prompt)
            };
            all.push(json!({"kind":kind,"run":r.id,"task":t.spec.id,"session":t.session,
                "title":summary(&format!("#{} · {} · {}",r.id,t.spec.id,r.goal)),"text":summary(body),"time":t.updated,
                "decision":t.stage,"instructions":summary(&t.instructions)}));
        }
    }
    let mut stmt=db.0.prepare("SELECT j.id,b.name,j.state,j.session,j.detail,j.started,j.goal FROM bot_job j JOIN bot_config b ON b.id=j.bot WHERE b.workspace=(SELECT id FROM active_workspace) AND (j.state IN ('approval','waiting','running','launching','queued') OR j.id IN (SELECT id FROM bot_job WHERE root IN (SELECT root FROM current_project) ORDER BY id DESC LIMIT 48)) ORDER BY j.id DESC")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let session: Option<i64> = row.get(3)?;
        if let Some(s) = session {
            owned.insert(s);
        }
        let state: String = row.get(2)?;
        let kind = match state.as_str() {
            "waiting" => "question",
            "approval"
                if session
                    .and_then(|s| live.get(&s))
                    .is_some_and(|s| s.approval) =>
            {
                "approval"
            }
            "approval" => "native",
            "done" => "done",
            _ => "bot",
        };
        let name: String = row.get(1)?;
        let goal: String = row.get(6)?;
        all.push(json!({"kind":kind,"job":row.get::<_,i64>(0)?,"session":session,"time":row.get::<_,i64>(5)?,
            "title":summary(&format!("@{name} · {goal}")),"text":summary(&row.get::<_,String>(4)?),"status":state}));
    }
    for info in live.values().filter(|l| !owned.contains(&l.id)) {
        let kind = if info.waiting {
            "waiting"
        } else if !info.summary.is_empty() && info.status == "空闲" {
            "done"
        } else {
            continue;
        };
        all.push(json!({"kind":kind,"title":format!("Session #{} · {}",info.id,info.status),"session":info.id,"launch":info.run,"text":info.summary}));
    }
    let mut stmt=db.0.prepare("SELECT id,session,agent,last_seen,exit FROM launches WHERE exit IS NOT NULL AND root IN (SELECT root FROM current_project) AND session IN (SELECT id FROM session) ORDER BY id DESC LIMIT 24")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let session: i64 = row.get(1)?;
        if owned.contains(&session) {
            continue;
        }
        let code: i64 = row.get(4)?;
        let title = format!("{} · #{session}", row.get::<_, String>(2)?);
        all.push(json!({"kind":if code==0{"done"}else{"bot"},"title":title,"session":session,"launch":row.get::<_,i64>(0)?,"time":row.get::<_,i64>(3)?,"text":format!("进程已结束 · {code}")}));
    }
    for v in &mut all {
        v["id"] = json!(digest(&v.to_string())[..24]);
    }
    all.sort_by_key(|v| {
        (
            !urgent(v),
            std::cmp::Reverse(v["time"].as_i64().unwrap_or(i64::MAX)),
        )
    });
    Ok(all)
}
fn urgent(card: &Value) -> bool {
    matches!(
        card["kind"].as_str(),
        Some("approval" | "waiting" | "question" | "gate" | "native")
    )
}
pub(super) fn state(db: &Store, tx: &Sender) -> Result<Value> {
    let live = active(tx)?;
    let catalog = db.catalog()?;
    let projects = catalog
        .projects
        .iter()
        .filter(|(_, p)| p.parent.is_none())
        .map(|(root, p)| {
            let name = if p.name.is_empty() {
                root.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                p.name.clone()
            };
            json!({"id":p.id,"name":summary(&name)})
        })
        .collect::<Vec<_>>();
    let workspace = catalog
        .spaces
        .iter()
        .find(|w| w.id == catalog.active)
        .context("找不到工作区")?;
    let mut events = cards(db, &live)?;
    let mut sessions = Vec::new();
    let mut totals = HashMap::new();
    let mut by_root = HashMap::new();
    let remote =
        db.0.prepare("SELECT session FROM host_session")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<HashSet<i64>, _>>()?;
    for s in db
        .launchable_sessions()?
        .into_iter()
        .rev()
        .filter(|s| !remote.contains(&s.id))
    {
        let info = live.get(&s.id);
        if sessions.len() >= 128 && info.is_none() {
            continue;
        }
        let changes = if info.is_some() && by_root.len() < 32 {
            *by_root
                .entry(s.root.clone())
                .or_insert_with(|| git::changes(&s.root))
        } else {
            (0, 0)
        };
        totals.insert(s.id, changes);
        let project = catalog.projects.get(&s.root);
        let root = project.and_then(|p| p.parent.as_ref()).unwrap_or(&s.root);
        let name = catalog
            .projects
            .get(root)
            .filter(|p| !p.name.is_empty())
            .map_or_else(
                || root.file_name().unwrap_or_default().to_string_lossy(),
                |p| p.name.as_str().into(),
            );
        let status = info.map_or("休眠", |i| {
            if i.status.is_empty() {
                "运行中"
            } else {
                &i.status
            }
        });
        sessions.push(json!({"id":s.id,"agent":s.agent,"project":summary(&name),"status":status,"live":info.is_some(),"profile":s.link.profile,"tokens":s.metrics.tokens,"cost":s.metrics.cost_usd,"summary":info.map_or("",|i|i.summary.as_str()),"added":changes.0,"deleted":changes.1}));
    }
    sessions.sort_by_key(|s| s["live"] != true);
    for v in &mut events {
        let (a, d) = v["session"]
            .as_i64()
            .and_then(|s| totals.get(&s))
            .copied()
            .unwrap_or_default();
        v["added"] = json!(a);
        v["deleted"] = json!(d);
    }
    let bots=db.0.prepare("SELECT b.id,b.name,b.agent,b.enabled,p.id FROM bot_config b LEFT JOIN project p ON p.root=b.root WHERE b.workspace=(SELECT id FROM active_workspace) AND b.archived=0 ORDER BY b.id")?.query_map([],|r|{
        Ok(json!({"id":r.get::<_,i64>(0)?,"project":r.get::<_,Option<i64>>(4)?,"name":r.get::<_,String>(1)?,"agent":r.get::<_,String>(2)?,"enabled":r.get::<_,bool>(3)?}))
    })?.collect::<Result<Vec<_>,_>>()?;
    let profiles = db
        .profiles()?
        .into_iter()
        .map(|p| json!({"id":p.id,"label":p.label}))
        .collect::<Vec<_>>();
    let quota=db.limits()?.into_iter().map(|q|json!({"profile":q.profile,"agent":q.agent,"five":q.five.map(|v|v.used_pct),"week":q.week.map(|v|v.used_pct)})).collect::<Vec<_>>();
    let split = events.partition_point(urgent);
    Ok(
        json!({"workspace":{"id":workspace.id,"name":workspace.name},"projects":projects,"host":hostname(),"sessions":sessions,"bots":bots,"profiles":profiles,"profile":db.selected_profile(),"quota":quota,
        "feed":&events[..(split+20).min(events.len())],"activity":&events[split..]}),
    )
}
fn invoke(tx: &Sender, args: &[&str]) -> Result<String> {
    invoke_in(tx, args, Store::directory()?)
}
fn invoke_in(tx: &Sender, args: &[&str], cwd: PathBuf) -> Result<String> {
    let (reply, rx) = mpsc::channel();
    send(
        tx,
        Command::Cli(crate::jobs::Cli {
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd,
            session: None,
            reply,
        }),
    )?;
    rx.recv_timeout(Duration::from_secs(12))
        .context("操作超时，请刷新状态")?
        .map_err(anyhow::Error::msg)
}
fn apply(tx: &Sender, mutation: Mutation) -> Result<String> {
    let (reply, rx) = mpsc::channel();
    send(tx, Command::Mobile(Mobile::Action(mutation, reply)))?;
    rx.recv_timeout(Duration::from_secs(6))?
        .map_err(anyhow::Error::msg)?;
    Ok("已提交至工作台".into())
}
pub(super) fn action(db: &Store, tx: &Sender, v: &Value) -> Result<Value> {
    let text = v["text"].as_str().unwrap_or_default().trim();
    ensure!(
        text.len() <= 16384 && !text.chars().any(|c| c.is_control() && c != '\n'),
        "内容过长或含控制字符"
    );
    let id = |k: &str| v[k].as_i64().filter(|n| *n > 0).context("目标编号无效");
    let field = |k: &str| v[k].as_str().context("缺少请求参数");
    let event = |kind: &str| -> Result<Value> {
        let current = cards(db, &active(tx)?)?;
        current
            .into_iter()
            .find(|c| c["kind"] == kind && c["id"] == v["event"])
            .context("审批已变更或处理，请刷新动态")
    };
    let message = match field("action")? {
        "gate" => {
            let card = event("gate")?;
            ensure!(
                v["run"] == card["run"] && v["task"] == card["task"],
                "审批目标不匹配"
            );
            let run = id("run")?.to_string();
            let mut args = vec![
                "run",
                "gate",
                "--run",
                &run,
                "--task",
                field("task")?,
                "--decision",
                field("decision")?,
            ];
            if !text.is_empty() {
                args.extend(["--message", text]);
            }
            invoke(tx, &args)?
        }
        "answer" => {
            ensure!(event("question")?["job"] == v["job"], "待答复目标不匹配");
            invoke(
                tx,
                &[
                    "bot",
                    "reply",
                    "--id",
                    &id("job")?.to_string(),
                    "--text",
                    text,
                ],
            )?
        }
        "approval" => {
            ensure!(event("approval")?["job"] == v["job"], "审批目标不匹配");
            let yes = match field("decision")? {
                "approve" => true,
                "reject" => false,
                _ => bail!("审批参数无效"),
            };
            apply(tx, Mutation::Decision(id("job")?, yes, text.into()))?
        }
        "bot" => {
            let project = id("project")?;
            let bot = id("bot")?;
            let root:String=db.0.query_row("SELECT p.root FROM current_project p JOIN bot_config b ON p.workspace=b.workspace WHERE p.parent IS NULL AND p.id=?1 AND b.id=?2 AND (b.root IS NULL OR b.root=p.root) AND b.archived=0 AND b.enabled=1",params![project,bot], |r|r.get(0)).context("项目或助手不在当前工作区")?;
            invoke_in(
                tx,
                &["bot", "run", "--bot", &bot.to_string(), "--prompt", text],
                root.into(),
            )?
        }
        "reply" => {
            if v.get("event").is_some() {
                ensure!(event("waiting")?["session"] == v["session"], "会话不匹配");
            }
            apply(tx, Mutation::Reply(id("session")?, text.into()))?
        }
        "profile" => apply(
            tx,
            Mutation::Profile(v["profile"].as_i64().context("账号无效")?),
        )?,
        "diff" => return git::review(db, id("session")?, None),
        "commit" => return git::review(db, id("session")?, Some((field("revision")?, text))),
        _ => bail!("不支持该操作"),
    };
    Ok(json!({"ok":true,"message":summary(&message)}))
}
