use super::*;

impl Scene<'_> {
    pub(super) fn orbits(&mut self) {
        let colors = self.colors;
        let palette = [colors.blue, colors.gold, colors.aqua, colors.violet];
        self.wash(colors.blue, 0.09);
        let (w, h) = (self.w, self.h);
        for (i, ink) in palette.into_iter().enumerate() {
            let k = i as f32;
            let base = if self.preview {
                0.27 + k * 0.185
            } else {
                [0.05, 0.13, 0.65, 0.79][i]
            };
            let curve = |u: f32| {
                let dx = u - 0.42 - 0.06 * k;
                point(px(w * u), px(h * (base + (0.84 + k * 0.15) * dx * dx)))
            };
            let mut orbit = PathBuilder::stroke(px(if self.preview { 0.8 } else { 1. }));
            let origin = self.bounds.origin;
            orbit.move_to(origin + curve(0.));
            let control = curve(0.5) * 2. - (curve(0.) + curve(1.)) * 0.5;
            orbit.curve_to(origin + curve(1.), origin + control);
            if let Ok(path) = orbit.build() {
                self.window
                    .paint_path(path, ink.opacity(0.48 * self.opacity));
            }
            let count = if self.preview { 1 } else { 3 };
            for node in 0..count {
                let t = (self.time * (0.018 + k * 0.004)
                    + node as f32 / count as f32
                    + [0.19, 0.62, 0.34, 0.77][i])
                    .fract();
                let p = origin + curve(t);
                let fade = (t.min(1. - t) * 16.).min(1.);
                self.glow(p, 15., ink, fade * 0.72);
                self.disc(p, 3.1, ink, fade);
                self.disc(p, 1.6, colors.ice, fade);
            }
        }
    }

    pub(super) fn fireflies(&mut self) {
        let palette = [self.colors.lime, self.colors.aqua, self.colors.gold];
        self.wash(palette[0], 0.065);
        let count = self.count(21000., 90, 12);
        for i in 0..count {
            let depth = seed(i, 3);
            let phase = TAU * seed(i, 4) + self.time * (0.36 + 0.58 * depth);
            let pulse = 0.52 + 0.43 * (phase * 1.8).cos();
            let x = self.w * seed(i, 6) + (phase * 0.79).cos() * self.w.min(600.) * 0.045;
            let y = (self.h * seed(i, 7) - self.time * (2. + 6. * depth) + phase.sin() * 8.)
                .rem_euclid(self.h);
            let p = self.at(x, y);
            let ink = palette[i % 3];
            let fade = (y.min(self.h - y) / 12.).min(1.);
            self.glow(p, 9. + depth * 15., ink, fade * pulse * 0.59);
            self.glow(p, 3. + depth * 6., ink, fade * pulse);
            self.disc(p, 1. + depth, ink, fade * (0.56 + pulse * 0.44));
        }
    }

    pub(super) fn bokeh(&mut self) {
        let palette = [self.colors.violet, self.colors.blue, self.colors.aqua];
        self.wash(palette[0], 0.11);
        for i in 0..self.count(46000., 42, 10) {
            let phase = TAU * seed(i, 6) + self.time * (0.13 + 0.14 * seed(i, 8));
            let x = self.w * (seed(i, 1) + phase.sin() * 0.055);
            let y = self.h * (seed(i, 2) + (phase * 1.24).cos() * 0.08);
            let diameter =
                (0.18 + seed(i, 3) * 0.35) * self.h.min(if self.preview { 120. } else { 510. });
            self.mask(
                "sky-bokeh",
                self.at(x, y),
                diameter,
                diameter,
                palette[i % 3],
                (0.2 + 0.09 * phase.cos()) * if self.preview { 1.6 } else { 1. },
            );
        }
    }

    pub(super) fn aurora(&mut self) {
        let palette = [self.colors.aqua, self.colors.blue, self.colors.violet];
        self.wash(palette[1], 0.085);
        for (i, ink) in palette.into_iter().enumerate() {
            let phase = i as f32 * 1.9 + self.time * 0.23;
            let x = self.w * (0.48 + 0.15 * phase.sin());
            let y = self.h * (0.32 + 0.16 * i as f32 + 0.085 * (phase * 0.74).cos());
            let height = self.h * (0.93 + 0.25 * phase.cos());
            self.mask(
                "sky-ribbon",
                self.at(x, y),
                self.w * 1.5,
                height,
                ink,
                if self.preview { 0.82 } else { 0.44 },
            );
        }
    }
}
