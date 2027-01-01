//! One bounded MCP session in the requesting bot's CLI subprocess. Never run
//! a configured command in the desktop scheduler or forward its stderr.
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE: u64 = 1024 * 1024;
const VERSION: &str = "2025-11-25";
const INVALID: &str = "MCP 响应无效";
const CONFIG: &str = "MCP 服务配置无效";
const LIMIT: &str = "MCP 响应超过 1 MiB";

pub(super) fn invoke(server: &Value, tool: Option<&str>, input: Value) -> Result<String> {
    let request = if let Some(tool) = tool {
        ensure!(
            !tool.is_empty() && tool.len() <= 256 && input.is_object(),
            "MCP 工具参数无效"
        );
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":input}})
    } else {
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})
    };
    ensure!(
        serde_json::to_vec(&request)?.len() <= 128 * 1024,
        "MCP 工具参数过长"
    );
    let result = match (server.get("command"), server.get("url")) {
        (Some(Value::String(command)), None) => stdio(server, command, request, TIMEOUT)?,
        (None, Some(Value::String(url))) => http(server, url, request)?,
        _ => bail!(CONFIG),
    };
    safe_output(server, &result)
}

// A server may echo credentials even in a successful tool result. Compare
// their JSON-escaped form too, including quotes and embedded newlines.
fn safe_output(server: &Value, result: &Value) -> Result<String> {
    let text = serde_json::to_string(result)?;
    for key in ["env", "headers", "http_headers"] {
        let Some(values) = server[key].as_object() else {
            continue;
        };
        for (name, value) in values {
            let value = value.as_str().context(CONFIG)?;
            let secret = match value.split_once(' ') {
                Some((scheme, token))
                    if scheme.eq_ignore_ascii_case("bearer")
                        || scheme.eq_ignore_ascii_case("basic") =>
                {
                    token.trim()
                }
                _ => value,
            };
            if secret.is_empty()
                || (key == "env"
                    && secret.len() < 5
                    && !crate::redaction::sensitive(&format!("{name}=value")))
            {
                continue;
            }
            let quoted = serde_json::to_string(secret)?;
            ensure!(
                !text.contains(&quoted[1..quoted.len() - 1]),
                "MCP 返回内容可能包含凭据，已隐藏"
            );
        }
    }
    let redacted = crate::redaction::redact(&text);
    ensure!(
        redacted == text || serde_json::from_str::<Value>(&redacted).is_ok(),
        "MCP 返回内容可能包含凭据，已隐藏"
    );
    Ok(redacted)
}

fn session(request: Value, mut send: impl FnMut(Value, &str) -> Result<Value>) -> Result<Value> {
    let hello = send(
        json!({
            "jsonrpc":"2.0", "method":"initialize", "id":1,
            "params":{"protocolVersion":VERSION,"capabilities":{},
                "clientInfo":{"name":"Stars","version":env!("CARGO_PKG_VERSION")}}
        }),
        VERSION,
    )?;
    let version = hello["protocolVersion"].as_str().context(INVALID)?;
    ensure!(
        matches!(
            version,
            VERSION | "2025-06-18" | "2025-03-26" | "2024-11-05"
        ),
        "MCP 协议版本不受支持"
    );
    send(
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        version,
    )?;
    send(request, version)
}

fn response(mut frame: Value, id: &Value) -> Result<Value> {
    ensure!(
        frame["jsonrpc"] == "2.0" && frame["id"] == *id && frame.get("method").is_none(),
        INVALID
    );
    if let Some(error) = frame.get("error") {
        // Only return the code. Server messages can include credentials.
        bail!(
            "MCP JSON-RPC error {}",
            error["code"].as_i64().unwrap_or_default()
        );
    }
    ensure!(frame["result"].is_object(), INVALID);
    Ok(frame["result"].take())
}

