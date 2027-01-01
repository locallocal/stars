//! The four plots share a single time cursor. Missing observations divide
//! the series into separate paths, including on wake from sleep.
use super::*;

pub(super) fn chart(
    timeline: &Timeline,
    kind: Channel,
    colors: [Rgba; 2],
    scale: f64,
    has_data: bool,
    cx: &Cx,
) -> Stateful<Div> {
    let height = px(88.) + Role::Number.line_height();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let area = bounds.clone();
    let range = timeline.clone();
    let painted = timeline.clone();
    let key = kind.info().0;
    div()
        .id(("monitor-plot", kind as usize))
        .debug_selector(move || format!("plot-{key}"))
        .w_full()
        .h(height)
        .flex()
        .flex_col()
        .relative()
        .flex_none()
        .on_mouse_move(cx.listener(move |w, e: &MouseMoveEvent, _, cx| {
            let b: Bounds<Pixels> = area.get();
            if b.size.width > px(6.) {
                let at =
                    range.nearest((e.position.x - b.left() - px(3.)) / (b.size.width - px(6.)));
                if w.obs.monitor.cursor != at {
                    w.obs.monitor.cursor = at;
                    cx.notify();
                }
            }
        }))
        .on_hover(cx.listener(|w, over: &bool, _, cx| {
            if !over && w.obs.monitor.cursor.take().is_some() {
                cx.notify();
            }
        }))
        .child(
            canvas(
                move |b, _, _| bounds.set(b),
                move |b, _, win, _| {
                    if !b.intersects(&win.content_mask().bounds)
                        || b.size.width < px(8.)
                        || b.size.height < px(10.)
                    {
                        return;
                    }
                    let plot = Bounds::new(
                        b.origin + point(px(3.), px(4.)),
                        b.size - size(px(6.), px(8.)),
                    );
                    for step in 0..=4 {
                        let y = plot.top() + plot.size.height * (step as f32 / 4.);
                        win.paint_quad(fill(
                            Bounds::new(point(plot.left(), y), size(plot.size.width, px(1.))),
                            Hsla::from(rgb(BORDER)).opacity(if step % 2 == 0 { 1. } else { 0.55 }),
                        ));
                    }
                    if let Some(at) = painted.selected.and_then(|i| painted.history[i].at) {
                        let x = plot.left() + plot.size.width * painted.fraction(at);
                        win.paint_quad(fill(
                            Bounds::new(point(x, b.top()), size(px(1.), b.size.height)),
                            rgb(MUTED),
                        ));
                    }
                    if !has_data {
                        return;
                    }
                    let mut points = Vec::with_capacity(painted.history.len() - painted.first);
                    let current = painted.selected.unwrap_or(painted.history.len() - 1);
                    for (idx, color) in
                        colors
                            .into_iter()
                            .enumerate()
                            .take(if kind.dual() { 2 } else { 1 })
                    {
                        let mut last = None;
                        let mut marker = None;
                        for (i, s) in painted.samples().enumerate() {
                            let Some((at, pair)) = s.at.zip(kind.values(s)) else {
                                last = None;
                                continue;
                            };
                            if last.is_none_or(|t| at.saturating_duration_since(t) > MAX_GAP)
                                && !points.is_empty()
                            {
                                segment(win, &points, plot.bottom(), color);
                                points.clear();
                            }
                            let v = if idx == 0 { pair.0 } else { pair.1 };
                            let p = point(
                                plot.left() + plot.size.width * painted.fraction(at),
                                plot.bottom() - plot.size.height * (v / scale).clamp(0., 1.) as f32,
                            );
                            points.push(p);
                            last = Some(at);
                            if i + painted.first == current {
                                marker = Some(p);
                            }
                        }
                        segment(win, &points, plot.bottom(), color);
                        points.clear();
                        if let Some(p) = marker {
                            disc(win, p, 3.2, rgb(SURFACE));
                            disc(win, p, 2.3, color);
                        }
                    }
                },
            )
            .w_full()
            .h(height)
            .flex_none(),
        )
        .when(!has_data, |d| {
            d.child(
                row().absolute().inset_0().justify_center().child(
                    label(
                        if timeline.history.len() < 2 {
                            "监控中"
                        } else {
                            "暂无数据"
                        },
                        MUTED,
                        Role::Caption,
                    )
                    .bg(rgb(SURFACE))
                    .px(px(6.)),
                ),
            )
        })
}

fn disc(win: &mut Window, at: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    let bounds = Bounds::new(at - point(r, r), size(r * 2., r * 2.));
    win.paint_quad(fill(bounds, color).corner_radii(r));
}

fn segment(win: &mut Window, points: &[Point<Pixels>], bottom: Pixels, ink: Rgba) {
    let (Some(&start), Some(&end)) = (points.first(), points.last()) else {
        return;
    };
    if points.len() == 1 {
        disc(win, start, 1.5, ink);
        return;
    }
    let mut line = PathBuilder::stroke(px(1.8));
    let mut area = PathBuilder::fill();
    line.move_to(start);
    area.move_to(point(start.x, bottom));
    area.line_to(start);
    for &p in &points[1..] {
        line.line_to(p);
        area.line_to(p);
    }
    area.line_to(point(end.x, bottom));
    area.close();
    if let Ok(path) = area.build() {
        let color = Hsla::from(ink);
        win.paint_path(
            path,
            linear_gradient(
                180.,
                linear_color_stop(color.opacity(0.19), 0.),
                linear_color_stop(color.opacity(0.025), 1.),
            ),
        );
    }
    if let Ok(path) = line.build() {
        win.paint_path(path, ink);
    }
}
