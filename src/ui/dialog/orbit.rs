//! Vector backdrop for the launcher. Coordinates are shared with its hit targets.
use super::*;
use crate::extensions::themes;

pub(super) const WIDTH: f32 = 656.;
pub(super) const HUB: (f32, f32) = (WIDTH / 2., 302.);
pub(super) const RADIUS: f32 = 57.5;
const HALO: f32 = 83.;
const HOVER_GLOW: f32 = 0.3;
pub(super) const NODES: [(f32, f32); AGENTS.len()] = [
    (286., 99.5),
    (213., 128.),
    (161., 171.5),
    (370., 99.5),
    (443., 128.),
    (496., 171.5),
    (129., 227.),
    (113., 291.),
    (527., 227.),
    (543., 291.),
    // The second arc is spaced evenly from left to right.
    (113., 291.),
    (180., 153.),
    (328., 97.),
    (476., 153.),
    (543., 291.),
];

pub(super) fn accent() -> Hsla {
    // Reserve the raw accent for glows. Imported themes may choose an accent
    // with too little contrast for a thin stroke over that same glow.
    let mut color = Hsla::from(rgb(themes::NAV_ACCENT));
    if !themes::is_light() {
        color.l += (1. - color.l) * 0.16;
        color.s = (color.s * 1.1).min(1.);
    }
    color
}