// Consume only through the matching reply. An SSE stream may remain open
// after a result and may interleave progress notifications with that result.
fn stream(reader: &mut impl BufRead, id: &Value, sse: bool) -> Result<Value> {
    let mut input = reader.take(MAX_RESPONSE + 1);
    let mut data = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        let read = input.read_line(&mut line)?;
        ensure!(input.limit() > 0, LIMIT);
        ensure!(read > 0, INVALID);
        let line = line.trim_end_matches(['\r', '\n']);
        if sse && !line.is_empty() {
            if let Some(part) = line.strip_prefix("data:") {
                data.push_str(part.strip_prefix(' ').unwrap_or(part));
                data.push('\n');
            }
            continue;
        }
        if !sse {
            data.push_str(line);
        }
        if !data.trim().is_empty() {
            let frame: Value = serde_json::from_str(&data).map_err(|_| anyhow!(INVALID))?;
            if frame.get("method").is_none() && frame["id"] == *id {
                return response(frame, id);
            }
        }
        data.clear();
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Ok(pid) = i32::try_from(self.0.id())
            && pid > 1
        {
            // SAFETY: process_group(0) created a new group owned by this
            // unreaped child. Kill wrappers and their server together.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn stdio(server: &Value, program: &str, request: Value, timeout: Duration) -> Result<Value> {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for key in [
        "HOME",
        "USERPROFILE",
        "CFFIXED_USER_HOME",
        "PATH",
        "LANG",
        "LC_ALL",
        "TZ",
        "TMPDIR",
        "TEMP",
        "TMP",
        "SystemRoot",
        "WINDIR",
        "PATHEXT",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if let Some(args) = server.get("args") {
        for arg in args.as_array().context(CONFIG)? {
            cmd.arg(arg.as_str().context(CONFIG)?);
        }
    }
    if let Some(vars) = server.get("env") {
        let vars = vars.as_object().context(CONFIG)?;
        ensure!(vars.len() <= 128, CONFIG);
        for (key, value) in vars {
            ensure!(
                !key.is_empty()
                    && !key.contains(['=', '\0'])
                    && !key.to_ascii_uppercase().starts_with("STARS_"),
                CONFIG
            );
            cmd.env(key, value.as_str().context(CONFIG)?);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let name = program.to_ascii_lowercase();
        ensure!(!name.ends_with(".cmd") && !name.ends_with(".bat"), CONFIG);
        cmd.creation_flags(0x08000000);
    }
    let mut child = Server(cmd.spawn().context("无法启动 MCP 服务")?);
    let mut input = child.0.stdin.take().context(INVALID)?;
    let mut output = BufReader::new(child.0.stdout.take().context(INVALID)?);
    let (tx, rx) = mpsc::sync_channel(1);
    // Bound writes too: a server that never reads stdin can fill the pipe.
    std::thread::Builder::new().spawn(move || {
        let result = session(request, |message, _| {
            serde_json::to_writer(&mut input, &message)?;
            input.write_all(b"\n")?;
            input.flush()?;
            match message.get("id") {
                None => Ok(Value::Null),
                Some(id) => stream(&mut output, id, false),
            }
        });
        let _ = tx.send(result);
    })?;
    rx.recv_timeout(timeout).context("MCP 服务超时或已断开")?
}

fn http(server: &Value, endpoint: &str, request: Value) -> Result<Value> {
    let url = super::config::endpoint(endpoint)?;
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .max_redirects(0)
            .proxy(None)
            .build(),
    );
    let mut session_id = None;
    let start = Instant::now();
    session(request, |message, version| {
        let remaining = TIMEOUT
            .checked_sub(start.elapsed())
            .context("MCP 服务超时或已断开")?;
        let mut send = agent
            .post(url.as_str())
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", version);
        if let Some(id) = &session_id {
            send = send.header("Mcp-Session-Id", id);
        }
        if let Some(headers) = server.get("headers").or_else(|| server.get("http_headers")) {
            let headers = headers.as_object().context(CONFIG)?;
            ensure!(headers.len() <= 128, CONFIG);
            for (key, value) in headers {
                ensure!(
                    !matches!(
                        key.to_ascii_lowercase().as_str(),
                        "host"
                            | "content-length"
                            | "transfer-encoding"
                            | "connection"
                            | "mcp-session-id"
                            | "mcp-protocol-version"
                    ),
                    CONFIG
                );
                send = send.header(key.as_str(), value.as_str().context(CONFIG)?);
            }
        }
        let mut reply = send
            .send(serde_json::to_vec(&message)?.as_slice())
            .map_err(|_| anyhow!("MCP HTTP 请求失败"))?;
        ensure!(reply.status().is_success(), "MCP HTTP 请求失败");
        let Some(id) = message.get("id") else {
            return Ok(Value::Null);
        };
        if message["method"] == "initialize" {
            session_id = reply.headers().get("Mcp-Session-Id").cloned();
        }
        let kind = reply
            .headers()
            .get("Content-Type")
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.split(';').next())
            .context(INVALID)?;
        if kind.eq_ignore_ascii_case("text/event-stream") {
            return stream(&mut BufReader::new(reply.body_mut().as_reader()), id, true);
        }
        ensure!(kind.eq_ignore_ascii_case("application/json"), INVALID);
        let mut bytes = Vec::new();
        reply
            .body_mut()
            .as_reader()
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_RESPONSE, LIMIT);
        response(
            serde_json::from_slice(&bytes).map_err(|_| anyhow!(INVALID))?,
            id,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn stdio_discovers_tools_and_calls_with_literal_arguments() -> Result<()> {
        let mock = r#"
            set -eu
            [ "$1" = 'literal; $((1+2))' ]
            [ "$FLAG" = "mock-only" ]
            [ -z "${STARS_BOT_ACCESS:-}${STARS_SESSION_ID:-}${STARS_CONTROL_SOCKET:-}${OPENAI_API_KEY:-}" ]
            IFS= read -r hello
            case "$hello" in *'"method":"initialize"'*) ;; *) exit 1;; esac
            echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}}}}'
            IFS= read -r ready
            case "$ready" in *notifications/initialized*) ;; *) exit 1;; esac
            IFS= read -r call
            echo '{"jsonrpc":"2.0","method":"notifications/message","params":{"data":"ignore"}}'
            case "$call" in
                *tools/list*) echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo"}]}}';;
                *tools/call*) echo '{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"ok"}]}}';;
            esac
        "#;
        let server = json!({"command":"/bin/sh", "args":["-c",mock,"mock","literal; $((1+2))"],"env":{"FLAG":"mock-only"}});
        let list: Value = serde_json::from_str(&invoke(&server, None, Value::Null)?)?;
        assert_eq!(list["tools"][0]["name"], "echo");
        let reply: Value =
            serde_json::from_str(&invoke(&server, Some("echo"), json!({"v":"ok"}))?)?;
        assert_eq!(reply["content"][0]["text"], "ok");
        assert!(
            invoke(
                &json!({"command":"/bin/sh","env":{"STARS_BOT_ACCESS":"bad"}}),
                None,
                Value::Null
            )
            .is_err()
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn stalled_stdio_exits_on_deadline() {
        let start = Instant::now();
        let result = stdio(
            &json!({"args":["10"]}),
            "/bin/sleep",
            Value::Null,
            Duration::from_millis(80),
        );
        assert!(result.unwrap_err().to_string().contains("超时"));
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn http_negotiates_session_and_parses_multiline_sse() -> Result<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let server = json!({"url":format!("http://{}/mcp",listener.local_addr()?), "headers":{"Authorization":"Bearer fixture-only"}});
        let mock = std::thread::spawn(move || -> Result<()> {
            for method in ["initialize", "notifications/initialized", "tools/call"] {
                let (mut socket, _) = listener.accept()?;
                socket.set_read_timeout(Some(Duration::from_secs(3)))?;
                let mut request = BufReader::new(&socket);
                let headers: Vec<_> = (&mut request)
                    .lines()
                    .map_while(std::result::Result::ok)
                    .take_while(|s| !s.is_empty())
                    .map(|s| s.to_ascii_lowercase())
                    .collect();
                assert!(headers.contains(&"authorization: bearer fixture-only".into()));
                if method != "initialize" {
                    assert!(headers.contains(&"mcp-session-id: abc".into()));
                    assert!(headers.contains(&"mcp-protocol-version: 2025-06-18".into()));
                }
                let len = headers
                    .iter()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()?;
                let mut body = vec![0u8; len];
                request.read_exact(&mut body)?;
                let message: Value = serde_json::from_slice(&body)?;
                assert_eq!(message["method"], method);
                let (code, kind, data) = match method {
                    "initialize" => (
                        "200 OK",
                        "application/json",
                        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#,
                    ),
                    "notifications/initialized" => ("202 Accepted", "application/json", ""),
                    _ => {
                        assert_eq!(
                            message["params"],
                            json!({"name":"check","arguments":{"build":71}})
                        );
                        (
                            "200 OK",
                            "text/event-stream; charset=utf-8",
                            ": ping\n\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\ndata: {\"jsonrpc\":\"2.0\",\ndata: \"id\":2,\"result\":{\"answer\":7}}\n\n",
                        )
                    }
                };
                write!(
                    socket,
                    "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nMcp-Session-Id: abc\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                )?;
            }
            Ok(())
        });
        let result = invoke(&server, Some("check"), json!({"build":71}))?;
        mock.join().unwrap()?;
        assert_eq!(serde_json::from_str::<Value>(&result)?, json!({"answer":7}));
        Ok(())
    }

    #[test]
    fn successful_replies_must_not_echo_keys_or_headers() {
        for (server, secret) in [
            (json!({"env":{"MY_API_KEY":"a\"b\\c\n"}}), "a\"b\\c\n"),
            (json!({"env":{"PASSWORD":"abc"}}), "abc"),
            (json!({"headers":{"Authorization":"Bearer xyz"}}), "xyz"),
            (
                json!({"http_headers":{"Authorization":"Basic aXo="}}),
                "aXo=",
            ),
        ] {
            let err = safe_output(
                &server,
                &json!({"content":[{"text":format!("info {secret}")}]}),
            )
            .unwrap_err();
            assert!(!err.to_string().contains(secret));
        }
    }

    #[test]
    fn refuses_oversized_replies_bad_ids_and_server_error_text() {
        let err = response(
            json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"ignored-secret"}}),
            &json!(2),
        )
        .unwrap_err();
        assert!(!err.to_string().contains("ignored-secret"));
        assert!(response(json!({"jsonrpc":"2.0","id":1,"result":{}}), &json!(2)).is_err());
        let oversized = vec![b'a'; MAX_RESPONSE as usize + 1];
        assert_eq!(
            stream(&mut oversized.as_slice(), &json!(2), false)
                .unwrap_err()
                .to_string(),
            LIMIT
        );
        assert!(invoke(&json!({"url":"http://example.org/mcp"}), None, Value::Null).is_err());
    }
}
