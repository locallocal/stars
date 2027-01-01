//! Theme selection changes paint colors on the GPUI thread. The terminal
//! continues to own its original cell values, scrollback and process.
use anyhow::{Result, ensure};
use std::cell::Cell;

pub const CANVAS: u32 = 0x0b0d14;
pub const SIDE: u32 = 0x0e111b;
pub const CODE: u32 = 0x0d1018;
pub const SURFACE: u32 = 0x121622;
pub const RAISED: u32 = 0x181e2e;
pub const BORDER: u32 = 0x1e2436;
pub const LINE: u32 = 0x2d3650;
pub const MAIN: u32 = 0xeef2ff;
pub const SUB: u32 = 0x94a3b8;
pub const MUTED: u32 = 0x7d8ca6;
pub const GOLD: u32 = 0xf5a623;
pub const BLUE: u32 = 0x38bdf8;
pub const GREEN: u32 = 0x34d399;
pub const RED: u32 = 0xf87171;
// Derived tokens live outside the sRGB range so an imported color can never
// collide with them. The theme's original accent remains available as GOLD.
pub const NAV_ICON: u32 = 0x0100_0000;
pub const NAV_ACCENT: u32 = 0x0100_0001;
const TOKENS: [u32; 14] = [
    CANVAS, SIDE, CODE, SURFACE, RAISED, BORDER, LINE, MAIN, SUB, MUTED, GOLD, BLUE, GREEN, RED,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub light: bool,
    pub colors: [u32; 14],
}

const fn dark(layers: [u32; 7], ink: u32, accent: u32, orbit: u32) -> Palette {
    let [canvas, side, code, surface, raised, border, line] = layers;
    Palette {
        light: false,
        colors: [
            canvas, side, code, surface, raised, border, line, ink, 0xb2c0d2, 0x90a3bc, accent,
            orbit, 0x51dda4, 0xff8989,
        ],
    }
}
const fn light(layers: [u32; 7], ink: u32, accent: u32, orbit: u32) -> Palette {
    let [canvas, side, code, surface, raised, border, line] = layers;
    Palette {
        light: true,
        colors: [
            canvas, side, code, surface, raised, border, line, ink, 0x39485e, 0x526278, accent,
            orbit, 0x047453, 0xb9243a,
        ],
    }
}

