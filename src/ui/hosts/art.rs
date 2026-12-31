//! Host glyphs and the connection illustration are tinted at paint time.
use super::*;
use crate::extensions::themes::{NAV_ACCENT, NAV_ICON};

pub(super) fn illustration() -> impl IntoElement {
    // GPUI caches each layer as an alpha mask, including the glow and dashes.
    let layer = |name: &'static str, color| {
        svg()
            .path(name)
            .absolute()
            .inset_0()
            .size_full()
            .text_color(rgb(color))
    };
    div()
        .relative()
        .flex_none()
        .w(px(320.))
        .h(px(60.))
        .child(layer("host-devices", NAV_ICON).opacity(0.8))
        .child(layer("host-link", NAV_ACCENT))
}

fn rack(color: u32, size: f32, add: bool) -> Div {
    let unit = size / 24.;
    let (badge, radius) = if add { ("plus", 6.) } else { ("sparkle", 5.) };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(icon("host-rack", color, size))
        .child(
            icon(badge, NAV_ACCENT, unit * radius * 2.)
                .absolute()
                .left(px(unit * (19. - radius)))
                .top(px(unit * (15. - radius))),
        )
}

pub(super) fn server_plus() -> impl IntoElement {
    rack(NAV_ACCENT, 44., true)
}

pub(super) fn kind_icon(kind: Kind, active: bool, size: f32) -> impl IntoElement {
    let color = if active {
        NAV_ACCENT
    } else {
        match kind {
            Kind::Ssh | Kind::Starsd => NAV_ICON,
            Kind::Docker => BLUE,
            Kind::Cloud => ink(kind),
        }
    };
    match kind {
        Kind::Ssh => icon("terminal", color, size).into_any_element(),
        Kind::Starsd => rack(color, size, false).into_any_element(),
        Kind::Docker => icon("docker", color, size).into_any_element(),
        Kind::Cloud => icon("cloud", color, size).into_any_element(),
    }
}
