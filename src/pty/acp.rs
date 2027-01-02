//! DeepSeek Harness ships a persistent ACP server, not an interactive TUI.
//! Keep JSON on private pipes. Only projected messages reach the virtual terminal.
mod input;
#[cfg(all(test, unix))]
mod tests;

use super::{Event, InputPacket, Pty, Transport};
use crate::redaction::redact;
use anyhow::{Context, Result, bail, ensure};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};

pub(super) enum Packet {
    Input(InputPacket),
    Response(Value),
    End(Result<()>),
}

const MAX_FRAME: u64 = 4 * 1024 * 1024;

fn read_frames(stdout: impl Read, tx: &SyncSender<Packet>) -> Result<()> {
    let mut reader = BufReader::new(stdout);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut reader)
            .take(MAX_FRAME + 1)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(());
        }
        ensure!(
            n as u64 <= MAX_FRAME,
            "DeepSeek Harness: oversized ACP frame"
        );
        if !buf.iter().all(u8::is_ascii_whitespace) {
            let value = serde_json::from_slice(&buf).context("Invalid ACP frame")?;
            if tx.send(Packet::Response(value)).is_err() {
                return Ok(());
            }
        }
    }
}

fn display(text: &str) -> String {
    let plain = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect::<String>();
    redact(&plain).replace('\n', "\r\n")
}

pub(super) fn piped(cmd: CommandBuilder) -> Result<Command> {
    let argv = cmd.get_argv();
    let mut process = Command::new(&argv[0]);
    process
        .args(&argv[1..])
        .env_clear()
        .envs(cmd.iter_full_env_as_str())
        .current_dir(cmd.get_cwd().context("Missing working directory")?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe. Match the PTY session boundary
        // so the existing process-tree guard can stop tools on tab close.
        unsafe {
            process.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(process)
}

pub(super) fn start(
    cmd: CommandBuilder,
    cwd: &str,
    servers: Vec<Value>,
    emit: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Pty> {
    let mut process = piped(cmd)?;
    let mut child = process.spawn().context("DeepSeek Harness ACP")?;
    let stdin = child.stdin.take().context("Missing ACP stdin")?;
    let stdout = child.stdout.take().context("Missing ACP stdout")?;
    let stderr = child.stderr.take().context("Missing ACP stderr")?;
    let (tx, rx) = mpsc::sync_channel(64);
    let exited = Arc::new(AtomicBool::new(false));
    let session = Pty {
        transport: Transport::Harness(tx.clone()),
        pid: child.id(),
        closing: false,
        exited: exited.clone(),
        container: None,
        #[cfg(windows)]
        killer: portable_pty::ChildKiller::clone_killer(&child),
    };
    let emit = Arc::new(emit);
    let diagnostics = emit.clone();
    thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut line = Vec::new();
        while let Ok(n) = (&mut reader).take(8192).read_until(b'\n', &mut line) {
            if n == 0 {
                break;
            }
            diagnostics(Event::Output(
                display(&String::from_utf8_lossy(&line)).into_bytes(),
            ));
            line.clear();
        }
    });
    thread::spawn(move || {
        let result = read_frames(stdout, &tx);
        let _ = tx.send(Packet::End(result));
    });
    let cwd = cwd.to_owned();
    thread::spawn(move || {
        let mut client = Client::new(stdin, &*emit);
        client.servers = servers;
        let result = client.run(&cwd, rx);
        drop(client);
        if let Err(err) = &result {
            let message = display(&format!("DeepSeek Harness: {err:#}"));
            emit(Event::Output(format!("\r\n{message}\r\n").into_bytes()));
            emit(Event::Error(message));
            let _ = child.kill();
        }
        let code = child
            .wait()
            .ok()
            .and_then(|status| status.code())
            .unwrap_or(1);
        exited.store(true, Ordering::Release);
        emit(Event::Exit(if result.is_err() { 1 } else { code as u32 }));
    });
    Ok(session)
}

struct Permission {
    id: Value,
    allow_once: String,
}

struct Client<'a, W> {
    writer: W,
    emit: &'a dyn Fn(Event),
    session: Option<String>,
    servers: Vec<Value>,
    request: u64,
    busy: bool,
    permission: Option<Permission>,
    input: input::Line,
    pending: Option<(String, bool)>,
}

impl<'a, W: Write> Client<'a, W> {
    fn new(writer: W, emit: &'a dyn Fn(Event)) -> Self {
        Self {
            writer,
            emit,
            session: None,
            servers: vec![],
            request: 0,
            busy: false,
            permission: None,
            input: Default::default(),
            pending: None,
        }
    }

    fn output(&self, text: &str) {
        (self.emit)(Event::Output(text.as_bytes().to_vec()));
    }

    fn record(&self, mut row: Value) {
        row["timestamp"] = json!(chrono::Utc::now().to_rfc3339());
        (self.emit)(Event::Record(row));
    }