pub const THEMES: [(&str, Palette); 16] = [
    (
        "Obsidian Starfield",
        Palette {
            light: false,
            colors: TOKENS,
        },
    ),
    (
        "Abyss",
        dark(
            [
                0x050910, 0x080f1c, 0x050b14, 0x0c1526, 0x111e33, 0x1c2d45, 0x2b4563,
            ],
            0xe5f4ff,
            0x78d6ff,
            0x83a8ff,
        ),
    ),
    (
        "Pine",
        dark(
            [
                0x0b1513, 0x0d1b18, 0x091310, 0x12241e, 0x1d302a, 0x263b33, 0x355546,
            ],
            0xebfff7,
            0x7de8bd,
            0x7dd3fc,
        ),
    ),
    (
        "Ember",
        dark(
            [
                0x170f0c, 0x1c130e, 0x130c09, 0x241a16, 0x30211b, 0x3e2e26, 0x553d30,
            ],
            0xfff4e7,
            0xffac70,
            0x85ceff,
        ),
    ),
    (
        "Iris",
        dark(
            [
                0x110f1c, 0x17122a, 0x100d1b, 0x211a30, 0x2a2140, 0x342b48, 0x504269,
            ],
            0xf6f1ff,
            0xc4a7ff,
            0x7ee7de,
        ),
    ),
    (
        "Garnet",
        dark(
            [
                0x180e16, 0x1e111a, 0x140d13, 0x251620, 0x321e2d, 0x3d2635, 0x5e3d51,
            ],
            0xfff1f7,
            0xff98bc,
            0x9dcaff,
        ),
    ),
    (
        "Graphite",
        dark(
            [
                0x151617, 0x18191a, 0x101112, 0x1e2022, 0x292b2e, 0x333639, 0x474b4f,
            ],
            0xf5f5f5,
            0xffda83,
            0xa1d8ff,
        ),
    ),
    (
        "Eclipse",
        dark(
            [
                0x000000, 0x050505, 0x000000, 0x090909, 0x161616, 0x313131, 0x545454,
            ],
            0xffffff,
            0xffee74,
            0x70edff,
        ),
    ),
    (
        "Daylight Observatory",
        Palette {
            light: true,
            colors: [
                0xf4f6fa, 0xeceff6, 0xf8fafc, 0xffffff, 0xffffff, 0xe2e8f0, 0xcbd5e1, 0x0f172a,
                0x475569, 0x64748b, 0xd97706, 0x0284c7, 0x059669, 0xdc2626,
            ],
        },
    ),
    (
        "Porcelain",
        light(
            [
                0xf5f8ff, 0xe9f0fc, 0xfafdff, 0xffffff, 0xffffff, 0xdde8f7, 0xb7cae4,
            ],
            0x112544,
            0x285aae,
            0x006d86,
        ),
    ),
    (
        "Mint",
        light(
            [
                0xf2faf6, 0xe7f5ee, 0xf7fdf9, 0xffffff, 0xfafffb, 0xd9eee3, 0xb5d2c3,
            ],
            0x102e28,
            0x00685b,
            0x235c9d,
        ),
    ),
    (
        "Linen",
        light(
            [
                0xfbf7f0, 0xf4ecdf, 0xfffcf5, 0xfffdf8, 0xffffff, 0xede1cd, 0xdac6a9,
            ],
            0x2f2418,
            0x965016,
            0x185b8b,
        ),
    ),
    (
        "Lilac",
        light(
            [
                0xf8f6fe, 0xefeafa, 0xfdfbff, 0xffffff, 0xfcfaff, 0xe5def6, 0xc9c1df,
            ],
            0x241835,
            0x7442aa,
            0x175aa0,
        ),
    ),
    (
        "Peony",
        light(
            [
                0xfff5f8, 0xfaebf1, 0xfffbfd, 0xffffff, 0xfffcfd, 0xf1dbe6, 0xdcc0cf,
            ],
            0x371628,
            0xa22f68,
            0x2364a0,
        ),
    ),
    (
        "Silver",
        light(
            [
                0xf3f5f5, 0xe9eded, 0xf9fafa, 0xffffff, 0xffffff, 0xdde2e3, 0xbac5c7,
            ],
            0x141c20,
            0x675117,
            0x16597e,
        ),
    ),
    (
        "Polar",
        light(
            [
                0xffffff, 0xf5f5f5, 0xffffff, 0xfefefe, 0xffffff, 0xdddddd, 0xa6a6a6,
            ],
            0x000000,
            0x764900,
            0x004ba3,
        ),
    ),
];

