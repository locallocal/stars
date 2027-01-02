//! Embedded product artwork and monochrome workspace glyphs. No UI-thread file lookups.
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

const PRIMARY: &str = "M10 1Q11 11 20 12Q11 13 10 23Q9 13 0 12Q9 11 10 1Z";
const COMPANION: &str = "M19 0Q19.6 4.4 24 5Q19.6 5.6 19 10Q18.4 5.6 14 5Q18.4 4.4 19 0Z";

// The atlas masks and the moving lights use the same 400 × 144 view box.
pub(super) const ORBIT_TILT: f32 = -12.;
pub(super) const ORBIT_TRACKS: [(&str, f32, f32); 3] = [
    ("orbit-outer", 162., 40.),
    ("orbit-middle", 112., 38.),
    ("orbit-inner", 77., 37.),
];

pub struct Assets;
impl AssetSource for Assets {
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
    fn load(&self, name: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(mask) = name.strip_prefix("sky-") {
            let bytes: &'static [u8] = match mask {
                "glow" => include_bytes!("../../assets/background/glow.svg"),
                "bokeh" => include_bytes!("../../assets/background/bokeh.svg"),
                "ribbon" => include_bytes!("../../assets/background/ribbon.svg"),
                _ => return Ok(None),
            };
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if name.starts_with("flags/") {
            return Ok(crate::languages::flag(name).map(Cow::Borrowed));
        }
        if name.starts_with("agents/") {
            return Ok(crate::agents::icons::by_path(name).map(|icon| Cow::Borrowed(icon.bytes)));
        }
        if let Some(&(_, x, y)) = ORBIT_TRACKS.iter().find(|t| t.0 == name) {
            let dash = if name == "orbit-outer" {
                "stroke-dasharray='2 5'"
            } else {
                ""
            };
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='144' viewBox='0 0 400 144'>\
                 <ellipse transform='translate(200 72) rotate({ORBIT_TILT})' rx='{x}' ry='{y}' \
                 fill='none' stroke='white' stroke-width='1.1' {dash}/></svg>"
            );
            return Ok(Some(Cow::Owned(svg.into_bytes())));
        }
        if name == "bot-orbit" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/bots/orbit.svg"
            ))));
        }
        if name == "host-devices" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/hosts/devices.svg"
            ))));
        }
        if name == "host-link" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/hosts/link.svg"
            ))));
        }
        let logo;
        let d = match name {
            "globe" => {
                "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M3 12H21M12 3C6 8 6 16 12 21C18 16 18 8 12 3"
            }
            "logo" => {
                logo = format!("{PRIMARY} {COMPANION}");
                &logo
            }
            "logo-primary" => PRIMARY,
            "logo-companion" => COMPANION,
            "settings" => {
                "M3 6H7M12 6H21M3 18H12M17 18H21M3 12H14M19 12H21M12 6A2.5 2.5 0 1 1 7 6A2.5 2.5 0 1 1 12 6M19 12A2.5 2.5 0 1 1 14 12A2.5 2.5 0 1 1 19 12M17 18A2.5 2.5 0 1 1 12 18A2.5 2.5 0 1 1 17 18"
            }
            "gear" => {
                "M10.5 1.5H13.5L13.9 4.3 16.2 5.3 18.4 3.6 20.4 5.6 18.7 7.8 19.7 10.1 22.5 10.5V13.5L19.7 13.9 18.7 16.2 20.4 18.4 18.4 20.4 16.2 18.7 13.9 19.7 13.5 22.5H10.5L10.1 19.7 7.8 18.7 5.6 20.4 3.6 18.4 5.3 16.2 4.3 13.9 1.5 13.5V10.5L4.3 10.1 5.3 7.8 3.6 5.6 5.6 3.6 7.8 5.3 10.1 4.3ZM8.5 12a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0Z"
            }
            "keyboard" => {
                "M2 5H22V19H2ZM6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15h8"
            }
            "bell" => "M5 10A7 7 0 1 1 19 10V14L21 17H3L5 14ZM10 20Q12 23 14 20",
            "sun" => {
                "M17 12A5 5 0 1 1 7 12A5 5 0 1 1 17 12M12 2V4M12 20V22M2 12H4M20 12H22M5 5L6.5 6.5M17.5 17.5L19 19M5 19L6.5 17.5M17.5 6.5L19 5"
            }
            "moon" => "M21 14A9 9 0 1 1 10 3A8 8 0 0 0 21 14Z",
            "auto" => {
                "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M12 3V21M14 4V20M16 5V19M18 6V18M20 9V15"
            }
            "reset" => "M3 5V11H9M3 11A9 9 0 1 1 5 18",
            "minus" => "M5 12H19",
            "workflow" => {
                "M6 5A2 2 0 1 1 2 5A2 2 0 1 1 6 5 M14 12A2 2 0 1 1 10 12A2 2 0 1 1 14 12 M22 5A2 2 0 1 1 18 5A2 2 0 1 1 22 5 M14 20A2 2 0 1 1 10 20A2 2 0 1 1 14 20 M6 6L10 11M18 6L14 11M12 14V18"
            }
            "hosts" => "M3 3H21V10H3Z M3 14H21V21H3Z M6 6.5H8M6 17.5H8",
            "host-rack" => {
                "M19.5 8V5.5Q19.5 4 18 4H3.5Q2 4 2 5.5V10Q2 11.5 3.5 11.5H15M3.5 11.5Q2 11.5 2 13V17.5Q2 19 3.5 19H13M5.5 7.8H5.7M8.5 7.8H8.7M5.5 15.3H5.7M8.5 15.3H8.7"
            }
            "sparkle" => "M12 0Q13.5 10.5 24 12Q13.5 13.5 12 24Q10.5 13.5 0 12Q10.5 10.5 12 0Z",
            "cloud" => "M6 19A5 5 0 0 1 5.6 9A6.5 6.5 0 0 1 18.4 9A5 5 0 0 1 18 19Z",
            "docker" => {
                "M.5 12H16Q17.5 12 18.7 11.2Q17.7 9 18.8 6.7Q20.9 7.5 21.2 9.6Q22.8 9.1 24 10.1Q23.2 12.5 20.2 12.6Q17.2 21 8.7 21Q.5 21 .5 12ZM2 9H4.5V11.4H2ZM5.1 9H7.6V11.4H5.1ZM8.2 9H10.7V11.4H8.2ZM11.3 9H13.8V11.4H11.3ZM14.4 9H16.9V11.4H14.4ZM5.1 6H7.6V8.4H5.1ZM8.2 6H10.7V8.4H8.2ZM11.3 6H13.8V8.4H11.3ZM11.3 3H13.8V5.4H11.3Z"
            }
            "phone" => "M7 2H17Q19 2 19 4V20Q19 22 17 22H7Q5 22 5 20V4Q5 2 7 2Z M10 18H14",
            "extensions" => "M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 17H21M17.5 14V21",
            "flag" => "M5 22V3 M5 4C10 0 14 8 20 4V15C15 19 10 11 5 15Z",
            "bots" => "M4 8H20V20H4ZM12 8V4M10 4H14M1 12V16M23 12V16M9 12V15M15 12V15",
            "checklist" => "M3 3H21V21H3Z M7 9L9 11L12 7M15 9H18 M7 16H17",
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
            "up" => "M6 15L12 9L18 15",
            "paperclip" => {
                "M21 11L12 20A6 6 0 0 1 3.5 11.5L13 2A4 4 0 0 1 18.6 7.6L9 17.2A2 2 0 0 1 6.2 14.4L15 5.6"
            }
            "right" => "M9 6L15 12L9 18",
            "open" => "M5 19L19 5M7 5H19V17",
            "back" => "M20 12H4M10 6L4 12L10 18",
            "copy" => "M9 9H21V21H9ZM15 5V3H3V15H5",
            "edit-file" => {
                "M4 16L16.5 3.5Q18 2 20.5 4.5Q22 6 20.5 7.5L8 20L3 21ZM14.5 5.5L18.5 9.5M13 21H21"
            }
            "save-file" => {
                "M4 3H16L21 8V20Q21 21 20 21H4Q3 21 3 20V4Q3 3 4 3ZM8 3V9H15V3M8 21V14H16V21"
            }
            "context" => "M12 18H9L4 22V18H3V4H21V11M7 9H16M7 13H11M18 14V22M14 18H22",
            "check-circle" => "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M8 12L11 15L16 9",
            "check" => "M4 12L10 18L20 6",
            "search" => "M10 3A7 7 0 1 1 9.99 3M15 15L21 21",
            "sidebar" => "M3 4H21V20H3ZM9 4V20",
            "ellipsis" => {
                "M5 12A.6 .6 0 1 1 4.99 12M12 12A.6 .6 0 1 1 11.99 12M19 12A.6 .6 0 1 1 18.99 12"
            }
            "drawer" => "M3 4H21V20H3ZM15 4V20",
            "terminal" => "M4 5L11 12L4 19M13 19H21",
            "diff" => "M3 7H13M8 2V12M11 17H21",
            "reload" => "M21 10A9 9 0 1 0 19 18M21 4V10H15",
            "clock" => "M12 3A9 9 0 1 1 11.99 3M12 7V12L16 14",
            "activity" => "M2 12H7L10 4L14 20L17 12H22",
            "memory" => {
                "M2 5H22V17H2ZM5 9H8V13H5ZM11 9H14V13H11ZM17 9H19V13H17ZM5 17V20M9 17V20M13 17V20M17 17V20"
            }
            "network" => "M7 3V20M3 16L7 20L11 16M17 21V4M13 8L17 4L21 8",
            "disk" => "M2 14L5 5H19L22 14V18Q22 20 20 20H4Q2 20 2 18ZM2 14H22M6 17H6.3M10 17H10.3",
            "cpu" => {
                "M5 5H19V19H5ZM9 9H15V15H9ZM9 2V5M15 2V5M9 19V22M15 19V22M2 9H5M2 15H5M19 9H22M19 15H22"
            }
            "shield" => "M12 2L21 6C21 15 17 19 12 22C7 19 3 15 3 6ZM8 12L11 15L16 9",
            "info" => "M12 3A9 9 0 1 1 11.99 3M12 11V16M12 7V7.5",
            "grid" => "M4 4H10V10H4ZM14 4H20V10H14ZM4 14H10V20H4ZM14 14H20V20H14Z",
            "shell" => "M4 6L10 12L4 18M12 18H20",
            _ => return Ok(None),
        };
        let style = if matches!(
            name,
            "logo" | "logo-primary" | "logo-companion" | "sparkle" | "docker"
        ) {
            "fill='white'"
        } else {
            "fill='none' stroke='white' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round'"
        };
        Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24'><path {style} d='{d}'/></svg>").into_bytes())))
    }
}

