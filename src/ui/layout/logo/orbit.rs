//! The new-session illustration. All coordinates are in the original artwork's
//! 400 × 144 view box, centred at the primary star.
use super::*;
use crate::ui::icons::{ORBIT_TILT, ORBIT_TRACKS};
use std::f32::consts::TAU;

const CYCLE: f32 = 6. * PERIOD;

#[derive(Clone, Copy)]
struct Satellite {
    track: usize,
    start: f32,
    radius: f32,
    night: u32,
    day: u32,
}

// Stagger the passes through the narrow ends of the ellipses.
const SATELLITES: [Satellite; 5] = [
    Satellite {
        track: 0,
        start: 0.667,
        radius: 2.1,
        night: 0x8099c6,
        day: 0x697fa9,
    },
    Satellite {
        track: 1,
        start: 2.029,
        radius: 3.,
        night: 0x72b8ed,
        day: 0x2982d7,
    },
    Satellite {
        track: 1,
        start: -0.718,
        radius: 3.5,
        night: 0x49d5ad,
        day: 0x0d9e86,
    },
    Satellite {
        track: 2,
        start: -2.134,
        radius: 2.4,
        night: 0xb995f4,
        day: 0x9961c9,
    },
    Satellite {
        track: 2,
        start: 0.98,
        radius: 3.5,
        night: 0xefa15b,
        day: 0xe77e29,
    },
];

impl Satellite {
    fn angle(self, phase: f32) -> f32 {
        self.start + TAU * phase * (self.track + 1) as f32
    }

    fn position(self, angle: f32) -> Point<f32> {
        let (_, a, b) = ORBIT_TRACKS[self.track];
        let (y, x) = angle.sin_cos();
        let (sin, cos) = ORBIT_TILT.to_radians().sin_cos();
        point(a * x * cos - b * y * sin, a * x * sin + b * y * cos)
    }
}

pub(super) fn paint(window: &mut Window, cx: &App, bounds: Bounds<Pixels>, seconds: f32) {
    if bounds.is_empty() || !bounds.intersects(&window.content_mask().bounds) {
        return;
    }
    let unit = (bounds.size.width / 400.).min(bounds.size.height / 144.);
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let mut scene = Scene {
            window,
            cx,
            center: bounds.center(),
            unit,
            day: themes::is_light(),
        };
        scene.draw(seconds.rem_euclid(CYCLE) / CYCLE);
    });
}

struct Scene<'a> {
    window: &'a mut Window,
    cx: &'a App,
    center: Point<Pixels>,
    unit: Pixels,
    day: bool,
}

