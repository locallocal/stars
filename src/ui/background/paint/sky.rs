use super::*;

impl Scene<'_> {
    pub(super) fn dots(&mut self) {
        let (w, h) = (self.w, self.h);
        // Keep the lattice bounded even on ultrawide/high-DPI displays.
        let step = if self.preview {
            11.
        } else {
            23_f32.max((w * h / 2700.).sqrt())
        };
        let r = px(if self.preview { 0.95 } else { 0.84 });
        let ink = self.colors.blue;
        let opacity = self.opacity;
        let origin = self.bounds.origin;
        let phase = self.time * 0.8;
        self.window.paint_layer(self.bounds, |win| {
            for row in 0..(h / step).ceil() as usize {
                let y = (row as f32 + 0.5) * step;
                for col in 0..(w / step).ceil() as usize {
                    let x = (col as f32 + 0.5) * step;
                    let wave = (phase - (x + y * 0.52) / (step * 3.2)).cos();
                    let alpha = (0.32 + 0.22 * wave) * opacity;
                    let rect =
                        Bounds::centered_at(origin + point(px(x), px(y)), size(r * 2., r * 2.));
                    win.paint_quad(fill(rect, ink.opacity(alpha)).corner_radii(r));
                }
            }
        });
    }

    pub(super) fn stars(&mut self, sparse: bool) {
        let colors = self.colors;
        self.wash(colors.blue, 0.07);
        let count = if sparse {
            self.count(7000., 310, 26)
        } else {
            self.count(2300., 820, 94)
        };
        for i in 0..count {
            let p = self.at(self.w * seed(i, 1), self.h * seed(i, 2));
            let depth = seed(i, 3);
            let pulse = (self.time * (0.65 + depth * 1.6) + TAU * seed(i, 4)).sin();
            let light = (0.62 + 0.36 * pulse) * (0.55 + depth * 0.45);
            let ink = match i % 11 {
                0 | 3 => colors.gold,
                1 | 4 | 5 => colors.blue,
                _ => colors.ice,
            };
            let twinkle = !sparse && i % if self.preview { 24 } else { 27 } == 0;
            if twinkle {
                let beam = (0.65 + 0.35 * pulse) * if self.preview { 5. } else { 6. };
                self.glow(p, beam * 2.6, ink, light * 0.58);
                self.mask("sparkle", p, beam * 1.8, beam * 2., ink, 0.4 + light * 0.6);
            }
            self.disc(p, 0.43 + 0.63 * depth, ink, light);
        }
    }

    pub(super) fn meteors(&mut self) {
        self.stars(true);
        for (i, (start_x, start_y, delay)) in
            [(0.73, 0.55, 0.53), (0.95, 0.16, 0.04), (0.42, 0.25, 0.31)]
                .into_iter()
                .enumerate()
        {
            let cycle = self.time / (7.3 + i as f32 * 1.7) + delay * 0.28;
            let t = cycle.fract() / 0.28;
            if t >= 1. {
                continue;
            }
            let variation = if cycle < 1. {
                0.
            } else {
                seed(cycle as usize, 8 + i as u32) - 0.5
            };
            let span = self.w.min(self.h * 1.7);
            let slope = 0.43 + 0.06 * i as f32;
            let travel = span * 0.55 * t;
            let x = (start_x + variation * 0.25) * self.w - travel;
            let y = (start_y + variation * 0.48) * self.h + travel * slope;
            let head = self.at(x, y);
            let alpha = (t * 5.).min(1.) * ((1. - t) * 4.).min(1.);
            let length = span * (if self.preview { 0.48 } else { 0.25 }) * (t * 4.).min(1.);
            let ink = if i == 0 {
                self.colors.blue
            } else {
                self.colors.gold
            };
            // A tapered triangle with a translucent, wider penumbra.
            for (width, opacity) in [(2.8, 0.13), (0.85, 0.95)] {
                let mut path = gpui::Path::new(self.at(x + length, y - length * slope));
                path.line_to(self.at(x, y - width));
                path.line_to(self.at(x, y + width));
                self.window.paint_path(
                    path,
                    linear_gradient(
                        67.,
                        linear_color_stop(ink.opacity(self.opacity * opacity * alpha), 0.),
                        linear_color_stop(ink.opacity(0.), 1.),
                    ),
                );
            }
            self.glow(head, 13., ink, alpha * 0.95);
            self.disc(head, 1.75, ink, alpha);
            self.disc(head, 1., self.colors.ice, alpha);
        }
    }

    pub(super) fn rain(&mut self) {
        self.wash(self.colors.blue, 0.22);
        let breath = 0.8 + 0.2 * (self.time * 0.65).sin();
        self.mask(
            "sky-glow",
            self.at(self.w * 0.65, 0.),
            self.w,
            self.h * 0.95,
            self.colors.violet,
            0.28 * breath,
        );
        self.mask(
            "sky-glow",
            self.at(self.w * 0.06, self.h * 0.89),
            self.w * 0.66,
            self.h * 0.82,
            self.colors.blue,
            0.16,
        );
        let count = self.count(7000., 288, 35);
        // One triangle batch per depth plane instead of a path per drop.
        for layer in 0..3 {
            let depth = layer as f32;
            let mut batch = gpui::Path::new(self.bounds.center());
            let uv = point(0., 1.);
            for i in (layer..count).step_by(3) {
                let length =
                    (0.5 + seed(i, 6)) * if self.preview { 18. } else { 48. + 15. * depth };
                let speed = 115. + depth * 65. + seed(i, 4) * 44.;
                let wrap = self.h + length;
                let y = (wrap * seed(i, 2) + speed * self.time) % wrap;
                let x = (self.w * seed(i, 1) - y * 0.27).rem_euclid(self.w + length * 0.27)
                    - length * 0.27;
                let dx = 0.5 + depth * 0.18;
                batch.push_triangle(
                    (
                        self.at(x - dx, y),
                        self.at(x + dx, y),
                        self.at(x + length * 0.27, y - length),
                    ),
                    (uv, uv, uv),
                );
            }
            self.window.paint_path(
                batch,
                self.colors
                    .ice
                    .opacity((0.17 + depth * 0.085) * self.opacity),
            );
        }
    }
}
