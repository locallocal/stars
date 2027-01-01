//! Coordinates are logical pixels. Full-size and thumbnail scenes share the
//! same geometry, with separate budgets so previews still read at small sizes.
use super::{Kind, *};
use crate::extensions::themes::{color, is_light, mix};
use std::f32::consts::TAU;

mod lights;
mod noise;
mod sky;

pub(super) fn layer(kind: Kind, time: f32, intensity: f32, preview: bool) -> AnyElement {
    let paint: fn(&mut Scene<'_>) = match kind {
        Kind::Noise => return noise::layer(time, intensity, preview).into_any_element(),
        Kind::Dots => |s| s.dots(),
        Kind::Meteors => |s| s.meteors(),
        Kind::Stars => |s| s.stars(false),
        Kind::Rain => |s| s.rain(),
        Kind::Orbits => |s| s.orbits(),
        Kind::Fireflies => |s| s.fireflies(),
        Kind::Bokeh => |s| s.bokeh(),
        Kind::Aurora => |s| s.aurora(),
    };
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| draw(window, cx, bounds, paint, time, intensity, preview),
    )
    .size_full()
    .into_any_element()
}

fn draw(
    window: &mut Window,
    cx: &App,
    bounds: Bounds<Pixels>,
    paint: fn(&mut Scene<'_>),
    time: f32,
    intensity: f32,
    preview: bool,
) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w < 2. || h < 2. || !bounds.intersects(&window.content_mask().bounds) {
        return;
    }
    let colors = Colors::current();
    let opacity = intensity.clamp(0., 1.).sqrt()
        * if preview {
            1.
        } else if colors.light {
            0.68
        } else {
            0.88
        };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        paint(&mut Scene {
            window,
            cx,
            bounds,
            w,
            h,
            time,
            preview,
            colors,
            opacity,
        });
    });
}

struct Scene<'a> {
    window: &'a mut Window,
    cx: &'a App,
    bounds: Bounds<Pixels>,
    w: f32,
    h: f32,
    time: f32,
    preview: bool,
    colors: Colors,
    opacity: f32,
}

#[derive(Clone, Copy)]
struct Colors {
    light: bool,
    ice: Hsla,
    blue: Hsla,
    gold: Hsla,
    aqua: Hsla,
    violet: Hsla,
    lime: Hsla,
}

impl Colors {
    fn current() -> Self {
        // Mix in the palette rather than treating near-white particles as
        // visible on a day canvas. Imported themes use the same tokens.
        let light = is_light();
        let tint = |night, day, token, amount| {
            Hsla::from(gpui::rgb(mix(
                if light { day } else { night },
                color(token),
                amount,
            )))
        };
        Self {
            light,
            ice: tint(0xdceaff, 0x546daa, MAIN, 23),
            blue: tint(0x78aaff, 0x286bb2, BLUE, 26),
            gold: tint(0xffcf80, 0xb76c10, GOLD, 28),
            aqua: tint(0x30f5df, 0x18aa9b, GREEN, 22),
            violet: tint(0xad76ff, 0x865dd9, BLUE, 12),
            lime: tint(0xe4ff66, 0x729506, GREEN, 16),
        }
    }
}

impl Scene<'_> {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.bounds.origin + point(px(x), px(y))
    }

    fn count(&self, area: f32, max: usize, miniature: usize) -> usize {
        if self.preview {
            miniature
        } else {
            ((self.w * self.h / area).round() as usize).clamp(max / 8, max)
        }
    }

    fn disc(&mut self, center: Point<Pixels>, radius: f32, ink: Hsla, alpha: f32) {
        let r = px(radius);
        let bounds = Bounds::centered_at(center, size(r * 2., r * 2.));
        self.window
            .paint_quad(fill(bounds, ink.opacity(alpha * self.opacity)).corner_radii(r));
    }

    // Fixed raster sizes let GPUI reuse its monochrome atlas as the window
    // resizes and the lights change shape. Tint and scale are GPU operations.
    fn mask(
        &mut self,
        name: &'static str,
        center: Point<Pixels>,
        width: f32,
        height: f32,
        ink: Hsla,
        alpha: f32,
    ) {
        let (w, h) = if name == "sky-ribbon" {
            (256., 96.)
        } else {
            (48., 48.)
        };
        // GPUI culls sprites against the untransformed raster. Anchor it on
        // a visible, pixel-aligned point and order the layer by its final size.
        let target = Bounds::centered_at(center, size(px(width), px(height)));
        let visible = self.window.content_mask().bounds.intersect(&target);
        if visible.is_empty() {
            return;
        }
        let scale = self.window.scale_factor();
        let bounds = Bounds::centered_at(visible.center(), size(px(w), px(h)));
        let origin = bounds.origin.scale(scale).map(|p| p.round())
            + point(px(w * 0.5), px(h * 0.5)).scale(scale);
        let transform = TransformationMatrix::unit()
            .translate(center.scale(scale))
            .scale(size(width / w, height / h))
            .translate(Point::default() - origin);
        self.window.paint_layer(visible, |window| {
            let _ = window.paint_svg(
                bounds,
                name.into(),
                transform,
                ink.opacity(alpha * self.opacity),
                self.cx,
            );
        });
    }

    fn glow(&mut self, center: Point<Pixels>, radius: f32, ink: Hsla, alpha: f32) {
        self.mask("sky-glow", center, radius * 2., radius * 2., ink, alpha);
    }

    fn wash(&mut self, ink: Hsla, alpha: f32) {
        let fade = linear_gradient(
            180.,
            linear_color_stop(ink.opacity(alpha * self.opacity), 0.),
            linear_color_stop(ink.opacity(0.), 1.),
        );
        let radius = if self.preview { 9. } else { 0. };
        self.window
            .paint_quad(fill(self.bounds, fade).corner_radii(px(radius)));
    }
}

/// Stable per-particle fractions. Resizing and repainting never reseed a scene.
fn seed(index: usize, stream: u32) -> f32 {
    let mut x = (index as u32)
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(stream);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    ((x ^ (x >> 16)) >> 8) as f32 / 16_777_216.
}

#[cfg(test)]
mod tests {
    use super::{CANVAS, Colors, Rgba, color};
    use crate::extensions::themes;

    #[test]
    fn highlights_are_visible_on_built_in_and_imported_canvases() {
        let custom = themes::Palette::imported(
            &["#595959", "#595959", "#595959", "#ffffff", "#ffffff"].map(String::from),
        )
        .unwrap();
        for (name, palette) in themes::THEMES.into_iter().chain([("custom", custom)]) {
            themes::activate(palette);
            let colors = Colors::current();
            assert_eq!(colors.light, palette.light);
            let ice = u32::from(Rgba::from(colors.ice)) >> 8;
            assert!(themes::contrast(ice, color(CANVAS)) >= 3., "{name}");
        }
        themes::activate(themes::THEMES[0].1);
    }
}
