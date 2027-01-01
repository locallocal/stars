//! One grayscale tile shared by all windows, themes and preview swatches.
//! GPUI caches it in the sprite atlas by image ID, so a tick only changes
//! the sampling origin. No screen-sized buffers or per-pixel draw calls.
use super::*;
use image::{Frame, Rgba, RgbaImage};
use std::sync::LazyLock;

const SIDE_PX: u32 = 512;

static GRAIN: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
    let pixels = RgbaImage::from_fn(SIDE_PX, SIDE_PX, |x, y| {
        let gray = (seed((y * SIDE_PX + x) as usize, 37) * 256.) as u8;
        Rgba([gray, gray, gray, 255])
    });
    Arc::new(RenderImage::new([Frame::new(pixels)]))
});

fn opacity(intensity: f32, preview: bool) -> f32 {
    let limit = if is_light() { 0.08 } else { 0.11 };
    if preview {
        limit * 1.6
    } else {
        limit * intensity.clamp(0., 1.).sqrt()
    }
}

pub(super) fn layer(time: f32, intensity: f32, preview: bool) -> Div {
    let frame = (time / Kind::Noise.interval().as_secs_f32()) as usize;
    let texture = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if !bounds.intersects(&window.content_mask().bounds) {
                return;
            }
            if preview {
                let _ = window.paint_image(bounds, Corners::all(px(9.)), GRAIN.clone(), 0, false);
                return;
            }
            let scale = window.scale_factor();
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_layer(bounds, |window| {
                    for tile in tiles(bounds, scale, frame) {
                        if window
                            .paint_image(tile, Default::default(), GRAIN.clone(), 0, false)
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            });
        },
    );
    // GPUI applies element opacity to image sprites through the parent div.
    div()
        .size_full()
        .opacity(opacity(intensity, preview))
        .child(texture.size_full())
}

fn tiles(bounds: Bounds<Pixels>, scale: f32, frame: usize) -> impl Iterator<Item = Bounds<Pixels>> {
    // Keep exactly one texel per physical pixel. paint_image floors the
    // origin and ceils the extent, so bias both inward before dividing to
    // avoid seams from fractional display scaling.
    let origin = |v: Pixels| (f32::from(v) * scale).floor() as i32;
    let end = |v: Pixels| (f32::from(v) * scale).ceil() as i32;
    let logical = move |v: i32| px((v as f32 + 0.25) / scale);
    let side = px((SIDE_PX as f32 - 0.25) / scale);
    // Random jumps avoid a scrolling pattern. Stagger rows to break up
    // visible repetition in vertical columns.
    let offset = move |stream| (seed(frame, stream) * SIDE_PX as f32) as i32;
    let top = origin(bounds.top()) - offset(0);
    let left = origin(bounds.left());
    let right = end(bounds.right());
    (top..end(bounds.bottom()))
        .step_by(SIDE_PX as usize)
        .enumerate()
        .flat_map(move |(row, y)| {
            let x0 = left - offset(1 + row as u32);
            (x0..right)
                .step_by(SIDE_PX as usize)
                .map(move |x| Bounds::new(point(logical(x), logical(y)), size(side, side)))
        })
}

#[cfg(test)]
mod tests {
    use super::{GRAIN, SIDE_PX, opacity, tiles};
    use crate::extensions::themes::{self, CANVAS, MAIN, color, mix};
    use gpui::{Bounds, Pixels, point, px, size};

    #[test]
    fn grain_is_dense_and_monochrome() {
        let mut histogram = [0_u32; 16];
        for pixel in GRAIN.as_bytes(0).unwrap().as_chunks::<4>().0 {
            let v = pixel[0];
            assert_eq!(*pixel, [v, v, v, 255]);
            histogram[usize::from(v >> 4)] += 1;
        }
        let expected = SIDE_PX * SIDE_PX / 16;
        assert!(
            histogram
                .iter()
                .all(|&n| n.abs_diff(expected) < expected / 20)
        );
    }

    #[test]
    fn physical_tiles_cover_the_view_once_even_at_fractional_scales() {
        let view = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)));
        for scale in [1., 1.25, 1.5, 1.7, 2.] {
            let width = (1920. * scale) as i32;
            let height = (1080. * scale) as i32;
            let start = |v: Pixels| (f32::from(v) * scale).floor() as i32;
            let extent = |v: Pixels| (f32::from(v) * scale).ceil() as i32;
            let mut area = 0;
            let mut count = 0;
            for tile in tiles(view, scale, 17) {
                let (x, y) = (start(tile.left()), start(tile.top()));
                let w = extent(tile.size.width);
                let h = extent(tile.size.height);
                assert_eq!((w, h), (SIDE_PX as i32, SIDE_PX as i32));
                area += ((x + w).min(width) - x.max(0)) * ((y + h).min(height) - y.max(0));
                count += 1;
            }
            assert_eq!(area, width * height);
            assert!(count <= 54, "4K must fit in at most 9 × 6 sprites");
        }
    }

    #[test]
    fn sampling_changes_with_the_tick_and_stays_fixed_during_repaints() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(900.), px(600.)));
        let positions = |frame| {
            tiles(bounds, 2., frame)
                .map(|b| b.origin)
                .collect::<Vec<_>>()
        };
        let still = positions(0);
        assert_ne!(still, positions(1));
        assert_eq!(still, positions(0));
    }

    #[test]
    fn strongest_noise_keeps_body_text_readable_in_every_theme() {
        let custom = themes::Palette::imported(
            &["#595959", "#595959", "#595959", "#ffffff", "#ffffff"].map(String::from),
        )
        .unwrap();
        for (name, palette) in themes::THEMES.into_iter().chain([("custom", custom)]) {
            themes::activate(palette);
            let maximum = opacity(1., false);
            assert_eq!(opacity(0., false), 0.);
            assert!(0. < opacity(0.25, false) && opacity(0.25, false) < maximum);
            let worst = if palette.light { 0 } else { 0xffffff };
            let background = mix(color(CANVAS), worst, (100. * maximum).ceil() as u32);
            assert!(themes::contrast(background, color(MAIN)) >= 4.5, "{name}");
        }
        themes::activate(themes::THEMES[0].1);
    }
}
