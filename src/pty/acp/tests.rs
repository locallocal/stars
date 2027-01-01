use super::*;
use crate::{
    pty::{Launcher, size},
    telemetry::Telemetry,
};
use std::{cell::RefCell, os::unix::fs::PermissionsExt, time::Duration};

fn keys(bytes: &[u8]) -> InputPacket {
    InputPacket {
        bytes: bytes.to_owned(),
        confirmation: None,
    }
}

fn frames(client: &Client<'_, Vec<u8>>) -> Vec<Value> {
    serde_json::Deserializer::from_slice(&client.writer)
        .into_iter::<Value>()
        .collect::<serde_json::Result<_>>()
        .unwrap()
}

#[test]
fn harness_uses_pipes_and_preserves_the_first_multiline_prompt() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?.join("workspace with spaces");
    std::fs::create_dir(&root)?;
    let bin = root.join("fake dsh");
    std::fs::write(
        &bin,
        r#"#!/bin/sh
set -eu
[ "$#" = 2 ] && [ "$1" = --profile ] && [ "$2" = acp ] || exit 2
[ ! -t 0 ] && [ ! -t 1 ] || exit 3
IFS= read -r init
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
IFS= read -r session
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1","configOptions":[{"id":"model","currentValue":"test-model"}]}}'
IFS= read -r prompt
printf '%s\n' "$PWD" "$init" "$session" "$prompt" > exchange
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"usage_update","size":500,"used":125}}}'
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hi"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
"#,
    )?;
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700))?;
    let (tx, rx) = mpsc::channel();
    let pty = Pty::spawn(
        Launcher {
            bot: None,
            id: "dsh",
            configured: Some(&bin),
            args: &[],
        },
        &root,
        None,
        None,
        size((100, 20), Default::default()),
        move |e| {
            let _ = tx.send(e);
        },
    )?;
    let text = "第一行\n$(touch unexpected) & \"more\"";
    pty.deliver(vec![], text.into())?;
    let mut stats = Telemetry::terminal_only(&root);
    let mut ack = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(5))? {
            Event::Delivered(t) => {
                assert_eq!(t, text);
                ack = true;
            }
            Event::Record(row) => stats.record(&row),
            Event::Output(bytes) => stats.feed(&bytes),
            Event::Exit(0) => break,
            event => bail!("unexpected event {event:?}"),
        }
    }
    assert!(ack);
    let file = std::fs::read_to_string(root.join("exchange"))?;
    let mut lines = file.lines();
    assert_eq!(lines.next(), root.to_str());
    let exchange: Vec<Value> = lines
        .map(serde_json::from_str)
        .collect::<serde_json::Result<_>>()?;
    assert_eq!(exchange[0]["method"], "initialize");
    assert_eq!(exchange[1]["params"]["cwd"], root.to_str().unwrap());
    assert_eq!(exchange[2]["params"]["sessionId"], "s1");
    assert_eq!(exchange[2]["params"]["prompt"][0]["text"], text);
    assert!(!root.join("unexpected").exists());
    assert_eq!(stats.messages().last().unwrap().text, "Hi");
    assert_eq!(stats.snapshot().model, "test-model");
    assert_eq!(stats.snapshot().context_pct, Some(25.));
    assert_eq!(stats.snapshot().tokens, 0);
    Ok(())
}

#[test]
fn tool_and_prompt_failures_reach_the_transcript() -> Result<()> {
    let stats = RefCell::new(Telemetry::terminal_only(std::path::Path::new("/")));
    let emit = |event| {
        if let Event::Record(row) = event {
            stats.borrow_mut().record(&row);
        }
    };
    let mut client = Client::new(Vec::new(), &emit);
    client.session = Some("s".into());
    client.request = 2;
    client.input(keys(b"test\r"))?;
    client.update(&json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"test"}));
    client.update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"failed"}));
    client.response("/", json!({"id":3,"error":{"message":"unavailable"}}))?;
    let messages = stats.borrow().messages();
    assert_eq!(messages.len(), 3);
    assert!(messages[1].failed && messages[2].failed);
    Ok(())
}