#[cfg(test)]
mod tests {
    use super::Assets;
    use crate::agents::icons::ICONS;
    use gpui::{AssetSource, Image, ImageFormat, TestAppContext};

    #[gpui::test]
    fn deck_artwork_renders_nonempty_tint_masks(cx: &mut TestAppContext) {
        let renderer = cx.update(|app| app.svg_renderer());
        for name in [
            "bot-orbit",
            "orbit-outer",
            "orbit-middle",
            "orbit-inner",
            "host-devices",
            "host-link",
            "host-rack",
            "network",
            "memory",
            "disk",
            "ellipsis",
            "sparkle",
            "logo-primary",
            "logo-companion",
            "logo",
            "cloud",
            "docker",
        ] {
            let bytes = Assets.load(name).unwrap().unwrap();
            let mask = Image::from_bytes(ImageFormat::Svg, bytes.into_owned())
                .to_image_data(renderer.clone())
                .unwrap();
            let pixels = mask.as_bytes(0).unwrap().as_chunks::<4>().0;
            assert!(pixels.iter().any(|p| p[3] > 128), "{name} rendered blank");
            assert!(pixels.iter().any(|p| p[3] == 0), "{name} lost transparency");
        }
    }

    #[gpui::test]
    fn language_flags_are_unique_embedded_colour_images(cx: &mut TestAppContext) {
        let renderer = cx.update(|app| app.svg_renderer());
        let mut paths = std::collections::HashSet::new();
        for lang in crate::languages::LANGUAGES {
            assert!(paths.insert(lang.flag));
            let bytes = Assets.load(lang.flag).unwrap().unwrap();
            let frame = Image::from_bytes(ImageFormat::Svg, bytes.into_owned())
                .to_image_data(renderer.clone())
                .unwrap();
            assert!(
                frame
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 128 && p[0] != p[2]),
                "{}",
                lang.flag
            );
        }
        assert!(Assets.load("flags/unknown.svg").unwrap().is_none());
    }

    #[gpui::test]
    fn embedded_agent_images_decode_in_gpui(cx: &mut TestAppContext) {
        let renderer = cx.update(|app| app.svg_renderer());
        for mark in ICONS {
            let bytes = Assets.load(mark.path).unwrap().unwrap();
            let format = if mark.path.ends_with(".svg") {
                ImageFormat::Svg
            } else {
                ImageFormat::Png
            };
            let image = Image::from_bytes(format, bytes.into_owned())
                .to_image_data(renderer.clone())
                .unwrap_or_else(|err| panic!("{}: {err}", mark.path));
            let pixels = image.as_bytes(0).unwrap();
            assert!(
                pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 128),
                "{} rendered blank",
                mark.path
            );
            assert!(
                Assets.load(mark.id).unwrap().is_none(),
                "{} still has a placeholder glyph",
                mark.id
            );
        }
        assert!(Assets.load("shell").unwrap().is_some());
    }
}
