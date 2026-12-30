use super::*;

const STEP: f32 = 204.;
const STRIDE: f32 = 104.;
const HALF: f32 = 68.;
const TOP: f32 = 52.;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Point(f32, f32);
struct Layout {
    positioned: bool,
    centres: Vec<Point>,
    width: f32,
    height: f32,
}

// Keep author positions when fixed-size preview labels fit without overlap.
fn positioned(d: &Diagram) -> Option<Layout> {
    let mut centres = d
        .nodes
        .iter()
        .map(|(id, _)| d.positions.get(id).map(|&(x, y)| Point(x, y)))
        .collect::<Option<Vec<_>>>()?;
    let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
    for &Point(x, y) in &centres {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        left = left.min(x);
        top = top.min(y);
    }
    let (mut width, mut height) = (0f32, 0f32);
    for Point(x, y) in &mut centres {
        *x = *x - left + 92.;
        *y = *y - top + TOP;
        width = width.max(*x + 92.);
        height = height.max(*y + TOP + 20.);
    }
    if width > 8192.
        || height > 8192.
        || centres.iter().enumerate().any(|(i, a)| {
            centres[..i]
                .iter()
                .any(|b| (a.0 - b.0).abs() < 2. * HALF + 10. && (a.1 - b.1).abs() < 66.)
        })
    {
        return None;
    }
    Some(Layout {
        centres,
        width,
        height,
        positioned: true,
    })
}
fn boundary(a: Point, b: Point) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let scale = (dx.abs() / HALF).max(dy.abs() / 28.);
    Point(a.0 + dx / scale, a.1 + dy / scale)
}
// От нескольких истоков до первых достижимых узлов. Для отдельного цикла
// начинаем с первого элемента по порядку исходника, обход всегда конечен.
fn layout(d: &Diagram) -> Layout {
    let n = d.nodes.len();
    let mut levels = vec![None; n];
    let mut pending = std::collections::VecDeque::new();
    for (i, (id, _)) in d.nodes.iter().enumerate() {
        if !d.links.iter().any(|(_, b, _)| id == b) {
            pending.push_back((i, 0usize))
        }
    }
    loop {
        while let Some((i, level)) = pending.pop_front() {
            if levels[i].is_some() {
                continue;
            }
            levels[i] = Some(level);
            for (a, b, _) in &d.links {
                if *a == d.nodes[i].0
                    && let Some(j) = d.nodes.iter().position(|(id, _)| id == b)
                {
                    pending.push_back((j, level + 1))
                }
            }
        }
        let Some(i) = levels.iter().position(Option::is_none) else {
            break;
        };
        pending.push_back((i, 0))
    }
    let mut counts = vec![0; n.max(1)];
    for l in levels.iter().flatten() {
        counts[*l] += 1
    }
    let mut seen = vec![0; counts.len()];
    let rows = *counts.iter().max().unwrap_or(&1);
    let columns = levels.iter().flatten().max().copied().unwrap_or(0) + 1;
    let centres = levels
        .into_iter()
        .flatten()
        .map(|l| {
            let p = Point(
                92. + l as f32 * STEP,
                TOP + ((rows - counts[l]) as f32 / 2. + seen[l] as f32) * STRIDE,
            );
            seen[l] += 1;
            p
        })
        .collect();
    Layout {
        positioned: false,
        centres,
        width: columns as f32 * STEP,
        height: rows as f32 * STRIDE + 36.,
    }
}
fn route(a: Point, b: Point, bottom: f32) -> Vec<Point> {
    if a.0 >= b.0 {
        return vec![
            Point(a.0 + HALF, a.1),
            Point(a.0 + HALF + 16., a.1),
            Point(a.0 + HALF + 16., bottom),
            Point(b.0 - HALF - 16., bottom),
            Point(b.0 - HALF - 16., b.1),
            Point(b.0 - HALF, b.1),
        ];
    }
    let x = (a.0 + b.0) * 0.5;
    vec![
        Point(a.0 + HALF, a.1),
        Point(x, a.1),
        Point(x, b.1),
        Point(b.0 - HALF, b.1),
    ]
}
pub(super) fn preview(d: &Diagram, key: usize, zoom: f32) -> AnyElement {
    let layout = positioned(d).unwrap_or_else(|| layout(d));
    let mut paths = Vec::new();
    let mut labels = Vec::new();
    for (from, to, label) in &d.links {
        let at = |id: &str| {
            d.nodes
                .iter()
                .position(|(k, _)| k == id)
                .map(|i| layout.centres[i])
        };
        let (Some(a), Some(b)) = (at(from), at(to)) else {
            continue;
        };
        let path = if layout.positioned && a != b {
            vec![boundary(a, b), boundary(b, a)]
        } else {
            route(a, b, layout.height - 15.)
        };
        if !label.is_empty() {
            let center = if path.len() == 2 {
                Point((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5 - 18.)
            } else if a.0 >= b.0 {
                Point((a.0 + b.0) * 0.5, layout.height - 29.)
            } else {
                Point(b.0 - 103., b.1 - 20.)
            };
            labels.push((center, label));
        }
        paths.push(path)
    }
    let mut surface = div()
        .relative()
        .flex_shrink_0()
        .w(px(layout.width * zoom))
        .h(px(layout.height * zoom))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let pixel = |Point(x, y)| bounds.origin + point(px(x * zoom), px(y * zoom));
                    let mut path = PathBuilder::stroke(px(1.6 * zoom));
                    for route in &paths {
                        path.move_to(pixel(route[0]));
                        for p in &route[1..] {
                            path.line_to(pixel(*p))
                        }
                        let end = route[route.len() - 1];
                        let prev = route[route.len() - 2];
                        let angle = (end.1 - prev.1).atan2(end.0 - prev.0);
                        let (s, c) = angle.sin_cos();
                        path.move_to(pixel(Point(
                            end.0 - 7. * c + 4. * s,
                            end.1 - 7. * s - 4. * c,
                        )));
                        path.line_to(pixel(end));
                        path.line_to(pixel(Point(
                            end.0 - 7. * c - 4. * s,
                            end.1 - 7. * s + 4. * c,
                        )));
                    }
                    if !paths.is_empty()
                        && let Ok(path) = path.build()
                    {
                        window.paint_path(path, c(pal::MUTED))
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    for ((id, name), Point(x, y)) in d.nodes.iter().zip(layout.centres) {
        let terminal = d.terminals.contains(id);
        let gate = d.gateways.contains(id);
        let color = if terminal {
            pal::OK
        } else if gate {
            pal::WARN
        } else {
            pal::ACCENT
        };
        let node = div()
            .absolute()
            .left(px((x - HALF) * zoom))
            .top(px((y - 28.) * zoom))
            .w(px(2. * HALF * zoom))
            .h(px(56. * zoom))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if terminal { 28. * zoom } else { 10. * zoom }))
            .bg(c(color).opacity(0.07))
            .border_1()
            .border_color(c(color).opacity(0.6))
            .px(px(7. * zoom))
            .child(
                text(
                    &format!("{}{}", if gate { "◇ " } else { "" }, name),
                    13. * zoom,
                    pal::TEXT,
                )
                .line_height(px(16. * zoom))
                .font_weight(FontWeight::MEDIUM),
            );
        surface = surface.child(node)
    }
    for (Point(x, y), label) in labels {
        surface = surface.child(
            div()
                .absolute()
                .left(px((x - 26.) * zoom))
                .top(px(y * zoom))
                .max_w(px(60. * zoom))
                .bg(c(pal::CARD))
                .child(
                    text(label, 12. * zoom, pal::MUTED)
                        .line_height(px(14. * zoom))
                        .truncate(),
                ),
        );
    }
    div()
        .id(eid(format!("wiki-graph-{key}")))
        .w_full()
        .min_w_0()
        .max_h(px(320.))
        .overflow_scroll()
        .child(surface)
        .into_any_element()
}
#[cfg(test)]
mod tests {
    use super::{Diagram, layout, route};
    #[test]
    fn keeps_offsets_and_rejects_overlapping_labels() {
        let mut d = Diagram::default();
        d.node("a", "A");
        d.node("b", "B");
        d.positions.insert("a".into(), (-20., 30.));
        d.positions.insert("b".into(), (240., 140.));
        let p = super::positioned(&d).unwrap().centres;
        assert_eq!(p[1].1 - p[0].1, 110.);
        d.positions.insert("b".into(), (-20., 40.));
        assert!(super::positioned(&d).is_none());
    }
    #[test]
    fn layout_places_each_node_once_and_routes_back_edges_below() {
        let mut d = Diagram::default();
        for id in ["a", "b", "c", "d", "e"] {
            d.node(id, id)
        }
        for (a, b) in [("a", "b"), ("b", "c"), ("b", "d"), ("c", "b"), ("e", "e")] {
            d.edge(a, b, "")
        }
        let board = layout(&d);
        let p = &board.centres;
        assert_eq!(p.len(), 5);
        assert!(p[0].0 < p[1].0 && p[1].0 < p[2].0);
        assert_ne!(p[2], p[3]);
        assert_eq!(route(p[2], p[1], board.height)[2].1, board.height);
    }
}
