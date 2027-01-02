//! Local event input for assistant automations. Only normalized summaries
//! reach the scheduler. There is no provider lookup or repository mutation.
use crate::{
    bots::{clean, schedule::TRIGGERS},
    engine::{Command as Cmd, Sender},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value as V;
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    thread,
    time::Duration,
};

fn credential(k: &str) -> Result<String> {
    let value = env::var(k).with_context(|| format!("尚未配置 {k}"))?;
    ensure!(
        !value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\')),
        "{k} 格式无效"
    );
    Ok(value)
}
pub fn start(tx: Sender) {
    if let (Ok(port), Ok(token)) = (
        env::var("STARS_WEBHOOK_PORT"),
        credential("STARS_WEBHOOK_TOKEN"),
    ) {
        thread::spawn(move || {
            if let Err(e) = listen(&port, &token, &tx) {
                let _ = tx.send(Cmd::Failed(format!("Webhook · {e}")));
            }
        });
    }
}

fn listen(port: &str, token: &str, tx: &Sender) -> Result<()> {
    use std::net::TcpListener;
    ensure!(token.len() >= 24, "STARS_WEBHOOK_TOKEN 至少需要 24 字符");
    let port = port.parse::<u16>()?;
    ensure!(port != 0, "需要指定 1 到 65535 的端口");
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    for mut s in listener.incoming().flatten() {
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.set_write_timeout(Some(Duration::from_secs(3)))?;
        let ok = parse_hook(&mut BufReader::new((&s).take(70000)), token).is_ok_and(|(k, text)| {
            tx.try_send(Cmd::Bots(crate::bots::Request::Trigger(k, text)))
                .is_ok()
        });
        let code = if ok {
            "202 Accepted"
        } else {
            "400 Bad Request"
        };
        let _ = write!(
            s,
            "HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    Ok(())
}
fn parse_hook(r: &mut impl BufRead, token: &str) -> Result<(String, String)> {
    let mut line = String::new();
    r.read_line(&mut line)?;
    let kind = line
        .strip_prefix("POST /")
        .and_then(|s| s.split_once(' '))
        .map(|p| p.0)
        .context("缺少事件名称")?
        .to_owned();
    ensure!(TRIGGERS.iter().any(|(key, _)| *key == kind), "无效事件");
    let (mut auth, mut n) = (false, None);
    loop {
        line.clear();
        ensure!(r.read_line(&mut line)? > 0, "请求不完整");
        if line == "\r\n" {
            break;
        }
        let (k, v) = line.split_once(':').context("无效请求")?;
        match k.to_ascii_lowercase().as_str() {
            "content-length" if n.is_none() => n = Some(v.trim().parse::<usize>()?),
            "authorization" => auth = v.trim().strip_prefix("Bearer ") == Some(token),
            "transfer-encoding" | "content-length" => bail!("无效请求"),
            _ => (),
        }
    }
    let n = n.context("缺少长度")?;
    ensure!(auth && (1..=65536).contains(&n), "未授权或请求过长");
    let mut raw = vec![0; n];
    r.read_exact(&mut raw)?;
    let v: V = serde_json::from_slice(&raw)?;
    let prefix = match kind.as_str() {
        "github.pr" | "github.ci" => v["repository"]["full_name"].as_str(),
        "linear.assigned" => v["data"]["identifier"].as_str(),
        "jira.assigned" => v["issue"]["key"].as_str(),
        _ => None,
    };
    let body = match kind.as_str() {
        "github.pr" if v["action"] == "opened" => &v["pull_request"]["title"],
        "github.ci" if v["check_run"]["conclusion"] == "failure" => &v["check_run"]["name"],
        "linear.assigned"
            if v["data"]["assigneeId"].is_string()
                && (v["action"] == "create" || v["updatedFrom"].get("assigneeId").is_some()) =>
        {
            &v["data"]["title"]
        }
        "jira.assigned"
            if v["issue"]["fields"]["assignee"].is_object()
                && (v["webhookEvent"] == "jira:issue_created"
                    || v["changelog"]["items"].as_array().is_some_and(|items| {
                        items.iter().any(|change| change["field"] == "assignee")
                    })) =>
        {
            &v["issue"]["fields"]["summary"]
        }
        _ if v.get("action").is_none()
            && v.get("webhookEvent").is_none()
            && v.get("check_run").is_none() =>
        {
            &v["summary"]
        }
        _ => bail!("不匹配的事件"),
    };
    let text = body.as_str().context("不匹配的事件")?;
    ensure!(!text.trim().is_empty(), "空事件");
    let summary = prefix.map_or_else(|| text.to_owned(), |p| format!("{p} · {text}"));
    Ok((kind, clean(&summary, 2048)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unauthorized_and_wrong_webhooks() {
        let test = |key: &str, body: &str| {
            parse_hook(&mut format!("POST /github.pr HTTP/1.1\r\nAuthorization: Bearer {key}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).as_bytes(),"allowed")
        };
        let b = r#"{"action":"opened","pull_request":{"title":"Beta"}}"#;
        assert!(test("wrong", b).is_err());
        assert!(test("allowed", "{}").is_err());
        assert_eq!(
            test("allowed", b).unwrap(),
            ("github.pr".into(), "Beta".into())
        );
    }
}
