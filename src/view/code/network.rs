use super::*;

struct Particle {
    id: usize,
    p: [f32; 2],
    velocity: [f32; 2],
    degree: usize,
}
#[derive(Default)]
pub(super) struct Network {
    points: Vec<Particle>,
    edges: Vec<(usize, usize)>,
    heat: f32,
    zoom: f32,
    pan: [f32; 2],
    drag: Option<(Option<usize>, Point<Pixels>, bool)>,
    over: Option<usize>,
}
impl Network {
    pub(super) fn contains(&self, id: usize) -> bool {
        self.points.iter().any(|n| n.id == id)
    }
    pub(super) fn reset(&mut self, map: &Map, id: usize, local: bool) {
        *self = Self {
            zoom: 1.,
            heat: 1.,
            ..Default::default()
        };
        if id >= map.nodes.len() {
            return;
        }
        let mut queue = vec![id];
        let mut seen = HashSet::from([id]);
        let limit = if local { 36 } else { 124 };
        let mut pos = 0;
        while pos < queue.len() && queue.len() < limit {
            let i = queue[pos];
            pos += 1;
            let mut next: Vec<_> = map.nodes[i]
                .out
                .iter()
                .chain(&map.incoming[i])
                .copied()
                .collect();
            next.sort_by_key(|&j| {
                std::cmp::Reverse(map.nodes[j].out.len() + map.incoming[j].len())
            });
            for j in next.into_iter().take(if local {
                36
            } else if pos == 1 {
                22
            } else {
                10
            }) {
                if seen.insert(j) {
                    queue.push(j)
                }
                if queue.len() == limit {
                    break;
                }
            }
            if local {
                break;
            }
        }
        let indices: HashMap<_, _> = queue.iter().enumerate().map(|(i, &n)| (n, i)).collect();
        for (i, &n) in queue.iter().enumerate() {
            let a = i as f32 * 2.39996;
            let r = 17. * (i as f32).sqrt();
            self.points.push(Particle {
                id: n,
                p: [r * a.cos(), r * a.sin()],
                velocity: [0.; 2],
                degree: 0,
            });
            for j in &map.nodes[n].out {
                if let Some(&k) = indices.get(j) {
                    self.edges.push((i, k))
                }
            }
        }
        for &(a, b) in &self.edges {
            self.points[a].degree += 1;
            self.points[b].degree += 1
        }
        for _ in 0..28 {
            self.step()
        }
    }
    fn step(&mut self) {
        let mut force: Vec<_> = self
            .points
            .iter()
            .map(|n| [-n.p[0] * 0.009, -n.p[1] * 0.015])
            .collect();
        for i in 0..self.points.len() {
            for j in 0..i {
                let a = self.points[i].p;
                let b = self.points[j].p;
                let dx = a[0] - b[0];
                let dy = a[1] - b[1];
                let d2 = (dx * dx + dy * dy).max(16.);
                let k = if d2 < 1600. { 160. } else { 32. } / d2;
                for (axis, d) in [dx, dy].into_iter().enumerate() {
                    force[i][axis] += d * k;
                    force[j][axis] -= d * k
                }
            }
        }
        for &(i, j) in &self.edges {
            let a = self.points[i].p;
            let b = self.points[j].p;
            let d = (a[0] - b[0]).hypot(a[1] - b[1]).max(1.);
            let f = 0.024 * (d - 95.) / d;
            for k in 0..2 {
                let v = (a[k] - b[k]) * f;
                force[i][k] -= v;
                force[j][k] += v
            }
        }
        for (i, n) in self.points.iter_mut().enumerate() {
            if matches!(self.drag,Some((Some(j),_,_)) if i==j) {
                continue;
            }
            for k in 0..2 {
                n.velocity[k] = (n.velocity[k] * 0.77 + force[i][k] * self.heat).clamp(-8., 8.);
                n.p[k] += n.velocity[k]
            }
        }
        self.heat *= 0.976;
    }
}
impl Desk {
    pub(in crate::view) fn animate_code(&mut self, w: &mut Window) {
        let v = &mut self.code;
        if v.open
            && !self.centre_open
            && v.source.is_none()
            && !v.profiles
            && !v.bind
            && v.net.heat > 0.015
        {
            v.net.step();
            w.request_animation_frame()
        }
    }
    pub(super) fn graph_surface(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let net = &v.net;
        let at = |n: &Particle| {
            [
                n.p[0] * net.zoom + net.pan[0],
                n.p[1] * net.zoom + net.pan[1],
            ]
        };
        let selected = net.over.unwrap_or(v.focus);
        let mut neighbors = HashSet::new();
        let mut lines = [Vec::new(), Vec::new()];
        for &(i, j) in &net.edges {
            let a = &net.points[i];
            let b = &net.points[j];
            let hot = a.id == selected || b.id == selected;
            if hot {
                neighbors.insert(a.id);
                neighbors.insert(b.id);
            }
            lines[hot as usize].push((at(a), at(b)));
        }
        let mut surface = div()
            .id("code-graph")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(c(pal::BG))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, _| {
                    this.code.net.drag = Some((None, e.position, false))
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                let n = &mut this.code.net;
                if e.pressed_button != Some(MouseButton::Left) {
                    n.drag = None;
                    return;
                }
                if let Some((id, last, moved)) = n.drag {
                    let delta = [
                        f32::from(e.position.x - last.x),
                        f32::from(e.position.y - last.y),
                    ];
                    if !moved && delta[0].abs() + delta[1].abs() < 3. {
                        return;
                    }
                    for k in 0..2 {
                        if let Some(i) = id {
                            n.points[i].p[k] += delta[k] / n.zoom;
                            n.heat = 0.65
                        } else {
                            n.pan[k] += delta[k]
                        }
                    }
                    n.drag = Some((id, e.position, true));
                    cx.notify()
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some((Some(i), _, false)) = this.code.net.drag.take() {
                        this.code_focus(this.code.net.points[i].id, cx)
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.code.net.drag = None),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let z = &mut this.code.net.zoom;
                *z = (*z * (f32::from(e.delta.pixel_delta(px(16.)).y) * 0.004).exp())
                    .clamp(0.25, 4.);
                cx.stop_propagation();
                cx.notify()
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let origin = bounds.origin
                            + point(bounds.size.width * 0.5, bounds.size.height * 0.5);
                        for (i, set) in lines.iter().enumerate() {
                            if set.is_empty() {
                                continue;
                            }
                            let mut path = PathBuilder::stroke(px(if i == 1 { 1.6 } else { 0.85 }));
                            for (a, b) in set {
                                path.move_to(origin + point(px(a[0]), px(a[1])));
                                path.line_to(origin + point(px(b[0]), px(b[1])))
                            }
                            if let Ok(strokes) = path.build() {
                                window.paint_path(
                                    strokes,
                                    if i == 1 {
                                        c(pal::ACCENT).opacity(0.8)
                                    } else {
                                        c(pal::MUTED).opacity(0.25)
                                    },
                                )
                            }
                        }
                    },
                )
                .absolute()
                .size_full()
                .top_0()
                .left_0(),
            );
        let mut labels: Vec<[f32; 2]> = Vec::new();
        for (index, n) in net.points.iter().enumerate() {
            let id = n.id;
            let symbol = &v.map.nodes[id];
            let p = at(n);
            let hot = id == selected;
            let near = neighbors.contains(&id);
            let size = if hot {
                21.
            } else {
                (7. + (n.degree as f32).sqrt() * 2.).min(19.)
            };
            let color = if hot || id == v.focus {
                pal::ACCENT
            } else if near {
                0x20a598
            } else if symbol.file.contains("test") {
                0xc38b41
            } else {
                pal::MUTED
            };
            let mut node = div()
                .id(eid(format!("code-node-{id}")))
                .absolute()
                .left(relative(0.5))
                .top(relative(0.5))
                .ml(px(p[0] - 12.))
                .mt(px(p[1] - 12.))
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .aria_label(s(&symbol.name))
                .child(div().rounded_full().size(px(size)).bg(c(color).opacity(
                    if hot || near || net.over.is_none() {
                        1.
                    } else {
                        0.4
                    },
                )))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.code.net.drag = Some((Some(index), e.position, false))
                    }),
                )
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let n = &mut this.code.net;
                    if n.drag.is_none() && *over != (n.over == Some(id)) {
                        if *over {
                            n.over = Some(id)
                        } else if n.over == Some(id) {
                            n.over = None
                        }
                        cx.notify()
                    }
                }));
            if hot
                || ((near || n.degree >= 4 || net.zoom > 1.55)
                    && !labels
                        .iter()
                        .any(|q| (q[0] - p[0]).abs() < 114. && (q[1] - p[1]).abs() < 19.))
            {
                labels.push(p);
                node = node.child(
                    div()
                        .absolute()
                        .top(px(23.))
                        .left(px(-63.))
                        .w(px(150.))
                        .flex()
                        .justify_center()
                        .child(
                            text(
                                &symbol.name,
                                if hot { 13. } else { 11. },
                                if hot { pal::ACCENT } else { pal::TEXT },
                            )
                            .truncate()
                            .bg(c(pal::BG).opacity(0.85))
                            .rounded(px(3.))
                            .px(px(3.)),
                        ),
                )
            }
            surface = surface.child(node)
        }
        surface.into_any_element()
    }
}