impl Scene<'_> {
    fn ink(&self, night: u32, day: u32) -> Hsla {
        gpui::rgb(if self.day { day } else { night }).into()
    }

    fn at(&self, pos: Point<f32>) -> Point<Pixels> {
        self.center + pos.map(|v| self.unit * v)
    }

    fn dot(&mut self, pos: Point<f32>, radius: f32, color: Hsla) {
        let r = self.unit * radius;
        let bounds = Bounds::centered_at(self.at(pos), size(r * 2., r * 2.));
        self.window.paint_quad(fill(bounds, color).corner_radii(r));
    }

    fn mask(&mut self, name: &'static str, pos: Point<f32>, radius: f32, color: Hsla) {
        let side = self.unit * (radius * 2.);
        components::paint_mask(
            self.window,
            self.cx,
            name,
            Bounds::centered_at(self.at(pos), size(side, side)),
            size(px(48.), px(48.)),
            color,
        );
    }

    fn draw(&mut self, phase: f32) {
        self.dust(phase);
        let gold = self
            .ink(0xffab32, 0xd87e0c)
            .blend(Hsla::from(rgb(GOLD)).opacity(0.24));
        let blue = self
            .ink(0x7696d1, 0x4d79b8)
            .blend(Hsla::from(rgb(BLUE)).opacity(0.18));
        // Only the tint changes. GPUI reuses the same three rasterized masks
        // across both launchpad sizes and all frames.
        let tracks = [blue.opacity(0.28), blue.opacity(0.41), gold.opacity(0.37)];
        let bounds = Bounds::centered_at(self.center, size(self.unit * 400., self.unit * 144.));
        for ((name, _, _), ink) in ORBIT_TRACKS.into_iter().zip(tracks) {
            components::paint_mask(
                self.window,
                self.cx,
                name,
                bounds,
                size(px(400.), px(144.)),
                ink,
            );
        }

        let (breath, main, spark) = twinkle(phase * CYCLE + 0.93);
        let warmth = (0.6 + 0.17 * breath + 0.23 * main) * if self.day { 0.64 } else { 1. };
        self.mask(
            "sky-glow",
            Point::default(),
            73. + 6. * breath,
            gold.opacity(0.27 * warmth),
        );
        self.mask(
            "sky-glow",
            Point::default(),
            45. + 9. * main,
            gold.opacity(0.43 * warmth),
        );

        // Depth is measured before the tilt, so the far arc goes behind the star.
        let bodies = SATELLITES.map(|s| (s, s.angle(phase)));
        for (s, angle) in bodies {
            if angle.sin() < 0. {
                self.satellite(s, angle);
            }
        }
        self.stars(breath, main, spark, gold);
        for (s, angle) in bodies {
            if angle.sin() >= 0. {
                self.satellite(s, angle);
            }
        }
    }

    fn satellite(&mut self, s: Satellite, angle: f32) {
        let head = s.position(angle);
        let depth = (1. + angle.sin()) * 0.5;
        let ink = self.ink(s.night, s.day);
        let radius = s.radius * (0.92 + 0.16 * depth);
        let alpha = 0.76 + 0.24 * depth;
        // Sample the same curve backwards, independent of refresh rate.
        let tail = [0.44, 0.37, 0.31][s.track] * TAU * (s.track + 1) as f32 / CYCLE;
        for i in (1..=24).rev() {
            let u = i as f32 / 25.;
            let fade = (1. - u).powi(2) * alpha * if self.day { 0.49 } else { 0.7 };
            self.dot(
                s.position(angle - u * tail),
                1. - 0.5 * u,
                ink.opacity(fade),
            );
        }
        self.mask(
            "sky-glow",
            head,
            radius * 3.9,
            ink.opacity(alpha * if self.day { 0.36 } else { 0.55 }),
        );
        self.dot(head, radius + 1.3, ink.opacity(alpha * 0.12));
        self.dot(head, radius, ink.opacity(alpha));
        let shine = point(head.x - radius * 0.2, head.y - radius * 0.2);
        self.dot(
            shine,
            radius * 0.34,
            white().opacity(if self.day { 0.32 } else { 0.76 }),
        );
    }

    fn stars(&mut self, breath: f32, main: f32, spark: f32, gold: Hsla) {
        let scale = 0.956 + 0.044 * breath + 0.026 * main;
        let at = |x: f32, y: f32| self.at(point(x * scale, y * scale));
        let mut star = PathBuilder::fill();
        star.move_to(at(0., -45.));
        star.cubic_bezier_to(at(42., 0.), at(6., -10.), at(9., -6.));
        star.cubic_bezier_to(at(0., 45.), at(9., 6.), at(6., 10.));
        star.cubic_bezier_to(at(-42., 0.), at(-6., 10.), at(-9., 6.));
        star.cubic_bezier_to(at(0., -45.), at(-9., -6.), at(-6., -10.));
        star.close();
        if let Ok(path) = star.build() {
            let top = self.ink(0xfff6ce, 0xffe9a4);
            let bottom = self.ink(0xf48b07, 0xe97200).blend(gold.opacity(0.22));
            self.window.paint_path(
                path,
                linear_gradient(
                    147.,
                    linear_color_stop(top, 0.),
                    linear_color_stop(bottom, 1.),
                ),
            );
        }
        let light = (if self.day { 0.55 } else { 0.68 }) * main + 0.11 * breath;
        self.mask(
            "sky-glow",
            point(-2., -2.),
            39.,
            Hsla::from(gpui::rgb(0xfffbd6)).opacity(light),
        );
        let companion = point(29., -33.);
        self.mask(
            "sky-glow",
            companion,
            22. + spark * 6.,
            gold.opacity(spark * if self.day { 0.24 } else { 0.4 }),
        );
        let ink = self
            .ink(0xffdb8f, 0xe7880c)
            .blend(self.ink(0xfffbdd, 0xffb020).opacity(spark));
        self.mask(
            "sparkle",
            companion,
            12. * (0.8 + 0.1 * breath + 0.21 * spark),
            ink.opacity(0.8 + spark * 0.2),
        );
    }

    fn dust(&mut self, phase: f32) {
        const DUST: [(f32, f32, f32); 19] = [
            (-113., -18., 1.3),
            (-78., -51., 1.),
            (75., 44., 1.6),
            (-145., 52., 1.4),
            (159., -4., 1.1),
            (95., -55., 0.83),
            (-172., 0., 0.6),
            (131., 29., 0.82),
            (-34., 48., 0.58),
            (4., -59., 0.62),
            (-129., 9., 0.66),
            (-94., 34., 0.6),
            (-55., -26., 0.56),
            (113., 2., 0.5),
            (22., 54., 0.48),
            (170., -42., 0.48),
            (-129., -38., 0.5),
            (-86., 57., 0.62),
            (138., 15., 0.48),
        ];
        let ink = self
            .ink(0xa3b9e6, 0x7389af)
            .blend(Hsla::from(rgb(MUTED)).opacity(0.2));
        for (i, (x, y, radius)) in DUST.into_iter().enumerate() {
            let rate = (3 + (i * 7) % 5) as f32;
            let amount = 0.5 + 0.5 * (TAU * (phase * rate + i as f32 * 0.371)).sin();
            let pos = point(x, y);
            self.dot(
                pos,
                radius * (0.79 + 0.21 * amount),
                ink.opacity(0.35 + amount * 0.45),
            );
            if i < 5 && amount > 0.55 {
                let flash = amount.powi(7);
                self.mask("sky-glow", pos, 5.5 * radius, ink.opacity(0.19 * flash));
                self.mask(
                    "sparkle",
                    pos,
                    radius * (0.9 + 1.95 * flash),
                    self.ink(0xe5edff, 0x7292c3).opacity(flash),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CYCLE, INTERVAL, SATELLITES, TAU};

    #[test]
    fn satellites_wrap_at_their_own_periods_and_stay_separate() {
        for body in SATELLITES {
            let seconds = [19.2, 9.6, 6.4][body.track];
            assert!((body.angle(seconds / CYCLE) - body.start - TAU).abs() < 0.0001);
            let a = body.position(body.angle(0.));
            let b = body.position(body.angle(1.));
            assert!((a.x - b.x).hypot(a.y - b.y) < 0.001);
        }
        let frames = (CYCLE / INTERVAL.as_secs_f32()).round() as usize;
        for i in 0..frames {
            let phase = i as f32 / frames as f32;
            let positions = SATELLITES.map(|s| s.position(s.angle(phase)));
            for (index, p) in positions.iter().enumerate() {
                assert!(p.x.abs() < 170. && p.y.abs() < 60.);
                for other in &positions[..index] {
                    assert!((p.x - other.x).hypot(p.y - other.y) > 15.);
                }
            }
        }
    }
}
