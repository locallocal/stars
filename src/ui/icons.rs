//! Embedded, monochrome paths for the GPUI glyph atlas. No UI-thread file lookups.
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;
pub struct Assets;
impl AssetSource for Assets {
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
    fn load(&self, name: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if name == "orbit.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/orbit.png"
            ))));
        }
        let d = match name {
            "logo" => {
                "M10 1Q11 11 20 12Q11 13 10 23Q9 13 0 12Q9 11 10 1Z M19 0Q19.6 4.4 24 5Q19.6 5.6 19 10Q18.4 5.6 14 5Q18.4 4.4 19 0Z"
            }
            "runs" => {
                "M6 5A2 2 0 1 1 2 5A2 2 0 1 1 6 5 M14 12A2 2 0 1 1 10 12A2 2 0 1 1 14 12 M22 5A2 2 0 1 1 18 5A2 2 0 1 1 22 5 M14 20A2 2 0 1 1 10 20A2 2 0 1 1 14 20 M6 6L10 11M18 6L14 11M12 14V18"
            }
            "hosts" => "M3 3H21V10H3Z M3 14H21V21H3Z M6 6.5H8M6 17.5H8",
            "phone" => "M7 2H17Q19 2 19 4V20Q19 22 17 22H7Q5 22 5 20V4Q5 2 7 2Z M10 18H14",
            "extensions" => "M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 17H21M17.5 14V21",
            "race" => "M5 22V3 M5 4C10 0 14 8 20 4V15C15 19 10 11 5 15Z",
            "bots" => "M4 8H20V20H4ZM12 8V4M10 4H14M1 12V16M23 12V16M9 12V15M15 12V15",
            "issues" => "M3 3H21V21H3Z M7 9L9 11L12 7M15 9H18 M7 16H17",
            "stack" => "M3 4H21V20H3ZM3 12H21",
            "max" => "M3 9V4H8 M16 4H21V9 M21 15V20H16 M8 20H3V15",
            "profile" => "M16 8A4 4 0 1 1 8 8A4 4 0 1 1 16 8M4 21V19C4 12 20 12 20 19V21",
            "chat" => "M3 4H21V17H10L5 21V17H3ZM7 9H16M7 13H13",
            "pair" => "M2 4H22V20H2ZM12 4V20M5 9L7 11L5 13M15 9H19M15 13H18",
            "split" => "M3 4H21V20H3ZM12 4V20",
            "review" => "M10 3A7 7 0 1 1 9.99 3M15 15L21 21M7 10L9 12L13 8",
            "handoff" => "M3 7H20M15 2L20 7L15 12M21 17H4M9 12L4 17L9 22",
            "browser" => "M2 4H22V20H2ZM2 9H22M5 6.5H6M9 6.5H10",
            "folder" => {
                "M2.5 6Q2.5 4 4.5 4H10L12.5 7H19.5Q21.5 7 21.5 9V18Q21.5 20 19.5 20H4.5Q2.5 20 2.5 18Z"
            }
            "files" => "M6 2H14L20 8V21H6Z M14 2V8H20M9 12H17M9 16H15",
            "code" => "M8 7L3 12L8 17M16 7L21 12L16 17M14 4L10 20",
            "branch" => {
                "M6 3V15 M6 15A3 3 0 1 1 5.99 15M18 3A3 3 0 1 1 17.99 3M6 15C6 10 18 16 18 9"
            }
            "plus" => "M12 4V20M4 12H20",
            "x" => "M6 6L18 18M18 6L6 18",
            "down" => "M6 9L12 15L18 9",
            "right" => "M9 6L15 12L9 18",
            "open" => "M5 19L19 5M7 5H19V17",
            "back" => "M20 12H4M10 6L4 12L10 18",
            "copy" => "M9 9H21V21H9ZM15 5V3H3V15H5",
            "check" => "M4 12L10 18L20 6",
            "search" => "M10 3A7 7 0 1 1 9.99 3M15 15L21 21",
            "sidebar" => "M3 4H21V20H3ZM9 4V20",
            "drawer" => "M3 4H21V20H3ZM15 4V20",
            "terminal" => "M4 5L11 12L4 19M13 19H21",
            "diff" => "M3 7H13M8 2V12M11 17H21",
            "reload" => "M21 10A9 9 0 1 0 19 18M21 4V10H15",
            "clock" => "M12 3A9 9 0 1 1 11.99 3M12 7V12L16 14",
            "activity" => "M2 12H7L10 4L14 20L17 12H22",
            "cpu" => {
                "M5 5H19V19H5ZM9 9H15V15H9ZM9 2V5M15 2V5M9 19V22M15 19V22M2 9H5M2 15H5M19 9H22M19 15H22"
            }
            "shield" => "M12 2L21 6C21 15 17 19 12 22C7 19 3 15 3 6ZM8 12L11 15L16 9",
            "info" => "M12 3A9 9 0 1 1 11.99 3M12 11V16M12 7V7.5",
            "grid" => "M4 4H10V10H4ZM14 4H20V10H14ZM4 14H10V20H4ZM14 14H20V20H14Z",
            "agy" => "M2 18Q8 2 12 4Q16 2 22 18Q12 4 2 18Z",
            "codex" => "M6 8L10 12L6 16M13 16H18M3 16C-1 11 4 8 5 8C9 -1 20 4 20 10Q25 15 19 19H7",
            "claude" => {
                "M12 2V22M2 12H22M5 5L19 19M5 19L19 5M3 8L21 16M3 16L21 8M8 3L16 21M16 3L8 21"
            }
            "kimi" => "M5 4V20M6 13L18 3M10 10L19 20M19 5L21 3",
            "grok" => {
                "M3 21L21 3M8 5A8.5 8.5 0 0 1 16 4M5 8A8.5 8.5 0 0 0 4 16M8 20A8.5 8.5 0 0 0 20 8"
            }
            "mcode" => "M3 14V10M7 5V19M11 9V15M15 6V18M19 4V20M22 10V14",
            "zcode" => "M4 5H20L4 19H20M9 12H15",
            "qoder" => "M12 3A9 9 0 1 1 11.99 3M13 13L21 21",
            "traecli" => "M3 6L12 2L21 6V17L12 22L3 17ZM3 6L12 11L21 6M12 11V22",
            "pi" => "M3 7H21M9 7L7 20M16 7V17Q16 21 20 19",
            "shell" => "M4 6L10 12L4 18M12 18H20",
            _ => return Ok(None),
        };
        let style = if name == "logo" {
            "fill='white'"
        } else {
            "fill='none' stroke='white' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round'"
        };
        Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24'><path {style} d='{d}'/></svg>").into_bytes())))
    }
}
