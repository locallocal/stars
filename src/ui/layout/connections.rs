//! The trunk starts under the project chevron. Each branch ends at the
//! corresponding session card, including the extra indent of a linked session.
use super::activity::{Activity, Motion, Signal};
use super::navigation::{INSET, SPACE};
use super::*;
use crate::extensions::themes;
use std::f32::consts::FRAC_PI_2;

const BEND: f32 = 11.;

pub(super) fn indent(depth: usize) -> Pixels {
    px(INSET + 24. + 9. * depth.min(3) as f32)
}

pub(super) fn row_height() -> Pixels {
    (Role::Body.line_height() + Role::Caption.line_height() + px(14.)).max(px(54.))
}

pub(super) fn tree(branches: Vec<(usize, Signal)>, motion: &Motion) -> impl IntoElement {
    let motion = motion.clone();
    let height = row_height();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let clip = window.content_mask().bounds;
            if !bounds.intersects(&clip) {
                return;
            }
            let start = bounds.origin + point(px(INSET + 1.), px(0.));
            let last = bounds.bottom() - height * 0.5;
            let light = themes::is_light();
            let base = Hsla::from(rgb(MUTED)).opacity(if light { 0.57 } else { 0.43 });
            let trunk = Bounds::new(
                start - point(px(0.75), px(0.)),
                size(px(1.5), last - start.y - px(BEND)),
            );
            window.paint_quad(fill(trunk, base).corner_radii(px(0.75)));

            for (i, &(depth, signal)) in branches.iter().rev().enumerate() {
                let y = last - (height + px(SPACE)) * i as f32;
                if y + height * 0.5 < clip.top() || y - height * 0.5 > clip.bottom() {
                    continue;
                }
                let end = point(bounds.left() + indent(depth), y);
                let branch = Branch { start, end };
                let active = signal.state.active();
                let ink = if active || signal.state == Activity::Failed {
                    signal.ink.opacity(if light { 0.85 } else { 0.76 })
                } else {
                    base
                };
                branch.draw(window, ink);
                if active && let Some(t) = motion.time(window, true) {
                    branch.flow(window, signal.ink, signal.phase(t, true), light);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

struct Branch {
    start: Point<Pixels>,
    end: Point<Pixels>,
}

impl Branch {
    fn draw(&self, window: &mut Window, ink: Hsla) {
        let radius = px(BEND);
        let mut path = PathBuilder::stroke(px(1.6));
        path.move_to(point(self.start.x, self.end.y - radius));
        path.arc_to(
            point(radius, radius),
            px(0.),
            false,
            false,
            point(self.start.x + radius, self.end.y),
        );
        path.line_to(self.end);
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    }

    fn length(&self) -> f32 {
        let delta = self.end - self.start;
        f32::from(delta.x + delta.y) + BEND * (FRAC_PI_2 - 2.)
    }

    // Measure travel in pixels along the same quarter-circle used for paint.
    fn at(&self, distance: f32) -> Point<Pixels> {
        let vertical = f32::from(self.end.y - self.start.y) - BEND;
        let along = distance - vertical;
        if along < 0. {
            self.start + point(px(0.), px(distance))
        } else if along < BEND * FRAC_PI_2 {
            let (sin, cos) = (along / BEND).sin_cos();
            point(
                self.start.x + px(BEND * (1. - cos)),
                self.end.y - px(BEND * (1. - sin)),
            )
        } else {
            point(
                self.start.x + px(BEND + along - BEND * FRAC_PI_2),
                self.end.y,
            )
        }
    }

    fn flow(&self, window: &mut Window, ink: Hsla, phase: f32, light: bool) {
        let length = self.length();
        let distance = length * phase;
        let fade = (distance.min(length - distance) / 7.).min(1.);
        let head = self.at(distance);
        let dot =
            |center, radius| Bounds::centered_at(center, size(px(radius * 2.), px(radius * 2.)));
        // Overlapping small discs make a continuous taper, also around the elbow.
        for i in (1..=22).rev() {
            let behind = i as f32;
            if behind <= distance {
                let strength = 1. - behind / 23.;
                let radius = 0.75 + 0.65 * strength;
                window.paint_quad(
                    fill(
                        dot(self.at(distance - behind), radius),
                        ink.opacity(fade * strength * 0.82),
                    )
                    .corner_radii(px(radius)),
                );
            }
        }
        window.paint_shadows(
            dot(head, 3.),
            px(3.).into(),
            &[BoxShadow {
                color: ink.opacity(fade * if light { 0.32 } else { 0.9 }),
                offset: Point::default(),
                blur_radius: px(if light { 3. } else { 5. }),
                spread_radius: px(1.),
            }],
        );
        window.paint_quad(fill(dot(head, 2.9), ink.opacity(fade)).corner_radii(px(3.)));
        window.paint_quad(fill(dot(head, 1.8), white().opacity(fade)).corner_radii(px(2.)));
    }
}

#[cfg(test)]
mod tests {
    use super::{BEND, Branch, FRAC_PI_2, INSET, indent, point, px};

    #[test]
    fn travel_follows_the_trunk_and_elbow_to_each_card() {
        for depth in [0, 1, 3, 8] {
            let path = Branch {
                start: point(px(INSET + 1.), px(0.)),
                end: point(indent(depth), px(116.)),
            };
            assert_eq!(path.at(0.), path.start);
            let bend = 116. - BEND;
            assert_eq!(path.at(bend), point(path.start.x, px(bend)));
            let corner = path.at(bend + BEND * FRAC_PI_2);
            assert!((corner.x - path.start.x - px(BEND)).abs() < px(0.001));
            assert_eq!(corner.y, path.end.y);
            let end = path.at(path.length());
            assert!((end.x - path.end.x).abs() < px(0.001));
            assert_eq!(end.y, path.end.y);
        }
    }
}
