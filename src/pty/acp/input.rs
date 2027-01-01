//! A small terminal line editor for ACP. Chat and scheduled prompts bypass
//! the editor and can never answer an interactive permission request.
use super::{Client, Event, InputPacket, Permission, Result, Value, Write, display, json};
use unicode_width::UnicodeWidthChar;

#[derive(Default)]
pub(super) struct Line {
    bytes: Vec<u8>,
    pasted: bool,
    paste: bool,
    escape: Vec<u8>,
    overflow: bool,
}

impl<W: Write> Client<'_, W> {
    pub(super) fn input(&mut self, packet: InputPacket) -> Result<()> {
        if let Some(text) = packet.confirmation {
            return self.prompt(text, true);
        }
        let mut echo = Vec::new();
        for byte in packet.bytes {
            let line = &mut self.input;
            if byte == 27 || !line.escape.is_empty() {
                line.escape.push(byte);
                if line.escape.len() >= 32
                    || (line.escape.len() == 2 && byte != b'[')
                    || (line.escape.len() > 2 && (0x40..=0x7e).contains(&byte))
                {
                    match line.escape.as_slice() {
                        b"\x1b[200~" => {
                            line.paste = true;
                            line.pasted = true;
                        }
                        b"\x1b[201~" => line.paste = false,
                        _ => {}
                    }
                    line.escape.clear();
                }
                continue;
            }
            match byte {
                3 => {
                    self.input = Line::default();
                    echo.clear();
                    self.output("^C\r\n");
                    if self.busy {
                        if self.permission.is_some() {
                            self.answer(false)?;
                        }
                        self.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.session}}))?;
                    } else {
                        self.output("> ");
                    }
                }
                8 | 127 if !line.paste => {
                    if let Some(c) = std::str::from_utf8(&line.bytes)
                        .ok()
                        .and_then(|s| s.chars().next_back())
                    {
                        line.bytes.truncate(line.bytes.len() - c.len_utf8());
                        for _ in 0..c.width().unwrap_or(1) {
                            echo.extend(b"\x08 \x08");
                        }
                    }
                }
                b'\r' | b'\n' if !line.paste => {
                    let line = std::mem::take(line);
                    echo.extend(b"\r\n");
                    (self.emit)(Event::Output(std::mem::take(&mut echo)));
                    let text = String::from_utf8_lossy(&line.bytes).into_owned();
                    if self.permission.is_some() {
                        self.answer(!line.pasted && !line.overflow && text.trim() == "/allow")?;
                    } else if line.overflow {
                        self.output("Input exceeds 128 KiB\r\n> ");
                    } else if text.trim().is_empty() {
                        if !self.busy {
                            self.output("> ");
                        }
                    } else {
                        self.prompt(text, false)?;
                    }
                }
                32..=126 | 128..=255 | b'\r' | b'\n' | b'\t' => {
                    if line.bytes.len() >= 128 * 1024 {
                        line.overflow = true;
                        continue;
                    }
                    if matches!(byte, b'\n' | b'\r') {
                        echo.extend(b"\r\n");
                        line.bytes.push(b'\n');
                    } else {
                        line.bytes.push(byte);
                        echo.push(byte);
                    }
                }
                _ => {}
            }
        }
        if !echo.is_empty() {
            (self.emit)(Event::Output(echo));
        }
        Ok(())
    }

    pub(super) fn prompt(&mut self, text: String, confirm: bool) -> Result<()> {
        if self.busy || self.pending.is_some() {
            if confirm {
                (self.emit)(Event::Error(
                    "DeepSeek Harness: wait for the current request to finish".into(),
                ));
            } else {
                self.output("DeepSeek Harness: busy\r\n");
            }
            return Ok(());
        }
        if self.session.is_none() {
            self.pending = Some((text, confirm));
            return Ok(());
        }
        self.request(
            "session/prompt",
            json!({"sessionId":self.session,
            "prompt":[{"type":"text","text":text}]}),
        )?;
        self.busy = true;
        self.output("\x1b]133;C\x07");
        if confirm {
            self.output(&format!("{}\r\n", display(&text)));
            (self.emit)(Event::Delivered(text.clone()));
        }
        self.record(json!({"type":"user_message","message":text}));
        Ok(())
    }

    pub(super) fn permission(&mut self, frame: &Value) -> Result<()> {
        let params = &frame["params"];
        let id = frame["id"].clone();
        let option = params["options"]
            .as_array()
            .and_then(|options| options.iter().find(|o| o["kind"] == "allow_once"))
            .and_then(|o| o["optionId"].as_str());
        let Some(allow_once) = option.filter(|_| self.permission.is_none()) else {
            return self.send(
                json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}}),
            );
        };
        let call = &params["toolCall"];
        let title = display(call["title"].as_str().unwrap_or("Tool"));
        let mut details = title;
        if let Some(input) = call.get("rawInput").filter(|v| !v.is_null()) {
            details.push_str("\r\n");
            details.push_str(&display(&input.to_string()));
        }
        self.input = Line::default();
        self.permission = Some(Permission {
            id,
            allow_once: allow_once.into(),
        });
        self.record(json!({"type":"exec_approval_request","message":details}));
        self.output(&format!(
            "\x1b]9;4;4\x07\r\n{details}\r\nDeepSeek Harness · /allow (once) · Enter (deny) > "
        ));
        Ok(())
    }

    fn answer(&mut self, allow: bool) -> Result<()> {
        let Some(permission) = self.permission.take() else {
            return Ok(());
        };
        let outcome = if allow {
            json!({"outcome":"selected","optionId":permission.allow_once})
        } else {
            json!({"outcome":"cancelled"})
        };
        self.send(json!({"jsonrpc":"2.0","id":permission.id,"result":{"outcome":outcome}}))?;
        self.record(json!({"type":"approval_response"}));
        self.output("\x1b]133;C\x07");
        Ok(())
    }
}