#[test]
fn permission_requires_typed_one_shot_consent_and_does_not_accept_chat() -> Result<()> {
    let events = RefCell::new(Vec::new());
    let emit = |e| events.borrow_mut().push(e);
    let mut client = Client::new(Vec::new(), &emit);
    client.session = Some("s".into());
    client.request = 2;
    client.input(keys(b"first\r"))?;
    let permission = json!({"method":"session/request_permission","id":"req","params":{
        "sessionId":"s","toolCall":{"title":"Edit","rawInput":{"file":"a.rs"}},
        "options":[{"kind":"allow_always","optionId":"never"},{"kind":"allow_once","optionId":"once"}]}});
    client.response("/", permission.clone())?;
    client.input(InputPacket {
        bytes: vec![],
        confirmation: Some("/allow".into()),
    })?;
    assert_eq!(frames(&client).len(), 1);
    assert!(matches!(events.borrow().last(), Some(Event::Error(_))));
    client.input(keys(b"\x1b[200~/allow\x1b[201~\r"))?;
    assert_eq!(
        frames(&client)[1]["result"]["outcome"]["outcome"],
        "cancelled"
    );
    client.response("/", permission.clone())?;
    client.input(keys(b"/allow\r"))?;
    assert_eq!(frames(&client)[2]["result"]["outcome"]["optionId"], "once");
    client.response("/", permission)?;
    client.input(keys(b"\r"))?;
    assert_eq!(
        frames(&client)[3]["result"]["outcome"]["outcome"],
        "cancelled"
    );
    client.input(keys(b"\x03"))?;
    assert_eq!(frames(&client)[4]["method"], "session/cancel");
    client.response("/", json!({"id":3,"result":{"stopReason":"cancelled"}}))?;
    client.input(keys(b"\x1b[20"))?;
    client.input(keys(b"0~line 1\nline 2\x1b[201~\r"))?;
    let sent = &frames(&client)[5];
    assert_eq!(sent["id"], 4);
    assert_eq!(sent["params"]["prompt"][0]["text"], "line 1\nline 2");
    Ok(())
}

#[test]
fn ignores_unrelated_output_and_never_prints_protocol_frames_or_control_sequences() -> Result<()> {
    let events = RefCell::new(Vec::new());
    let emit = |e| events.borrow_mut().push(e);
    let mut client = Client::new(Vec::new(), &emit);
    client.session = Some("s".into());
    for (id, kind, text) in [
        ("other", "agent_message_chunk", "other session"),
        ("s", "agent_thought_chunk", "private"),
        ("s", "agent_message_chunk", "hello\x1b]52;bad\x07"),
    ] {
        client.response(
            "/",
            json!({"method":"session/update","params":{"sessionId":id,
            "update":{"sessionUpdate":kind,"content":{"type":"text","text":text}}}}),
        )?;
    }
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert!(
        matches!(&events[0], Event::Output(text) if text.starts_with(b"hello") && !text.contains(&27))
    );
    Ok(())
}

#[test]
fn only_advertised_mcp_transports_enter_the_harness_session() -> Result<()> {
    for http in [false, true] {
        let mut client = Client::new(Vec::new(), &|_| {});
        client.request = 1;
        client.servers = vec![
            json!({"name":"local","command":"build","args":[],"env":[]}),
            json!({"name":"docs","type":"http","url":"https://example.com","headers":[]}),
        ];
        client.response(
            "/",
            json!({"id":1,"result":{"protocolVersion":1,
            "agentCapabilities":{"mcpCapabilities":{"http":http}}}}),
        )?;
        let frame = &frames(&client)[0];
        let servers = frame["params"]["mcpServers"].as_array().unwrap();
        assert_eq!(servers.len(), if http { 2 } else { 1 });
        assert_eq!(servers[0]["name"], "local");
        assert!(client.servers.is_empty());
    }
    Ok(())
}