pub(super) fn orbit(
    arc: &'static [usize],
    selected: Option<usize>,
    hovered: bool,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let dial = Dial {
                origin: bounds.origin,
                unit: bounds.size.width / WIDTH,
                intensity: if themes::is_light() { 0.52 } else { 1. },
            };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                dial.header(window);
                dial.tracks(window, arc, selected);
                dial.hub(window, selected.is_some(), hovered);
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

struct Dial {
    origin: Point<Pixels>,
    unit: Pixels,
    intensity: f32,
}

fn draw(window: &mut Window, path: PathBuilder, color: impl Into<Background>) {
    if let Ok(shape) = path.build() {
        window.paint_path(shape, color);
    }
}

impl Dial {
    fn at(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        self.origin + point(self.unit * x, self.unit * y)
    }

    fn glow(&self, window: &mut Window, area: Bounds<Pixels>, blur: f32, alpha: f32) {
        window.paint_shadows(
            area,
            (area.size.height * 0.5).into(),
            &[BoxShadow {
                color: Hsla::from(rgb(GOLD)).opacity(alpha * self.intensity),
                offset: Point::default(),
                blur_radius: self.unit * blur,
                spread_radius: px(0.),
            }],
        );
    }

    fn header(&self, window: &mut Window) {
        let center = self.at((HUB.0, 0.));
        let band = Bounds::centered_at(center, size(self.unit * 226., self.unit * 28.));
        self.glow(window, band, 26., 0.32);
        for (x, angle) in [(16., 90.), (HUB.0, 270.)] {
            let line = Bounds::new(self.at((x, 0.)), size(self.unit * (HUB.0 - 16.), self.unit));
            let light = accent().opacity(self.intensity);
            window.paint_quad(fill(
                line,
                linear_gradient(
                    angle,
                    linear_color_stop(light.opacity(0.), 0.),
                    linear_color_stop(light, 1.),
                ),
            ));
        }
    }

    fn tracks(&self, window: &mut Window, arc: &[usize], selected: Option<usize>) {
        let ink = Hsla::from(rgb(MUTED));
        let mut spokes = PathBuilder::stroke(self.unit * 0.7);
        for &index in arc {
            let (x, y) = NODES[index];
            let (dx, dy) = (x - HUB.0, y - HUB.1);
            let fraction = HALO / dx.hypot(dy);
            spokes.move_to(self.at((HUB.0 + fraction * dx, HUB.1 + fraction * dy)));
            spokes.line_to(self.at((x, y)));
        }
        draw(window, spokes, ink.opacity(0.43));

        // Highlight the segment leading towards the crown on either side of the dial.
        let mut rail = PathBuilder::stroke(self.unit * 1.1);
        let mut active = PathBuilder::stroke(self.unit * 1.65);
        let radii = point(self.unit * 215., self.unit * 205.);
        for pair in arc.windows(2) {
            let lit = (Some(pair[0]) == selected && NODES[pair[0]].0 <= HUB.0)
                || (Some(pair[1]) == selected && NODES[pair[1]].0 >= HUB.0);
            let path = if lit { &mut active } else { &mut rail };
            path.move_to(self.at(NODES[pair[0]]));
            path.arc_to(radii, px(0.), false, true, self.at(NODES[pair[1]]));
        }
        draw(window, rail, ink.opacity(0.57));
        if selected.is_some() {
            draw(window, active, accent());
        }

        let mut ticks = PathBuilder::stroke(self.unit * 0.65);
        for i in -27..=27 {
            let (sin, cos) = (i as f32 * 3.8).to_radians().sin_cos();
            let mark = |r: f32| self.at((HUB.0 + sin * r, 311. - cos * r));
            ticks.move_to(mark(160.));
            ticks.line_to(mark(163.));
        }
        draw(window, ticks, ink.opacity(0.58));
        self.fading_arc(window, 311., 154., 0.25, 0.65, ink.opacity(0.42));
    }

    fn fading_arc(&self, window: &mut Window, y: f32, r: f32, sweep: f32, width: f32, color: Hsla) {
        let mut path = PathBuilder::stroke(self.unit * width);
        let (sin, cos) = sweep.sin_cos();
        path.move_to(self.at((HUB.0 - r * cos, y + r * sin)));
        path.arc_to(
            point(self.unit * r, self.unit * r),
            px(0.),
            true,
            true,
            self.at((HUB.0 + r * cos, y + r * sin)),
        );
        draw(
            window,
            path,
            linear_gradient(
                180.,
                linear_color_stop(color, 0.76),
                linear_color_stop(color.opacity(0.), 1.),
            ),
        );
    }

    fn hub(&self, window: &mut Window, enabled: bool, hovered: bool) {
        let disc = |radius: f32| {
            let d = self.unit * (radius * 2.);
            Bounds::centered_at(self.at(HUB), size(d, d))
        };
        let ink = if enabled {
            accent()
        } else {
            Hsla::from(rgb(MUTED)).opacity(0.7)
        };
        if enabled {
            self.glow(window, disc(73.), 26., 0.27);
            self.glow(window, disc(62.), 10., if hovered { 0.68 } else { 0.44 });
            self.glow(window, disc(59.), 3., 0.45);
        }
        self.fading_arc(window, HUB.1, HALO, 0.94, 1.65, ink);
        window.paint_quad(
            fill(disc(RADIUS + 1.), rgb(SURFACE))
                .corner_radii(self.unit * (RADIUS + 1.))
                .border_widths(self.unit * 2.2)
                .border_color(ink),
        );
        if enabled {
            self.glow(
                window,
                disc(23.),
                12.,
                if hovered { HOVER_GLOW } else { 0.19 },
            );
        }
        let mut stars = PathBuilder::fill();
        for (x, y, r) in [
            (HUB.0, HUB.1, 27.),
            (308.5, 283.5, 6.),
            (348., 280., 9.),
            (307.5, 321., 8.5),
            (346.5, 319., 5.5),
        ] {
            let at = |dx: f32, dy: f32| self.at((x + dx * r, y + dy * r));
            stars.move_to(at(0., -1.));
            stars.curve_to(at(1., 0.), at(0.1, -0.1));
            stars.curve_to(at(0., 1.), at(0.1, 0.1));
            stars.curve_to(at(-1., 0.), at(-0.1, 0.1));
            stars.curve_to(at(0., -1.), at(-0.1, -0.1));
            stars.close();
        }
        draw(window, stars, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::{GOLD, HOVER_GLOW, Hsla, Rgba, SURFACE, accent, rgb, themes};

    #[test]
    fn star_contrasts_with_the_brightest_part_of_its_halo() {
        let custom = [
            ("light", "#ffffff", "#111111", "#949494"),
            ("dark", "#000000", "#f8f8f8", "#5a5a5a"),
            ("bright accent", "#595959", "#ffffff", "#ffffff"),
        ]
        .map(|(name, bg, ink, accent)| {
            let colors = [bg, bg, bg, ink, accent].map(String::from);
            (name, themes::Palette::imported(&colors).unwrap())
        });
        for (name, palette) in themes::THEMES.into_iter().chain(custom) {
            themes::activate(palette);
            let halo = Hsla::from(rgb(GOLD)).opacity(HOVER_GLOW);
            let background = rgb(SURFACE).blend(halo.into());
            let star = u32::from(Rgba::from(accent())) >> 8;
            assert!(
                themes::contrast(star, u32::from(background) >> 8) >= 3.,
                "{name}"
            );
        }
        themes::activate(themes::THEMES[0].1);
    }
}
