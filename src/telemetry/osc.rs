//! Incremental terminal status decoder. OSC sequences can span reads.
use crate::session::Metrics;
#[derive(Default)]
pub(super) struct Osc {
    escape: bool,
    inside: bool,
    data: Vec<u8>,
}

impl Osc {
    // Incremental OSC 133 (FinalTerm), 633 (VS Code) and 9;4 (progress).
    // Ignore titles, clipboard data, command strings and malformed sequences.
    pub(super) fn feed(&mut self, bytes: &[u8], metrics: &mut Metrics) {
        for &byte in bytes {
            let escape = std::mem::replace(&mut self.escape, byte == 0x1b);
            if escape && byte == b']' {
                self.inside = true;
                self.data.clear();
            } else if self.inside && (byte == 7 || (escape && byte == b'\\')) {
                self.inside = false;
                self.dispatch(metrics);
                self.data.clear();
            } else if self.inside && (escape || self.data.len() >= 80) {
                self.inside = false;
                self.data.clear();
            } else if self.inside && !self.escape {
                self.data.push(byte);
            }
        }
    }

    fn dispatch(&self, m: &mut Metrics) {
        let Ok(osc) = std::str::from_utf8(&self.data) else {
            return;
        };
        let mut fields = osc.split(';');
        m.status = match (fields.next(), fields.next()) {
            (Some("133" | "633"), Some("A" | "B")) => "空闲",
            (Some("133" | "633"), Some("C")) => {
                m.exit_code = None;
                "执行中"
            }
            (Some("133" | "633"), Some("D")) => {
                m.exit_code = fields.next().and_then(|n| n.parse().ok());
                if m.exit_code.unwrap_or(0) == 0 {
                    "空闲"
                } else {
                    "命令失败"
                }
            }
            (Some("9"), Some("4")) => match fields.next() {
                Some("0") => "空闲",
                Some("1") => "执行中",
                Some("2") => "出错",
                Some("3") => "思考中",
                Some("4") => "等待输入",
                _ => return,
            },
            _ => return,
        }
        .into();
    }
}

#[cfg(test)]
mod tests {
    use super::super::Telemetry;
    use std::path::Path;
    #[test]
    fn recognizes_osc_across_reads_and_ignores_untrusted_titles() {
        let mut t = Telemetry::new("shell", Path::new("/"));
        for byte in b"\x1b]133;C\x07\x1b]0;token=secret\x07" {
            t.feed(&[*byte]);
        }
        assert_eq!(t.snapshot().status, "执行中");
        t.feed(b"\x1b]633;D;127\x1b");
        assert_eq!(t.snapshot().exit_code, None);
        t.feed(b"\\");
        assert_eq!(t.snapshot().exit_code, Some(127));
        t.feed(b"\x1b]9;4;4;0\x07");
        assert_eq!(t.snapshot().status, "等待输入");
        t.feed(b"\x1b]52;c;");
        t.feed(&[b'x'; 10_000]);
        t.feed(b"\x07\x1b]133;A\x07");
        assert_eq!(t.snapshot().status, "空闲");
        assert!(t.osc.data.is_empty());
    }
}
