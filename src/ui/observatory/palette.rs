//! Chart paints are resolved sRGB. Pass them straight to GPUI to avoid applying
//! the theme's light-mode transformation to an already resolved color.
use super::{BLUE, GOLD, GREEN, MAIN, MUTED, Metric, Rgba, SURFACE};
use crate::extensions::themes::{activity_ink, color, contrast, mix};

fn ink(token: u32) -> u32 {
    let requested = color(token);
    let resolved = activity_ink(requested);
    let main = color(MAIN);
    // Very high-contrast imports can make every navigation ink fall back
    // to the same foreground. Recheck against the chart surface alone.
    if resolved == main && requested != main {
        let surface = color(SURFACE);
        return (0..100)
            .step_by(5)
            .map(|amount| mix(requested, main, amount))
            .find(|&ink| contrast(ink, surface) >= 4.5)
            .unwrap_or(main);
    }
    resolved
}

pub(super) fn accent(token: u32) -> Rgba {
    gpui::rgb(ink(token))
}

pub(super) fn tint(token: u32, percent: u32) -> Rgba {
    gpui::rgb(mix(color(SURFACE), ink(token), percent.min(100)))
}

fn distance(a: u32, b: u32) -> u32 {
    a.to_be_bytes()
        .into_iter()
        .zip(b.to_be_bytes())
        .map(|(x, y)| u32::from(x.abs_diff(y)).pow(2))
        .sum()
}

// An imported accent may be identical to the theme's blue. Prefer blue but
// switch to green if it separates two series more clearly.
fn pair_colors() -> [u32; 2] {
    let accent = ink(GOLD);
    let blue = ink(BLUE);
    let green = ink(GREEN);
    let primary = if distance(blue, accent) >= 90 * 90 {
        blue
    } else if distance(green, accent) >= 60 * 60 {
        green
    } else {
        [blue, green, color(MAIN)]
            .into_iter()
            .max_by_key(|&c| distance(c, accent))
            .unwrap_or(blue)
    };
    [primary, accent]
}

pub(super) fn pair() -> [Rgba; 2] {
    pair_colors().map(gpui::rgb)
}

pub(super) fn tokens() -> [Rgba; 3] {
    let [cached, output] = pair_colors();
    let distinct = |c: &u32| {
        [cached, output]
            .into_iter()
            .all(|v| distance(*c, v) >= 55 * 55)
    };
    let input = [MUTED, GREEN, BLUE, MAIN]
        .into_iter()
        .map(ink)
        .find(distinct)
        .unwrap_or_else(|| color(MAIN));
    [input, output, cached].map(gpui::rgb)
}

#[derive(Clone, Copy)]
pub(super) struct Heat {
    pub(super) fill: Rgba,
    pub(super) mark: Rgba,
}

// Calculate the seven swatches once per grid, including symbol contrast for
// both low and high intensity cells and unusual user-imported palettes.
pub(super) fn heat(metric: Metric) -> [Heat; 7] {
    let surface = color(SURFACE);
    let peak = ink(match metric {
        Metric::Tokens => GOLD,
        Metric::Cost => GREEN,
        Metric::Sessions => BLUE,
    });
    let main = color(MAIN);
    [8, 23, 38, 53, 68, 84, 100].map(|amount| {
        let fill = mix(surface, peak, amount);
        let mark = if contrast(main, fill) >= 3. {
            main
        } else if contrast(surface, fill) >= 3. {
            surface
        } else if contrast(0, fill) >= 4.5 {
            0
        } else {
            0xffffff
        };
        Heat {
            fill: gpui::rgb(fill),
            mark: gpui::rgb(mark),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::themes::{Palette, THEMES, activate};

    #[test]
    fn chart_ink_and_cell_symbols_remain_visible_across_themes() {
        let cases = [
            ("same as blue", "#000000", "#ffffff", "#83a8ff"),
            ("light", "#ffffff", "#111111", "#949494"),
            ("bright accent", "#595959", "#ffffff", "#ffffff"),
        ]
        .map(|(name, bg, fg, accent)| {
            let colors = [bg, bg, bg, fg, accent].map(str::to_owned);
            (name, Palette::imported(&colors).unwrap())
        });
        let raw = |v: Rgba| u32::from(v) >> 8;
        for (name, theme) in THEMES.into_iter().chain(cases) {
            activate(theme);
            let surface = color(SURFACE);
            let series = tokens().map(raw);
            for (i, line) in series.into_iter().enumerate() {
                assert!(contrast(surface, line) >= 4.5, "{name}: {line:x}");
                assert!(!series[..i].contains(&line), "{name}: {series:x?}");
            }
            for metric in Metric::ALL {
                let ramp = heat(metric);
                assert!(
                    ramp.windows(2).all(|w| {
                        contrast(surface, raw(w[0].fill)) < contrast(surface, raw(w[1].fill))
                    }),
                    "{name} {metric:?}"
                );
                for cell in ramp {
                    assert!(contrast(raw(cell.fill), raw(cell.mark)) >= 3., "{name}");
                }
            }
        }
        activate(THEMES[0].1);
    }
}
