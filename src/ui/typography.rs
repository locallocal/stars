//! Shared desktop type scale. Values are logical pixels at the default body
//! size (Stars UI design §2.3). Terminal cells use their own measured grid.
use gpui::{Font, FontFeatures, FontWeight, Pixels, SharedString, Styled, font, px};
use std::{
    cell::RefCell,
    sync::{Arc, LazyLock},
};

pub(super) const DEFAULT_SIZE: u8 = 13;
pub(super) const MIN_SIZE: u8 = 11;
pub(super) const MAX_SIZE: u8 = 19;
pub(super) const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Page,
    Heading,
    Emphasis,
    Body,
    Hint,
    Caption,
    Badge,
    Code,
    Key,
    Number,
    Metric,
}

#[derive(Clone, Copy)]
enum Face {
    Interface,
    Fixed,
    Tabular,
}

struct Scale {
    body: u8,
    ui: SharedString,
    mono: SharedString,
}

// GPUI renders all Stars windows on the foreground thread. Resolve installed
// fonts when preferences change, never inside a row or a chart's render loop.
thread_local! {
    static ACTIVE: RefCell<Scale> = RefCell::new(Scale {
        body: DEFAULT_SIZE,
        ui: ".SystemUIFont".into(),
        mono: MONO.into(),
    });
}

pub(super) fn auto_ui(fonts: &[String]) -> &'static str {
    if fonts.iter().any(|s| s == "Inter") {
        "Inter"
    } else {
        ".SystemUIFont"
    }
}

pub(super) fn mono_family(fonts: &[String]) -> &'static str {
    [
        "JetBrains Mono",
        "JetBrainsMono Nerd Font Mono",
        "Maple Mono NF CN",
        "SF Mono",
        "Hack Nerd Font Mono",
        "MesloLGS NF",
    ]
    .into_iter()
    .find(|name| fonts.iter().any(|available| available == *name))
    .unwrap_or(MONO)
}

pub(super) fn activate(body: u8, requested: &str, fonts: &[String]) {
    let ui = if requested.is_empty() {
        auto_ui(fonts).into()
    } else {
        requested.to_owned().into()
    };
    ACTIVE.replace(Scale {
        body: body.clamp(MIN_SIZE, MAX_SIZE),
        ui,
        mono: mono_family(fonts).into(),
    });
}

impl Role {
    fn spec(self) -> (f32, f32, FontWeight, Face) {
        use Face::*;
        use FontWeight as Weight;
        match self {
            Self::Page => (20., 26., Weight::SEMIBOLD, Interface),
            Self::Heading => (15., 20., Weight::SEMIBOLD, Interface),
            Self::Emphasis => (13., 18., Weight::MEDIUM, Interface),
            Self::Body => (13., 18., Weight::NORMAL, Interface),
            Self::Hint => (12., 16., Weight::NORMAL, Interface),
            Self::Caption => (11., 15., Weight::NORMAL, Interface),
            Self::Badge => (11., 15., Weight::MEDIUM, Interface),
            Self::Code => (12.5, 19., Weight::NORMAL, Fixed),
            Self::Key => (11., 15., Weight::MEDIUM, Fixed),
            Self::Number => (12., 16., Weight::MEDIUM, Tabular),
            Self::Metric => (24., 30., Weight::SEMIBOLD, Tabular),
        }
    }

    fn metrics(self, body: u8) -> (Pixels, Pixels) {
        let (base, line, _, _) = self.spec();
        let delta = f32::from(body) - f32::from(DEFAULT_SIZE);
        // Keep the small labels readable at the low end of the size control.
        let size = (base + delta).max(if base == 11. { 10. } else { 10.5 });
        (px(size), px((line + (size - base) * 1.4).round()))
    }

    pub(super) fn size(self) -> Pixels {
        ACTIVE.with_borrow(|scale| self.metrics(scale.body).0)
    }

    pub(super) fn line_height(self) -> Pixels {
        ACTIVE.with_borrow(|scale| self.metrics(scale.body).1)
    }

    /// Reserve whole slots for changing fixed-width counters.
    pub(super) fn width_for(self, cells: usize) -> Pixels {
        px((f32::from(self.size()) * 0.64 * cells as f32).ceil())
    }

    /// Measure localized labels with the same font and cached layout as the rendered text.
    pub(super) fn text_width(self, text: &str, window: &gpui::Window) -> Pixels {
        let run = gpui::TextRun {
            len: text.len(),
            font: ACTIVE.with_borrow(|scale| self.font(scale)),
            color: gpui::rgb(0).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .layout_line(text, self.size(), &[run], None)
            .width
    }

    fn font(self, scale: &Scale) -> Font {
        static TABULAR: LazyLock<FontFeatures> =
            LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1), ("liga".into(), 0)])));
        let (_, _, weight, face) = self.spec();
        let mut face_font = match face {
            Face::Interface => font(scale.ui.clone()),
            Face::Fixed => font(scale.mono.clone()),
            Face::Tabular => Font {
                features: TABULAR.clone(),
                ..font(scale.mono.clone())
            },
        };
        face_font.weight = weight;
        face_font
    }
}

pub(super) trait Typography: Styled {
    fn typography(self, role: Role) -> Self {
        ACTIVE.with_borrow(|scale| {
            let (size, line) = role.metrics(scale.body);
            self.font(role.font(scale))
                .text_size(size)
                .line_height(line)
        })
    }
}
impl<T: Styled> Typography for T {}

#[cfg(test)]
mod tests {
    use super::{Role::*, *};

    #[test]
    fn design_metrics_and_user_size_stay_in_sync() {
        for (role, size, line) in [
            (Caption, 11., 15.),
            (Body, 13., 18.),
            (Heading, 15., 20.),
            (Page, 20., 26.),
            (Code, 12.5, 19.),
            (Number, 12., 16.),
            (Metric, 24., 30.),
        ] {
            assert_eq!(role.metrics(DEFAULT_SIZE), (px(size), px(line)));
        }
        for body in MIN_SIZE..=MAX_SIZE {
            let sizes = [Caption, Hint, Body, Heading, Page].map(|role| role.metrics(body));
            assert_eq!(sizes[2].0, px(f32::from(body)));
            assert!(
                sizes
                    .windows(2)
                    .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 <= pair[1].1)
            );
            assert!(sizes.iter().all(|(size, line)| *line >= *size + px(3.)));
            assert_eq!(Emphasis.metrics(body), Body.metrics(body));
        }
    }

    #[test]
    fn custom_ui_fonts_do_not_change_fixed_width_digits_or_code() {
        let fonts = vec!["Inter".into(), "JetBrains Mono".into(), "Custom".into()];
        activate(17, "Custom", &fonts);
        ACTIVE.with_borrow(|scale| {
            for role in [Page, Heading, Emphasis, Body, Hint, Caption, Badge] {
                assert_eq!(role.font(scale).family.as_ref(), "Custom");
            }
            for role in [Key, Code, Number, Metric] {
                assert_eq!(role.font(scale).family.as_ref(), "JetBrains Mono");
            }
            assert!(
                Number
                    .font(scale)
                    .features
                    .0
                    .iter()
                    .any(|(name, on)| name == "tnum" && *on == 1)
            );
        });
        assert_eq!(Body.size(), px(17.));
        assert_eq!(auto_ui(&fonts), "Inter");
        activate(DEFAULT_SIZE, "", &[]);
        assert_eq!(auto_ui(&[]), ".SystemUIFont");
        assert_eq!(mono_family(&[]), MONO);
    }
}