pub fn contrast(a: u32, b: u32) -> f64 {
    fn luminance(color: u32) -> f64 {
        let component = |shift: usize| {
            let s = ((color >> shift) & 255) as f64 / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * component(16) + 0.7152 * component(8) + 0.0722 * component(0)
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(crate) fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel =
        |s: usize| (((a >> s) & 255) * (100 - percent) + ((b >> s) & 255) * percent) / 100;
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

fn readable_ink(color: u32, ink: u32, backgrounds: &[u32]) -> u32 {
    (0..=100)
        .step_by(5)
        .map(|amount| mix(color, ink, amount))
        .find(|&fg| backgrounds.iter().all(|&bg| contrast(fg, bg) >= 4.5))
        .unwrap_or(ink)
}

const SYNTAX_TOKENS: [u32; 5] = [MUTED, GOLD, GREEN, BLUE, RED];

#[derive(Clone, Copy)]
pub struct SourceColors {
    inks: [u32; SYNTAX_TOKENS.len()],
    pub selection: u32,
    pub caret: u32,
}

impl SourceColors {
    pub fn ink(self, token: u32) -> u32 {
        SYNTAX_TOKENS
            .iter()
            .position(|&t| t == token)
            .map_or_else(|| color(token), |i| self.inks[i])
    }
}

#[derive(Clone, Copy)]
pub struct Navigation {
    icon: u32,
    accent: u32,
    pub hover: u32,
    pub pressed: u32,
    pub selected: u32,
    pub selected_hover: u32,
    pub selected_pressed: u32,
}

impl Palette {
    // Accent colors designed for large controls can be hard to read as
    // small source text. Resolve the five syntax inks once per theme.
    fn source(self) -> SourceColors {
        let code = self.resolve(CODE);
        let ink = self.resolve(MAIN);
        let amount = if self.light { 18 } else { 30 };
        let selection = (0..=amount)
            .rev()
            .map(|t| mix(code, self.resolve(BLUE), t))
            .find(|&bg| contrast(ink, bg) >= 4.5)
            .unwrap_or(code);
        let inks =
            SYNTAX_TOKENS.map(|token| readable_ink(self.resolve(token), ink, &[code, selection]));
        let caret = readable_ink(
            self.resolve(GOLD),
            ink,
            &[
                self.resolve(CANVAS),
                self.resolve(SIDE),
                self.resolve(SURFACE),
                self.resolve(RAISED),
                code,
                selection,
            ],
        );
        SourceColors {
            inks,
            selection,
            caret,
        }
    }

    // Compute the actual fills once per theme change. The same ink is used for
    // labels and icons, including while a selected item is hovered or pressed.
    fn navigation(self) -> Navigation {
        let [
            canvas,
            side,
            _,
            surface,
            raised,
            _,
            _,
            ink,
            _,
            _,
            accent,
            ..,
        ] = self.colors;
        // Scale the whole range together so hover and press stay distinct
        // even when a custom accent is as bright as its foreground.
        const MAX_TINT: u32 = 23;
        let limit = (0..=MAX_TINT)
            .take_while(|&amount| contrast(ink, mix(side, accent, amount)) >= 4.5)
            .last()
            .unwrap_or(0);
        let tint = |amount| mix(side, accent, amount * limit / MAX_TINT);
        let hover = tint(6);
        let pressed = tint(11);
        let selected = tint(15);
        let selected_hover = tint(19);
        let selected_pressed = tint(MAX_TINT);
        let backgrounds = [
            canvas,
            side,
            surface,
            raised,
            hover,
            pressed,
            selected,
            selected_hover,
            selected_pressed,
        ];
        let readable = |color| readable_ink(color, ink, &backgrounds);
        Navigation {
            icon: readable(mix(mix(side, ink, 70), accent, 16)),
            accent: readable(accent),
            hover,
            pressed,
            selected,
            selected_hover,
            selected_pressed,
        }
    }

    pub fn minimum(&self) -> f64 {
        self.colors[..5]
            .iter()
            .map(|&c| contrast(self.colors[7], c))
            .fold(21., f64::min)
    }
    /// Extensions specify canvas, card, code, foreground and accent in sRGB.
    /// Sibling layers are derived and checked, never read from executable code.
    pub fn imported(colors: &[String; 5]) -> Result<Self> {
        let mut values = [0; 5];
        for (to, s) in values.iter_mut().zip(colors) {
            ensure!(
                s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|x| x.is_ascii_hexdigit()),
                "颜色必须是 #RRGGBB"
            );
            *to = u32::from_str_radix(&s[1..], 16)?;
        }
        let [canvas, surface, code, ink, accent] = values;
        let bright = contrast(canvas, 0) > contrast(canvas, 0xffffff);
        ensure!(
            [canvas, code, surface]
                .iter()
                .all(|&c| (contrast(c, 0) > contrast(c, 0xffffff)) == bright),
            "背景色明暗不一致"
        );
        let mut palette = THEMES[if bright { 9 } else { 1 }].1;
        palette.colors[..8].copy_from_slice(&[
            canvas,
            mix(canvas, surface, 40),
            code,
            surface,
            surface,
            mix(canvas, ink, 14),
            mix(canvas, ink, 30),
            ink,
        ]);
        palette.colors[10] = accent;
        ensure!(palette.minimum() >= 7., "正文对比度需要达到 7:1");
        ensure!(
            contrast(accent, surface) >= 3. && contrast(accent, canvas) >= 3.,
            "强调色对比度不足"
        );
        Ok(palette)
    }

    fn resolve(self, color: u32) -> u32 {
        if let Some(i) = TOKENS.iter().position(|c| *c == color) {
            return self.colors[i];
        }
        if !self.light {
            return color;
        }
        // Secondary tinted surfaces, diff lines and agent badges retain hue.
        // Dark tints become pale on a light canvas, pale inks become dark.
        let [_, r, g, b] = color.to_be_bytes();
        let max = r.max(g).max(b);
        if max < 150 {
            mix(0xffffff, color, if max > 90 { 24 } else { 10 })
        } else {
            mix(color, 0, if max > 220 { 51 } else { 38 })
        }
    }
}

thread_local! {
    static CURRENT: Cell<Palette> = const { Cell::new(THEMES[0].1) };
    static SOURCE: Cell<SourceColors> = Cell::new(THEMES[0].1.source());
    static NAVIGATION: Cell<Navigation> = Cell::new(THEMES[0].1.navigation());
    static SYSTEM_LIGHT: Cell<bool> = const { Cell::new(false) };
    static ACTIVITY: std::cell::RefCell<std::collections::HashMap<u32, u32>> = Default::default();
}
pub fn set_system_light(light: bool) {
    SYSTEM_LIGHT.set(light);
}
pub fn system_light() -> bool {
    SYSTEM_LIGHT.get()
}
pub fn activate(palette: Palette) {
    if CURRENT.replace(palette) != palette {
        SOURCE.set(palette.source());
        NAVIGATION.set(palette.navigation());
        ACTIVITY.with_borrow_mut(|inks| inks.clear());
    }
}
// Resolve each agent or semantic color once per palette, outside the animation
// loop. Brand colors are raw sRGB and must not be reinterpreted as theme tokens.
pub(crate) fn activity_ink(accent: u32) -> u32 {
    ACTIVITY.with_borrow_mut(|inks| {
        *inks.entry(accent).or_insert_with(|| {
            let ink = color(MAIN);
            readable_ink(
                accent,
                ink,
                &[
                    color(SURFACE),
                    color(SIDE),
                    color(RAISED),
                    navigation().selected_pressed,
                    mix(color(RAISED), ink, 14),
                ],
            )
        })
    })
}
pub fn source() -> SourceColors {
    SOURCE.get()
}
pub fn navigation() -> Navigation {
    NAVIGATION.get()
}
pub fn is_light() -> bool {
    CURRENT.get().light
}
#[inline]
pub fn color(input: u32) -> u32 {
    match input {
        NAV_ICON => navigation().icon,
        NAV_ACCENT => navigation().accent,
        _ => CURRENT.get().resolve(input),
    }
}
pub fn terminal(fg: u32, bg: u32) -> u32 {
    if bg == CODE && fg == 0x161c2c && CURRENT.get().light {
        return fg;
    }
    if bg == CODE
        && matches!(
            fg,
            MAIN | RED
                | GREEN
                | GOLD
                | BLUE
                | 0x161c2c
                | 0x80aeff
                | 0xbb9af7
                | 0xc7d1e2
                | 0x737f96
                | 0xff9292
                | 0x6ee7b7
                | 0xfbbf24
                | 0x9fc7ff
                | 0xd8b4fe
                | 0x67e8f9
        )
    {
        color(fg)
    } else {
        fg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_and_source_text_stay_readable_across_themes_and_pointer_states() {
        let custom = [
            ("light", "#ffffff", "#111111", "#949494"),
            ("dark", "#000000", "#f8f8f8", "#5a5a5a"),
            ("bright accent", "#595959", "#ffffff", "#ffffff"),
        ]
        .map(|(name, bg, ink, accent)| {
            let colors = [bg, bg, bg, ink, accent].map(String::from);
            (name, Palette::imported(&colors).unwrap())
        });
        for (name, palette) in THEMES.into_iter().chain(custom) {
            activate(palette);
            let source = source();
            for bg in [CANVAS, SIDE, SURFACE, RAISED, CODE]
                .map(color)
                .into_iter()
                .chain([source.selection])
            {
                assert!(
                    contrast(source.caret, bg) >= 4.5,
                    "{name}: caret on {bg:06x}"
                );
            }
            for token in SYNTAX_TOKENS {
                for bg in [color(CODE), source.selection] {
                    assert!(
                        contrast(source.ink(token), bg) >= 4.5,
                        "{name}: {token:06x} on {bg:06x}"
                    );
                }
            }
            let nav = navigation();
            let states = [
                color(SIDE),
                nav.hover,
                nav.pressed,
                nav.selected,
                nav.selected_hover,
                nav.selected_pressed,
            ];
            assert!(states.windows(2).all(|pair| pair[0] != pair[1]), "{name}");
            for bg in states.into_iter().chain([color(SURFACE), color(RAISED)]) {
                for fg in [color(MAIN), color(NAV_ICON), color(NAV_ACCENT)] {
                    assert!(contrast(fg, bg) >= 4.5, "{name}: {fg:06x} on {bg:06x}");
                }
            }
            assert_eq!(color(GOLD), palette.resolve(GOLD));
        }
        activate(THEMES[0].1);
    }

    #[test]
    fn every_reading_surface_meets_aaa() {
        assert!((contrast(0xffffff, 0) - 21.).abs() < 1e-10);
        assert_eq!(THEMES.iter().filter(|(_, p)| p.light).count(), 8);
        for (name, palette) in THEMES {
            assert!(palette.minimum() >= 7., "{name}");
            activate(palette);
            for token in [CANVAS, SIDE, CODE, SURFACE, RAISED] {
                assert!(contrast(color(MAIN), color(token)) >= 7.);
            }
            assert_eq!(terminal(MAIN, CODE), color(MAIN));
            assert_eq!(terminal(0x56849f, CODE), 0x56849f);
        }
        activate(THEMES[0].1);
    }
}