    fn send(&mut self, frame: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&frame)?;
        bytes.push(b'\n');
        self.writer.write_all(&bytes)?;
        self.writer.flush()?;
        Ok(())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<()> {
        self.request += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.request,"method":method,"params":params}))
    }

    fn run(&mut self, cwd: &str, rx: mpsc::Receiver<Packet>) -> Result<()> {
        self.output("\x1b[?2004hDeepSeek Harness · ACP\r\n");
        self.request(
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{},
            "clientInfo":{"name":"Stars","version":env!("CARGO_PKG_VERSION")}}),
        )?;
        loop {
            let packet = if self.session.is_none() {
                rx.recv_timeout(std::time::Duration::from_secs(60))
                    .context("No ACP handshake from dsh --profile acp")?
            } else {
                rx.recv().context("ACP channel closed")?
            };
            match packet {
                Packet::Input(packet) => self.input(packet)?,
                Packet::Response(frame) => self.response(cwd, frame)?,
                Packet::End(result) => {
                    result?;
                    ensure!(
                        self.session.is_some() && !self.busy,
                        "ACP connection closed during request"
                    );
                    break;
                }
            }
        }
        Ok(())
    }

    fn response(&mut self, cwd: &str, frame: Value) -> Result<()> {
        if let Some(method) = frame["method"].as_str() {
            let params = &frame["params"];
            let current =
                self.session.is_some() && params["sessionId"].as_str() == self.session.as_deref();
            return match method {
                "session/update" if current => {
                    self.update(&params["update"]);
                    Ok(())
                }
                "session/request_permission" if current && self.busy => self.permission(&frame),
                _ if frame.get("id").is_some() => self
                    .send(json!({"jsonrpc":"2.0","id":frame["id"],
                    "error":{"code":-32601,"message":"Unsupported client request"}})),
                _ => Ok(()),
            };
        }
        if frame["id"] != self.request || (self.request > 2 && !self.busy) {
            return Ok(());
        }
        if let Some(error) = frame["error"].get("message").and_then(Value::as_str) {
            if self.session.is_none() {
                bail!("{}", display(error));
            }
            self.output(&format!("\r\n{}\r\n", display(error)));
            self.record(json!({"type":"agent_message","text":display(error),"is_error":true}));
        }
        let result = &frame["result"];
        match self.request {
            1 => {
                ensure!(result["protocolVersion"] == 1, "Unsupported ACP version");
                let mut servers = std::mem::take(&mut self.servers);
                if result["agentCapabilities"]["mcpCapabilities"]["http"] != true {
                    servers.retain(|s| s["type"] != "http");
                }
                self.request("session/new", json!({"cwd":cwd,"mcpServers":servers}))?;
            }
            2 => {
                let id = result["sessionId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Missing ACP sessionId")?;
                self.session = Some(id.into());
                self.config(&result["configOptions"]);
                self.output("\x1b]133;A\x07> ");
                if let Some((text, confirm)) = self.pending.take() {
                    self.prompt(text, confirm)?;
                }
            }
            _ => {
                self.busy = false;
                self.permission = None;
                self.record(json!({"type":"turn_complete"}));
                if let Some(reason) = result["stopReason"].as_str().filter(|s| *s != "end_turn") {
                    self.output(&format!("\r\n[{}]", display(reason)));
                }
                self.output("\r\n\x1b]133;A\x07> ");
            }
        }
        Ok(())
    }

    fn config(&self, options: &Value) {
        if let Some(options) = options.as_array() {
            for option in options {
                match option["id"].as_str() {
                    Some("model") => self.record(json!({"model":option["currentValue"]})),
                    Some("reasoning_effort") => {
                        self.record(json!({"effort":option["currentValue"]}))
                    }
                    _ => {}
                }
            }
        }
    }

    fn update(&self, update: &Value) {
        let id = &update["toolCallId"];
        match update["sessionUpdate"].as_str() {
            Some("config_option_update") => self.config(&update["configOptions"]),
            Some("usage_update") => {
                // Context occupancy is not a billable token count.
                if let (Some(used), Some(size)) = (update["used"].as_u64(), update["size"].as_u64())
                    && size > 0
                {
                    self.record(json!({"context_window":{"used_percentage":100. * used.min(size) as f64 / size as f64}}));
                }
            }
            Some("agent_message_chunk") if update["content"]["type"] == "text" => {
                if let Some(text) = update["content"]["text"].as_str() {
                    self.output(&display(text));
                    self.record(json!({"type":"agent_message_delta","delta":text}));
                }
            }
            Some("tool_call") => {
                let title = update["title"].as_str().unwrap_or("Tool");
                self.output(&format!("\r\n· {}\r\n", display(title)));
                self.record(json!({"type":"tool_call","name":title,"call_id":id,"arguments":{}}));
            }
            Some("tool_call_update")
                if matches!(update["status"].as_str(), Some("completed" | "failed")) =>
            {
                self.record(
                    json!({"type":"tool_result","call_id":id,"output":update["status"],
                    "is_error":update["status"] == "failed"}),
                );
            }
            _ => {}
        }
    }
}
