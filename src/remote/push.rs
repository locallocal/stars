//! Optional standards-based Web Push. Subscriptions are scoped to paired
//! devices, and only opaque event IDs and generic notices leave the host.
use super::*;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    process::Stdio,
    thread,
};

fn key_ok(key: &str, len: usize) -> bool {
    key.len() == len
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn valid(s: &Value) -> bool {
    let Some(url) = s["endpoint"].as_str() else {
        return false;
    };
    let host = url
        .strip_prefix("https://")
        .and_then(|p| p.split_once('/'))
        .map(|(h, _)| h);
    matches!(
        host,
        Some(
            "fcm.googleapis.com"
                | "updates.push.services.mozilla.com"
                | "push.services.mozilla.com"
                | "web.push.apple.com"
        )
    ) && url.len() < 2048
        && url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
        && s["keys"]["auth"].as_str().is_some_and(|s| key_ok(s, 22))
        && s["keys"]["p256dh"].as_str().is_some_and(|s| key_ok(s, 87))
}
pub(super) fn configure(db: &Store, device: i64, data: &Value) -> Result<Value> {
    if data["action"] == "unsubscribe" {
        db.0.execute("DELETE FROM web_push WHERE device=?1", [device])?;
    } else {
        let key = public_key().context("此主机未配置 Web Push")?;
        let s = &data["subscription"];
        ensure!(valid(s), "浏览器订阅或推送服务不受支持");
        let value = json!({"endpoint":s["endpoint"],"keys":{"auth":s["keys"]["auth"],"p256dh":s["keys"]["p256dh"]}});
        db.0.execute(
            "INSERT OR REPLACE INTO web_push(device,subscription,pubkey) VALUES(?1,?2,?3)",
            params![device, value.to_string(), key],
        )?;
    }
    Ok(json!({"ok":true,"message":"已更新通知"}))
}
pub(super) fn describe(db: &Store, device: i64, state: &mut Value) -> Result<()> {
    if let Some(k) = public_key() {
        let on: bool = db.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM web_push WHERE device=?1 AND pubkey=?2)",
            params![device, k],
            |r| r.get(0),
        )?;
        state["pushKey"] = json!(k);
        state["pushEnabled"] = json!(on);
    }
    Ok(())
}
fn config() -> Option<(PathBuf, PathBuf)> {
    let node = PathBuf::from(std::env::var_os("STARS_PUSH_NODE")?);
    let worker = PathBuf::from(std::env::var_os("STARS_PUSH_WORKER")?);
    (node.is_absolute() && node.is_file() && worker.is_absolute() && worker.is_file())
        .then_some((node, worker))
}
fn public_key() -> Option<String> {
    config()?;
    let k =
        std::fs::read_to_string(std::env::home_dir()?.join(".stars-bridge/vapid.json.pub")).ok()?;
    key_ok(k.trim(), 87).then(|| k.trim().to_owned())
}
pub(super) fn start(tx: Sender, access: Arc<Mutex<Access>>) {
    let Some((node, worker)) = config() else {
        return;
    };
    let Some(key) = public_key() else { return };
    thread::spawn(move || {
        let Ok(db) = Store::open() else { return };
        let mut known: HashMap<i64, HashSet<String>> = HashMap::new();
        while access.lock().is_ok_and(|a| a.active) {
            let result = (|| -> Result<()> {
                let clients =
                    db.0.prepare("SELECT device,subscription FROM web_push WHERE pubkey=?1")?
                        .query_map([&key], |r| {
                            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                        })?
                        .collect::<Result<HashMap<_, _>, _>>()?;
                known.retain(|device, _| clients.contains_key(device));
                if clients.is_empty() {
                    return Ok(());
                }
                let cards = api::cards(&db, &api::active(&tx)?)?;
                for (device, sub) in clients {
                    let ids = cards
                        .iter()
                        .filter_map(|v| v["id"].as_str().map(String::from))
                        .collect::<HashSet<_>>();
                    let previous = known.entry(device).or_insert_with(|| ids.clone());
                    let Some(c) = cards.iter().find(|c| {
                        c["kind"] != "bot" && !previous.contains(c["id"].as_str().unwrap_or(""))
                    }) else {
                        *previous = ids;
                        continue;
                    };
                    if !access.lock().unwrap().active {
                        break;
                    }
                    let subscription: Value = serde_json::from_str(&sub)?;
                    if !valid(&subscription) {
                        continue;
                    }
                    let body = if c["kind"] == "done" {
                        "任务已完成"
                    } else {
                        "有任务需要你处理"
                    };
                    let payload = json!({"subscription":subscription,"notification":{"title":"Stars","body":body,"id":c["id"]}});
                    let mut cmd = std::process::Command::new(&node);
                    cmd.env_clear()
                        .env("HOME", std::env::home_dir().context("无用户目录")?);
                    for k in ["USERPROFILE", "SystemRoot"] {
                        if let Some(v) = std::env::var_os(k) {
                            cmd.env(k, v);
                        }
                    }
                    let mut child = cmd
                        .arg(&worker)
                        .arg("--deliver")
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .spawn()?;
                    let written = child
                        .stdin
                        .take()
                        .unwrap()
                        .write_all(payload.to_string().as_bytes());
                    let status = child.wait()?;
                    if status.code() == Some(10) {
                        db.0.execute(
                            "DELETE FROM web_push WHERE device=?1 AND subscription=?2",
                            params![device, sub],
                        )?;
                    } else if status.success() && written.is_ok() {
                        *previous = ids;
                    }
                }
                Ok(())
            })();
            thread::sleep(Duration::from_secs(if result.is_err() { 30 } else { 5 }));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_browser_push_services_are_accepted() {
        let mut s = json!({"endpoint":"https://web.push.apple.com/abc","keys":{"auth":"a".repeat(22),"p256dh":"a".repeat(87)}});
        assert!(valid(&s));
        for url in [
            "http://fcm.googleapis.com/token",
            "https://web.push.apple.com@localhost/test",
            "https://127.0.0.1/",
            "https://example.com",
            "https://web.push.apple.com.invalid/x",
        ] {
            s["endpoint"] = json!(url);
            assert!(!valid(&s));
        }
    }
}
