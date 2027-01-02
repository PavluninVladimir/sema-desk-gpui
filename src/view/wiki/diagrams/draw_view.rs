use super::*;
use std::cell::Cell;
use std::rc::Rc;
mod pointer;
use pointer::Cursor;
pub(super) use pointer::{CanvasEvent, DragState};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point(pub(super) f32, pub(super) f32);

impl Point {
    fn offset(self, other: Self) -> Self {
        Self(self.0 + other.0, self.1 + other.1)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Rect {
    pub(super) origin: Point,
    pub(super) w: f32,
    pub(super) h: f32,
}

impl Rect {
    fn center(self) -> Point {
        self.origin.offset(Point(self.w / 2., self.h / 2.))
    }

    fn boundary(self, towards: Point) -> Point {
        let center = self.center();
        let delta = Point(towards.0 - center.0, towards.1 - center.1);
        let factor = (delta.0.abs() / (self.w / 2.)).max(delta.1.abs() / (self.h / 2.));
        if factor == 0. {
            return center;
        }
        center.offset(Point(delta.0 / factor, delta.1 / factor))
    }

    fn contains(self, point: Point, pad: f32) -> bool {
        point.0 >= self.origin.0 - pad
            && point.0 <= self.origin.0 + self.w + pad
            && point.1 >= self.origin.1 - pad
            && point.1 <= self.origin.1 + self.h + pad
    }

    fn corners(self) -> [Point; 5] {
        let p = self.origin;
        [
            p,
            p.offset(Point(self.w, 0.)),
            p.offset(Point(self.w, self.h)),
            p.offset(Point(0., self.h)),
            p,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    Box,
    Oval,
    Diamond,
    Text,
    Frame,
    Lifeline,
    Line,
}

#[derive(Clone, Debug)]
pub(super) enum Geometry {
    Vertex(Rect, Shape, f32, bool),
    Edge(Vec<Point>, bool),
}

#[derive(Clone, Debug)]
pub(super) struct Object {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) geometry: Geometry,
    pub(super) dashed: bool,
    pub(super) moveable: bool,
    pub(super) parent: Option<String>,
    pub(super) source: Option<String>,
    pub(super) target: Option<String>,
}

#[derive(Clone)]
pub(super) struct DrawView {
    pub(super) page_id: Option<String>,
    pub(super) objects: Vec<Object>,
    origin: Point,
    pub(super) width: f32,
    pub(super) height: f32,
    native: bool,
    straight: HashSet<String>,
}

fn number(node: roxmltree::Node<'_, '_>, key: &str, default: f32) -> Option<f32> {
    let value = match node.attribute(key) {
        Some(value) => value.parse::<f32>().ok()?,
        None => default,
    };
    (value.is_finite() && value.abs() <= 20_000.).then_some(value)
}

fn xy(node: roxmltree::Node<'_, '_>) -> Option<Point> {
    Some(Point(number(node, "x", 0.)?, number(node, "y", 0.)?))
}

fn style_value<'a>(style: &'a str, key: &str) -> Option<&'a str> {
    style
        .split(';')
        .filter_map(|s| s.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
}

pub(super) fn cell_id<'a>(cell: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    cell.attribute("id")
        .or_else(|| {
            cell.parent()
                .filter(|n| n.has_tag_name("UserObject") || n.has_tag_name("object"))?
                .attribute("id")
        })
        .filter(|id| !id.is_empty())
}

fn plain_label(cell: roxmltree::Node<'_, '_>) -> String {
    let value = cell
        .parent()
        .filter(|n| n.has_tag_name("UserObject") || n.has_tag_name("object"))
        .and_then(|n| n.attribute("label"))
        .or_else(|| cell.attribute("value"))
        .unwrap_or("");
    static TAGS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)<[^<>]*>").unwrap());
    let value = if style_value(cell.attribute("style").unwrap_or(""), "html") == Some("1") {
        TAGS.replace_all(value, " ")
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(500)
        .collect()
}

fn shape(style: &str) -> Shape {
    let named = style_value(style, "shape").unwrap_or(style.split(';').next().unwrap_or(""));
    match named {
        "umlLifeline" => Shape::Lifeline,
        "umlFrame" => Shape::Frame,
        "line" => Shape::Line,
        "ellipse" => Shape::Oval,
        "rhombus" => Shape::Diamond,
        "text" => Shape::Text,
        _ => Shape::Box,
    }
}

pub(super) fn geometry_of<'a, 'i>(
    node: roxmltree::Node<'a, 'i>,
) -> Option<roxmltree::Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name("mxGeometry"))
}

fn vertex_rect(
    id: &str,
    raw: &HashMap<&str, (Rect, Option<&str>, bool)>,
    resolved: &mut HashMap<String, Rect>,
    depth: usize,
) -> Option<Rect> {
    if depth > 64 {
        return None;
    }
    if let Some(rect) = resolved.get(id) {
        return Some(*rect);
    }
    let (mut rect, parent, relative) = *raw.get(id)?;
    if let Some(parent) = parent.filter(|parent| raw.contains_key(*parent)) {
        let outer = vertex_rect(parent, raw, resolved, depth + 1)?;
        if relative {
            rect.origin = Point(rect.origin.0 * outer.w, rect.origin.1 * outer.h);
        }
        rect.origin = rect.origin.offset(outer.origin);
    }
    resolved.insert(id.to_owned(), rect);
    Some(rect)
}

impl DrawView {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 512 * 1024 {
            return None;
        }
        if native::is_native(raw) {
            return Self::from_native(native::read(raw).ok()?);
        }
        let xml = draw_app::expanded(raw).ok()?;
        let doc = roxmltree::Document::parse_with_options(
            &xml,
            roxmltree::ParsingOptions {
                nodes_limit: 25000,
                ..Default::default()
            },
        )
        .ok()?;
        let graph = doc.descendants().find(|n| n.has_tag_name("mxGraphModel"))?;
        let original = roxmltree::Document::parse(raw).ok()?;
        let page_id = original
            .descendants()
            .find(|n| n.has_tag_name("diagram"))
            .and_then(|n| n.attribute("id"))
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let cells = graph
            .descendants()
            .filter(|n| n.has_tag_name("mxCell"))
            .collect::<Vec<_>>();
        let mut ids = HashSet::new();
        if cells.len() > 1200
            || cells
                .iter()
                .filter_map(|&node| cell_id(node))
                .any(|id| !ids.insert(id))
        {
            return None;
        }

        let mut raw = HashMap::new();
        for &cell in &cells {
            if cell.attribute("vertex") != Some("1") {
                continue;
            }
            let (Some(id), Some(geo)) = (cell_id(cell), geometry_of(cell)) else {
                continue;
            };
            let rect = Rect {
                origin: xy(geo)?,
                w: number(geo, "width", 0.)?.max(1.),
                h: number(geo, "height", 0.)?.max(1.),
            };
            raw.insert(
                id,
                (
                    rect,
                    cell.attribute("parent"),
                    geo.attribute("relative") == Some("1"),
                ),
            );
        }
        let mut positions = HashMap::new();
        for id in raw.keys() {
            vertex_rect(id, &raw, &mut positions, 0);
        }
        let mut objects = Vec::new();
        for cell in cells {
            let Some(id) = cell_id(cell) else { continue };
            let style = cell.attribute("style").unwrap_or("");
            let geometry = if let Some(rect) = positions.get(id) {
                Geometry::Vertex(
                    *rect,
                    shape(style),
                    style_value(style, "size")
                        .and_then(|value| value.parse::<f32>().ok())
                        .filter(|value| value.is_finite() && *value > 0.)
                        .unwrap_or(48.),
                    style_value(style, "lifelineMirror") == Some("1"),
                )
            } else if cell.attribute("edge") == Some("1") {
                let Some(geo) = geometry_of(cell) else {
                    continue;
                };
                let parent = cell
                    .attribute("parent")
                    .and_then(|id| positions.get(id))
                    .map_or(Point::default(), |rect| rect.origin);
                let explicit = |side| {
                    geo.children()
                        .find(|n| n.has_tag_name("mxPoint") && n.attribute("as") == Some(side))
                        .and_then(xy)
                        .map(|p| p.offset(parent))
                };
                let at = |side| {
                    cell.attribute(side)
                        .and_then(|id| positions.get(id))
                        .copied()
                };
                let (from, to) = (at("source"), at("target"));
                let points = geo
                    .children()
                    .find(|n| n.has_tag_name("Array") && n.attribute("as") == Some("points"))
                    .into_iter()
                    .flat_map(|n| n.children())
                    .filter(|n| n.has_tag_name("mxPoint"))
                    .filter_map(xy)
                    .map(|p| p.offset(parent))
                    .collect::<Vec<_>>();
                let source = explicit("sourcePoint");
                let target = explicit("targetPoint");
                let Some(start) = source.or_else(|| {
                    let rect = from?;
                    let aim = points
                        .first()
                        .copied()
                        .or(target)
                        .or_else(|| to.map(Rect::center))?;
                    Some(rect.boundary(aim))
                }) else {
                    continue;
                };
                let Some(end) = target.or_else(|| {
                    let rect = to?;
                    Some(rect.boundary(points.last().copied().unwrap_or(start)))
                }) else {
                    continue;
                };
                let route = if start == end && points.is_empty() {
                    let Some(rect) = from else { continue };
                    let Point(x, y) = rect.origin;
                    vec![
                        Point(x + rect.w, y + rect.h / 2.),
                        Point(x + rect.w + 30., y + rect.h / 2.),
                        Point(x + rect.w + 30., y - 25.),
                        Point(x + rect.w / 2., y - 25.),
                        Point(x + rect.w / 2., y),
                    ]
                } else {
                    std::iter::once(start)
                        .chain(points)
                        .chain(std::iter::once(end))
                        .collect()
                };
                Geometry::Edge(route, style_value(style, "endArrow") != Some("none"))
            } else {
                continue;
            };
            objects.push(Object {
                id: id.into(),
                label: plain_label(cell),
                geometry,
                dashed: style_value(style, "dashed") == Some("1"),
                moveable: positions.contains_key(id) && raw.get(id).is_some_and(|entry| !entry.2),
                parent: cell.attribute("parent").map(str::to_owned),
                source: cell.attribute("source").map(str::to_owned),
                target: cell.attribute("target").map(str::to_owned),
            });
        }
        Self::from_objects(page_id, objects, false, HashSet::new())
    }

    fn from_native(diagram: native::Diagram) -> Option<Self> {
        let mut objects = Vec::new();
        let mut stacking = Vec::new();
        for block in diagram.blocks {
            let (w, h) = block.dimensions();
            let shape = match block.shape {
                native::Shape::Rectangle => Shape::Box,
                native::Shape::Oval => Shape::Oval,
                native::Shape::Diamond => Shape::Diamond,
                native::Shape::Text => Shape::Text,
                native::Shape::Frame => Shape::Frame,
                native::Shape::Lifeline => Shape::Lifeline,
                native::Shape::Line => Shape::Line,
            };
            stacking.push((block.order.unwrap_or(usize::MAX), objects.len()));
            objects.push(Object {
                id: block.id,
                label: block.text,
                geometry: Geometry::Vertex(
                    Rect {
                        origin: Point(block.x, block.y),
                        w,
                        h,
                    },
                    shape,
                    block.header.unwrap_or(48.),
                    block.mirror,
                ),
                dashed: block.dashed,
                moveable: block.moveable,
                parent: block.parent,
                source: None,
                target: None,
            });
        }
        let mut straight = HashSet::new();
        for link in diagram.links {
            if link.points.is_empty() {
                straight.insert(link.id.clone());
            }
            stacking.push((link.order.unwrap_or(0), objects.len()));
            objects.push(Object {
                id: link.id,
                label: link.text,
                geometry: Geometry::Edge(
                    link.points.into_iter().map(|[x, y]| Point(x, y)).collect(),
                    link.arrow,
                ),
                dashed: link.dashed,
                moveable: false,
                parent: link.parent,
                source: link.from,
                target: link.to,
            });
        }
        route_straight(&mut objects, &straight);
        stacking.sort_unstable();
        let mut sorted = Vec::with_capacity(objects.len());
        let mut objects = objects.into_iter().map(Some).collect::<Vec<_>>();
        for (_, index) in stacking {
            sorted.push(objects[index].take()?);
        }
        Self::from_objects(Some(diagram.id), sorted, true, straight)
    }

    fn from_objects(
        page_id: Option<String>,
        objects: Vec<Object>,
        native: bool,
        straight: HashSet<String>,
    ) -> Option<Self> {
        if objects.is_empty() {
            return native.then_some(Self {
                page_id,
                objects,
                origin: Point(0., 0.),
                width: 420.,
                height: 280.,
                native,
                straight,
            });
        }
        let (mut left, mut top, mut right, mut bottom) = (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        );
        let mut include = |Point(x, y): Point| {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        };
        for object in &objects {
            match &object.geometry {
                Geometry::Vertex(rect, ..) => {
                    include(rect.origin);
                    include(rect.origin.offset(Point(rect.w, rect.h)));
                }
                Geometry::Edge(route, _) => route.iter().copied().for_each(&mut include),
            }
        }
        let origin = if native {
            Point(
                if left < 0. { left - 20. } else { 0. },
                if top < 0. { top - 20. } else { 0. },
            )
        } else {
            Point(left - 20., top - 20.)
        };
        let (width, height) = if native {
            (
                (right - origin.0 + 20.).max(420.),
                (bottom - origin.1 + 20.).max(280.),
            )
        } else {
            (right - left + 40., bottom - top + 40.)
        };
        if width.max(height) > 24_000. {
            return None;
        }
        Some(Self {
            page_id,
            objects,
            origin,
            width,
            height,
            native,
            straight,
        })
    }

    pub(super) fn vertex_origin(&self, id: &str) -> Option<(f32, f32)> {
        let object = self.objects.iter().find(|object| object.id == id)?;
        match object.geometry {
            Geometry::Vertex(rect, ..) => Some((rect.origin.0, rect.origin.1)),
            Geometry::Edge(..) => None,
        }
    }

    pub(super) fn new_block_origin(&self) -> (f32, f32) {
        if self.objects.is_empty() {
            (40., 40.)
        } else {
            (self.origin.0 + self.width - 10., self.origin.1 + 20.)
        }
    }

    fn hit(&self, point: Point, tolerance: f32) -> Option<&Object> {
        let vertex_hit = |rect: Rect, shape: Shape, header: f32, mirror: bool| match shape {
            Shape::Frame => rect
                .corners()
                .windows(2)
                .any(|p| distance(p[0], p[1], point) <= tolerance),
            Shape::Lifeline => {
                let head = Rect {
                    h: header.min(rect.h),
                    ..rect
                };
                let foot = Rect {
                    origin: rect.origin.offset(Point(0., rect.h - head.h)),
                    ..head
                };
                head.contains(point, tolerance) || mirror && foot.contains(point, tolerance)
            }
            _ => rect.contains(point, 0.),
        };
        self.objects
            .iter()
            .rev()
            .find(|object| match object.geometry {
                Geometry::Vertex(rect, shape, header, mirror) => {
                    !matches!(shape, Shape::Frame | Shape::Line)
                        && vertex_hit(rect, shape, header, mirror)
                }
                _ => false,
            })
            .or_else(|| {
                self.objects
                    .iter()
                    .filter_map(|obj| {
                        let Geometry::Edge(route, _) = &obj.geometry else {
                            return None;
                        };
                        let distance = route
                            .windows(2)
                            .map(|p| distance(p[0], p[1], point))
                            .fold(f32::INFINITY, f32::min);
                        (distance <= tolerance).then_some((obj, distance))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(hit, _)| hit)
            })
            .or_else(|| {
                self.objects
                    .iter()
                    .rev()
                    .find(|object| match object.geometry {
                        Geometry::Vertex(
                            rect,
                            shape @ (Shape::Frame | Shape::Line),
                            header,
                            mirror,
                        ) => vertex_hit(rect, shape, header, mirror),
                        _ => false,
                    })
            })
    }
}

fn border(rect: Rect, shape: Shape, towards: Point) -> Point {
    let center = rect.center();
    let dx = (towards.0 - center.0) / (rect.w / 2.);
    let dy = (towards.1 - center.1) / (rect.h / 2.);
    let t = match shape {
        Shape::Oval => dx.hypot(dy),
        Shape::Diamond => dx.abs() + dy.abs(),
        _ => return rect.boundary(towards),
    };
    if t == 0. {
        center
    } else {
        center.offset(Point(
            (towards.0 - center.0) / t,
            (towards.1 - center.1) / t,
        ))
    }
}

fn route_straight(objects: &mut [Object], straight: &HashSet<String>) {
    if straight.is_empty() {
        return;
    }
    let vertices: HashMap<_, _> = objects
        .iter()
        .filter_map(|object| {
            let Geometry::Vertex(rect, shape, ..) = object.geometry else {
                return None;
            };
            Some((object.id.clone(), (rect, shape)))
        })
        .collect();
    for object in objects
        .iter_mut()
        .filter(|object| straight.contains(&object.id))
    {
        let (Some((a, a_shape)), Some((b, b_shape))) = (
            object.source.as_ref().and_then(|id| vertices.get(id)),
            object.target.as_ref().and_then(|id| vertices.get(id)),
        ) else {
            continue;
        };
        if let Geometry::Edge(route, _) = &mut object.geometry {
            *route = vec![
                border(*a, *a_shape, b.center()),
                border(*b, *b_shape, a.center()),
            ];
        }
    }
}

fn distance(a: Point, b: Point, p: Point) -> f32 {
    let Point(dx, dy) = Point(b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0. {
        0.
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0., 1.)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

fn line_points(rect: Rect, shape: Shape) -> Vec<Point> {
    let c = rect.center();
    match shape {
        Shape::Line => vec![
            Point(rect.origin.0, c.1),
            Point(rect.origin.0 + rect.w, c.1),
        ],
        Shape::Diamond => vec![
            Point(c.0, rect.origin.1),
            Point(rect.origin.0 + rect.w, c.1),
            Point(c.0, rect.origin.1 + rect.h),
            Point(rect.origin.0, c.1),
            Point(c.0, rect.origin.1),
        ],
        Shape::Oval => (0..=32)
            .map(|i| {
                let (s, cos) = (std::f32::consts::TAU * i as f32 / 32.).sin_cos();
                c.offset(Point(cos * rect.w / 2., s * rect.h / 2.))
            })
            .collect(),
        _ => rect.corners().to_vec(),
    }
}

fn stroke(
    path: &mut PathBuilder,
    points: &[Point],
    dashed: bool,
    at: &impl Fn(Point) -> gpui::Point<Pixels>,
) {
    if !dashed {
        path.move_to(at(points[0]));
        for point in &points[1..] {
            path.line_to(at(*point));
        }
        return;
    }
    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let d = (b.0 - a.0).hypot(b.1 - a.1);
        if d == 0. {
            continue;
        }
        let mut i: f32 = 0.;
        let on = |t: f32| Point(a.0 + (b.0 - a.0) * t / d, a.1 + (b.1 - a.1) * t / d);
        while i < d {
            path.move_to(at(on(i)));
            path.line_to(at(on((i + 5.).min(d))));
            i += 9.;
        }
    }
}

fn arrow(path: &mut PathBuilder, route: &[Point], at: &impl Fn(Point) -> gpui::Point<Pixels>) {
    let end = route[route.len() - 1];
    let Some(prev) = route.iter().rev().find(|p| **p != end) else {
        return;
    };
    let (s, c) = (end.1 - prev.1).atan2(end.0 - prev.0).sin_cos();
    path.move_to(at(end.offset(Point(-9. * c + 4. * s, -9. * s - 4. * c))));
    path.line_to(at(end));
    path.line_to(at(end.offset(Point(-9. * c - 4. * s, -9. * s + 4. * c))));
}

fn vertex_boxes(rect: Rect, shape: Shape, header: f32, mirror: bool) -> Vec<Rect> {
    if shape != Shape::Lifeline {
        return vec![rect];
    }
    let head = Rect {
        h: header.min(rect.h),
        ..rect
    };
    let mut boxes = vec![head];
    if mirror && rect.h >= head.h * 2. {
        boxes.push(Rect {
            origin: rect.origin.offset(Point(0., rect.h - head.h)),
            ..head
        });
    }
    boxes
}

fn label_rects(object: &Object) -> Vec<Rect> {
    match &object.geometry {
        Geometry::Vertex(rect, Shape::Frame, ..) => vec![Rect {
            w: 50f32.min(rect.w),
            h: 20f32.min(rect.h),
            ..*rect
        }],
        Geometry::Vertex(rect, shape, h, mirror) => vertex_boxes(*rect, *shape, *h, *mirror),
        Geometry::Edge(points, _) => {
            let a = points[0];
            let b = points[points.len() - 1];
            let width = (b.0 - a.0).abs().max(170.);
            vec![Rect {
                origin: Point((a.0 + b.0 - width) / 2., (a.1 + b.1) / 2. - 24.),
                w: width,
                h: 23.,
            }]
        }
    }
}

fn overlaps(a: Rect, b: Rect, margin: f32) -> bool {
    a.origin.0 < b.origin.0 + b.w + margin
        && b.origin.0 < a.origin.0 + a.w + margin
        && a.origin.1 < b.origin.1 + b.h + margin
        && b.origin.1 < a.origin.1 + a.h + margin
}

fn arrow_label_size(label: &str, frame: Rect) -> (f32, f32) {
    let estimated_width = |text: &str| {
        text.chars()
            .map(|ch| match ch {
                ' ' | '\t' => 4.5,
                'Ш' | 'Щ' | 'Ж' | 'М' | 'Ы' | 'Ю' | 'W' | 'M' => 12.,
                _ => 9.,
            })
            .sum::<f32>()
    };
    let max_width = (frame.w - 8.).clamp(48., 360.);
    let width = label.lines().map(estimated_width).fold(0., f32::max);
    let width = (width + 20.).clamp(48., max_width);
    let inner_width = width - 12.;
    let rows = label
        .lines()
        .map(|line| {
            let mut rows = 1.;
            let mut current = 0.;
            for word in line.split_inclusive(char::is_whitespace) {
                let word = estimated_width(word);
                if current > 0. && current + word > inner_width {
                    current = 0.;
                    rows += 1.;
                }
                if word > inner_width {
                    let whole_rows = (word / inner_width).floor();
                    rows += whole_rows;
                    current = word % inner_width;
                } else {
                    current += word;
                }
            }
            rows
        })
        .sum::<f32>()
        .max(1.);
    (width, (rows * 16. + 8.).min(frame.h))
}

fn frame_borders(rect: Rect) -> [Rect; 4] {
    [
        Rect { h: 2., ..rect },
        Rect {
            origin: rect.origin.offset(Point(0., rect.h - 2.)),
            h: 2.,
            ..rect
        },
        Rect { w: 2., ..rect },
        Rect {
            origin: rect.origin.offset(Point(rect.w - 2., 0.)),
            w: 2.,
            ..rect
        },
    ]
}

fn native_arrow_labels(objects: &[Object], frame: Rect) -> HashMap<String, Rect> {
    let mut occupied = objects
        .iter()
        .flat_map(|object| match object.geometry {
            Geometry::Vertex(rect, Shape::Lifeline, header, mirror) => {
                vertex_boxes(rect, Shape::Lifeline, header, mirror)
            }
            Geometry::Vertex(rect, Shape::Frame, ..) => {
                let mut borders = frame_borders(rect).to_vec();
                borders.push(Rect {
                    w: 50f32.min(rect.w),
                    h: 20f32.min(rect.h),
                    ..rect
                });
                borders
            }
            Geometry::Vertex(_, Shape::Line, ..) | Geometry::Edge(..) => Vec::new(),
            Geometry::Vertex(rect, ..) => vec![rect],
        })
        .collect::<Vec<_>>();
    let mut labels = HashMap::new();
    for object in objects {
        let Geometry::Edge(route, _) = &object.geometry else {
            continue;
        };
        if object.label.trim().is_empty() {
            continue;
        }
        let (width, height) = arrow_label_size(&object.label, frame);
        let mut segments: Vec<_> = route
            .windows(2)
            .map(|p| {
                let (dx, dy) = (p[1].0 - p[0].0, p[1].1 - p[0].1);
                (p[0], dx, dy, dx.hypot(dy))
            })
            .filter(|(_, _, _, length)| *length > 1.)
            .collect();
        segments.sort_by(|a, b| b.3.total_cmp(&a.3));
        let mut fallback = None;
        'segments: for (start, dx, dy, length) in segments.into_iter().take(6) {
            let normal = Point(dy / length, -dx / length);
            let d = normal.0.abs() * width / 2. + normal.1.abs() * height / 2. + 5.;
            for extra in [0., 18., 36., 54.] {
                for (t, direction) in [0.5, 0.35, 0.65, 0.22, 0.78]
                    .into_iter()
                    .flat_map(|t| [(t, 1.), (t, -1.)])
                {
                    let distance = (d + extra) * direction;
                    let rect = Rect {
                        origin: start.offset(Point(
                            dx * t + normal.0 * distance - width / 2.,
                            dy * t + normal.1 * distance - height / 2.,
                        )),
                        w: width,
                        h: height,
                    };
                    if fallback.is_none() {
                        fallback = Some(Rect {
                            origin: Point(
                                rect.origin
                                    .0
                                    .clamp(frame.origin.0, frame.origin.0 + frame.w - width),
                                rect.origin
                                    .1
                                    .clamp(frame.origin.1, frame.origin.1 + frame.h - height),
                            ),
                            ..rect
                        });
                    }
                    if frame.contains(rect.origin, 0.)
                        && frame.contains(rect.origin.offset(Point(width, height)), 0.)
                        && occupied.iter().all(|other| !overlaps(rect, *other, 2.))
                    {
                        occupied.push(rect);
                        labels.insert(object.id.clone(), rect);
                        break 'segments;
                    }
                }
            }
        }
        if let Some(rect) = fallback {
            labels.entry(object.id.clone()).or_insert_with(|| {
                occupied.push(rect);
                rect
            });
        }
    }
    labels
}

fn is_uml_member(value: &str) -> bool {
    value.starts_with(['+', '-', '#', '~']) || value.contains(':') || value.contains('(')
}

fn diagram_label(object: &Object, rect: Rect, zoom: f32, ink: u32, native: bool) -> AnyElement {
    let mut lines = object.label.lines();
    let title = lines.next().unwrap_or("");
    let members = lines.collect::<Vec<_>>();
    if native
        && matches!(object.geometry, Geometry::Vertex(_, Shape::Box, ..))
        && !members.is_empty()
        && members.iter().all(|member| is_uml_member(member.trim()))
    {
        let mut label = v_flex()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .py(px(2. * zoom))
            .child(
                text(title, 14. * zoom, ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .w_full()
                    .px(px(8. * zoom))
                    .line_height(px(19. * zoom))
                    .truncate(),
            );
        let mut previous_method = false;
        for (i, member) in members.into_iter().enumerate() {
            let method = member.contains('(');
            if i == 0 || method && !previous_method {
                label = label.child(div().w_full().flex_none().h(px(1.)).bg(c(pal::BORDER)));
            }
            previous_method = method;
            label = label.child(
                text(member, 13. * zoom, ink)
                    .w_full()
                    .px(px(8. * zoom))
                    .line_height(px(18. * zoom))
                    .whitespace_normal(),
            );
        }
        return label.into_any_element();
    }
    let lines = if native {
        (rect.h / 16.).floor().max(1.) as usize
    } else if rect.h >= 36. {
        3
    } else {
        1
    };
    text(&object.label, 14. * zoom, ink)
        .line_height(px(16. * zoom))
        .line_clamp(lines)
        .into_any_element()
}

type ViewSelect = dyn Fn(&mut Desk, Option<&str>, (f32, f32), &mut Context<Desk>);
type EditEvent = dyn Fn(&mut Desk, CanvasEvent, &mut Window, &mut Context<Desk>);

enum Interaction {
    Preview(Rc<ViewSelect>),
    CodePreview,
    Editor(DragState, Rc<EditEvent>),
}

pub(super) fn interactive(
    view: DrawView,
    block: usize,
    selected: Option<&str>,
    zoom: f32,
    drag: &DragState,
    cx: &mut Context<Desk>,
    handle: impl Fn(&mut Desk, CanvasEvent, &mut Window, &mut Context<Desk>) + 'static,
) -> AnyElement {
    preview_with_viewport(
        view,
        block,
        selected,
        zoom,
        None,
        None,
        cx,
        Interaction::Editor(drag.clone(), Rc::new(handle)),
    )
}

pub(super) fn preview(
    view: DrawView,
    block: usize,
    selected: Option<&str>,
    zoom: f32,
    menu: Option<draw_menu::Target>,
    cx: &mut Context<Desk>,
    select: impl Fn(&mut Desk, Option<&str>, (f32, f32), &mut Context<Desk>) + 'static,
) -> AnyElement {
    preview_with_viewport(
        view,
        block,
        selected,
        zoom,
        None,
        menu,
        cx,
        Interaction::Preview(Rc::new(select)),
    )
}

pub(super) fn code_preview(
    view: DrawView,
    block: usize,
    zoom: f32,
    cx: &mut Context<Desk>,
) -> AnyElement {
    preview_with_viewport(
        view,
        block,
        None,
        zoom,
        None,
        None,
        cx,
        Interaction::CodePreview,
    )
}

pub(super) fn full_preview(
    view: DrawView,
    selected: Option<&str>,
    zoom: f32,
    viewport: gpui::Size<Pixels>,
    scroll: &ScrollHandle,
    menu: Option<draw_menu::Target>,
    cx: &mut Context<Desk>,
    select: impl Fn(&mut Desk, Option<&str>, (f32, f32), &mut Context<Desk>) + 'static,
) -> AnyElement {
    preview_with_viewport(
        view,
        0,
        selected,
        zoom,
        Some((viewport, scroll)),
        menu,
        cx,
        Interaction::Preview(Rc::new(select)),
    )
}

fn preview_with_viewport(
    view: DrawView,
    block: usize,
    selected: Option<&str>,
    zoom: f32,
    viewport: Option<(gpui::Size<Pixels>, &ScrollHandle)>,
    menu: Option<draw_menu::Target>,
    cx: &mut Context<Desk>,
    interaction: Interaction,
) -> AnyElement {
    let origin = view.origin;
    let offset = Rc::new(Cell::new(gpui::Point::<Pixels>::default()));
    let paint_offset = offset.clone();
    let (width, height) = (view.width, view.height);
    let (mut objects, dragged) = match &interaction {
        Interaction::Preview(_) | Interaction::CodePreview => (view.objects.clone(), None),
        Interaction::Editor(drag, _) => drag.preview(&view),
    };
    if dragged.is_some() {
        route_straight(&mut objects, &view.straight);
    }
    let native = view.native;
    let shapes = objects.clone();
    let selection = dragged.or_else(|| selected.map(str::to_owned));
    let label_selection = selection.clone();
    let mut surface = div()
        .id(eid(format!("draw-surface-{block}")))
        .relative()
        .flex_shrink_0()
        .w(px(view.width * zoom))
        .h(px(view.height * zoom))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    paint_offset.set(bounds.origin);
                    let at = |Point(x, y)| {
                        bounds.origin + point(px((x - origin.0) * zoom), px((y - origin.1) * zoom))
                    };
                    for object in &shapes {
                        let selected = selection.as_deref() == Some(object.id.as_str());
                        let mut path =
                            PathBuilder::stroke(px(if selected { 2.5 } else { 1.3 } * zoom));
                        match &object.geometry {
                            Geometry::Vertex(_, Shape::Text, ..) => continue,
                            Geometry::Vertex(rect, shape, size, mirror) => {
                                for section in vertex_boxes(*rect, *shape, *size, *mirror) {
                                    let outline = line_points(section, *shape);
                                    if native
                                        && matches!(
                                            shape,
                                            Shape::Box
                                                | Shape::Oval
                                                | Shape::Diamond
                                                | Shape::Lifeline
                                        )
                                    {
                                        let mut fill = PathBuilder::fill();
                                        stroke(&mut fill, &outline, false, &at);
                                        fill.close();
                                        if let Ok(fill) = fill.build() {
                                            window.paint_path(fill, c(pal::SURFACE));
                                        }
                                    }
                                    stroke(&mut path, &outline, object.dashed, &at);
                                }
                                if *shape == Shape::Lifeline {
                                    let center = rect.center().0;
                                    let header = rect.h.min(*size);
                                    let tail = if *mirror { header } else { 0. };
                                    stroke(
                                        &mut path,
                                        &[
                                            Point(center, rect.origin.1 + header),
                                            Point(center, rect.origin.1 + rect.h - tail),
                                        ],
                                        true,
                                        &at,
                                    );
                                }
                            }
                            Geometry::Edge(route, tip) => {
                                stroke(&mut path, route, object.dashed, &at);
                                if *tip {
                                    arrow(&mut path, route, &at);
                                }
                            }
                        }
                        if let Ok(path) = path.build() {
                            let color = if selected {
                                pal::ACCENT
                            } else if native
                                && matches!(object.geometry, Geometry::Vertex(_, Shape::Frame, ..))
                            {
                                pal::FAINT
                            } else {
                                pal::MUTED
                            };
                            window.paint_path(path, c(color));
                        }
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    let mut arrow_labels = if native {
        native_arrow_labels(
            &objects,
            Rect {
                origin,
                w: width,
                h: height,
            },
        )
    } else {
        HashMap::new()
    };
    for object in &objects {
        if object.label.is_empty() {
            continue;
        }
        let rectangles = if native && matches!(object.geometry, Geometry::Edge(..)) {
            arrow_labels.remove(&object.id).into_iter().collect()
        } else {
            label_rects(object)
        };
        let ink = if label_selection.as_deref() == Some(object.id.as_str()) {
            pal::ACCENT
        } else {
            pal::TEXT
        };
        for rect in rectangles {
            surface = surface.child(
                div()
                    .absolute()
                    .left(px((rect.origin.0 - origin.0) * zoom))
                    .top(px((rect.origin.1 - origin.1) * zoom))
                    .w(px(rect.w * zoom))
                    .h(px(rect.h * zoom))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .when(
                        native && matches!(object.geometry, Geometry::Edge(..)),
                        |label| label.px(px(4. * zoom)),
                    )
                    .child(diagram_label(object, rect, zoom, ink, native)),
            );
        }
    }
    let cursor = {
        let offset = offset.clone();
        move || Cursor {
            origin,
            surface: offset.get(),
            zoom,
        }
    };
    let canvas = if let Interaction::Preview(select) = &interaction {
        let (view, cursor, select) = (view.clone(), cursor.clone(), select.clone());
        surface.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |desk, event: &gpui::MouseDownEvent, _, cx| {
                if event.modifiers.control {
                    return;
                }
                let point = cursor().model(event.position);
                let hit = view.hit(point, 7. / zoom).map(|object| object.id.as_str());
                select(desk, hit, (point.0, point.1), cx);
            }),
        )
    } else {
        surface
    };
    let mut panel = div()
        .id(eid(format!("draw-view-{block}")))
        .w_full()
        .min_w_0()
        .overflow_scroll();
    panel = if let Some((available, scroll)) = viewport {
        panel.size_full().min_h_0().track_scroll(scroll).child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(available.width.max(px(width * zoom)))
                .h(available.height.max(px(height * zoom)))
                .child(canvas),
        )
    } else if matches!(
        &interaction,
        Interaction::Editor(..) | Interaction::CodePreview
    ) {
        panel.size_full().min_h_0().child(canvas)
    } else {
        panel.max_h(px(475.)).child(canvas)
    };
    if let Interaction::Editor(drag, handle) = interaction {
        let (press, track, release) = (drag.clone(), drag.clone(), drag.clone());
        let (at_press, at_track, at_release) = (cursor.clone(), cursor.clone(), cursor.clone());
        let press_view = view.clone();
        panel = panel
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, event: &gpui::MouseDownEvent, _, _| {
                    if !event.modifiers.control {
                        press.press(&press_view, at_press(), event);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |_, event: &gpui::MouseMoveEvent, _, cx| {
                if track.track(at_track(), event) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |desk, event: &gpui::MouseUpEvent, win, cx| {
                    if let Some(event) = release.release(at_release(), event) {
                        handle(desk, event, win, cx);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    if drag.cancel() {
                        cx.notify();
                    }
                }),
            );
    }
    if let Some(menu) = menu {
        let open = Rc::new(
            move |desk: &mut Desk,
                  event: &gpui::MouseDownEvent,
                  win: &mut Window,
                  cx: &mut Context<Desk>| {
                if !draw_menu::is_context_click(event.button, event.modifiers.control) {
                    return;
                }
                let delta = event.position - offset.get();
                let point =
                    origin.offset(Point(f32::from(delta.x) / zoom, f32::from(delta.y) / zoom));
                desk.show_draw_menu(menu.clone(), view.hit(point, 7. / zoom), event, win, cx);
            },
        );
        let right = open.clone();
        panel = panel
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |desk, event, win, cx| right(desk, event, win, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |desk, event, win, cx| open(desk, event, win, cx)),
            );
    }
    panel.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{DrawView, Geometry, Point, Rect, Shape, native_arrow_labels, overlaps};
    const LEGACY: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/diagram_modules/drawio.txt"
    ));

    #[test]
    fn plain_drawio_preserves_nodes_connections_and_hits() {
        let view = DrawView::parse(LEGACY).unwrap();
        assert_eq!(view.vertex_origin("a"), Some((20., 20.)));
        assert_eq!(view.hit(Point(50., 50.), 5.).unwrap().id, "a");
        assert_eq!(view.hit(Point(199., 50.), 5.).unwrap().id, "link");
    }

    #[test]
    fn context_hits_object_identity_and_leaves_blank_canvas_as_diagram() {
        let xml = LEGACY
            .replace("Источник", "Одинаково")
            .replace("Получатель", "Одинаково");
        let view = DrawView::parse(&xml).unwrap();
        assert_eq!(view.hit(Point(50., 50.), 5.).unwrap().id, "a");
        assert_eq!(view.hit(Point(270., 50.), 5.).unwrap().id, "b");
        assert_eq!(view.hit(Point(190., 50.), 5.).unwrap().id, "link");
        assert!(view.hit(Point(190., 20.), 5.).is_none());
    }

    #[test]
    fn native_empty_scene_and_clipped_straight_links() {
        let empty = DrawView::parse(&super::native::starter("empty")).unwrap();
        assert_eq!(empty.page_id.as_deref(), Some("empty"));
        assert!(empty.objects.is_empty());
        assert_eq!(empty.new_block_origin(), (40., 40.));
        let shifted = super::native::apply(
            &super::native::starter("empty"),
            super::draw_edit::Edit::Add {
                x: 230.,
                y: 170.,
                label: "Блок".into(),
            },
            "rectangle",
        )
        .unwrap();
        let shifted = DrawView::parse(&shifted).unwrap();
        assert_eq!(shifted.origin, empty.origin);
        assert!(shifted.height >= 280.);

        let raw = r#"{"version":1,"id":"example","blocks":[
            {"id":"a","text":"А","shape":"diamond","x":0,"y":0,"width":100,"height":100},
            {"id":"b","text":"Б","shape":"oval","x":200,"y":200,"width":100,"height":100}],
            "links":[{"id":"l","from":"a","to":"b"}]}"#;
        let view = DrawView::parse(raw).unwrap();
        let link = view.objects.iter().find(|object| object.id == "l").unwrap();
        let Geometry::Edge(route, true) = &link.geometry else {
            panic!("ожидалась стрелка")
        };
        assert_eq!(route[0], Point(75., 75.));
        assert!((route[1].0 - 214.645).abs() < 0.01);
        assert!(
            view.hit(Point(150., 150.), 5.)
                .is_some_and(|object| object.id == "l")
        );
    }

    #[test]
    fn native_imported_free_route_preserves_geometry_and_stacking() {
        let raw = r#"{"version":1,"id":"imported","blocks":[
            {"id":"column","text":"Участник","shape":"lifeline","x":5,"y":6,"width":112,"height":1980,
             "header":48,"mirror":true,"order":2}],
            "links":[{"id":"message","text":"Сообщение","points":[[12,113],[250,113]],"dashed":true,"order":1}]}"#;
        let view = DrawView::parse(raw).unwrap();
        assert_eq!(view.objects[0].id, "message");
        assert!(view.objects[0].dashed);
        assert!(
            matches!(&view.objects[0].geometry, Geometry::Edge(route, true) if route == &[Point(12., 113.),Point(250., 113.)])
        );
        assert!(matches!(
            view.objects[1].geometry,
            Geometry::Vertex(_, Shape::Lifeline, 48., true)
        ));
    }

    #[test]
    fn crowded_legacy_geometry_still_assigns_every_arrow_label() {
        let source = r#"{"version":1,"id":"labels","blocks":[
            {"id":"a","text":"А","shape":"frame","x":14,"y":14,"width":200,"height":120},
            {"id":"b","text":"Б","x":16,"y":38,"width":90,"height":20}],
            "links":[
              {"id":"one","points":[[20,45],[100,45]],"text":"Поиск или изменение памяти кода"},
              {"id":"two","points":[[100,45],[20,45]],"text":"Другая подпись близко к рамке"},
              {"id":"three","points":[[20,122],[100,122]],"text":"Третье сообщение"}]}"#;
        let view = DrawView::parse(source).unwrap();
        let labels = native_arrow_labels(
            &view.objects,
            Rect {
                origin: view.origin,
                w: view.width,
                h: view.height,
            },
        );
        assert_eq!(labels.len(), 3);
        assert!(labels["one"].w > 250.);
    }

    #[test]
    fn native_arrow_labels_avoid_covering_blocks() {
        let code = r#"{"version":1,"id":"label-test","blocks":[
            {"id":"a","text":"А","x":20,"y":30,"width":150},
            {"id":"b","text":"Б","x":218,"y":30,"width":150}],
            "links":[{"id":"message","from":"a","to":"b","text":"Длинная подпись стрелки"}]}"#;
        let view = DrawView::parse(code).unwrap();
        let labels = native_arrow_labels(
            &view.objects,
            Rect {
                origin: view.origin,
                w: view.width,
                h: view.height,
            },
        );
        let label = labels["message"];
        assert!(view.objects.iter().all(|obj| match obj.geometry {
            Geometry::Vertex(rect, ..) => !overlaps(rect, label, 2.),
            _ => true,
        }));
    }

    #[test]
    fn real_sema_sequence_has_lifelines_paths_and_stable_objects() {
        let Some(path) = std::env::var_os("SEMA_TEST_DRAWIO") else {
            return;
        };
        let xml = std::fs::read_to_string(path).unwrap();
        let view = DrawView::parse(&xml).unwrap();
        assert_eq!(view.page_id.as_deref(), Some("7WikpSRjkVp6SKg35EC5"));
        assert!(view.objects.len() > 64);
        let participants = view
            .objects
            .iter()
            .filter(|o| matches!(o.geometry, Geometry::Vertex(_, Shape::Lifeline, ..)))
            .collect::<Vec<_>>();
        assert_eq!(participants.len(), 5);
        assert!(participants.iter().any(|o| o.label == "Сёма Агент"));
        let first = view.objects.iter().find(|o| o.id == "31").unwrap();
        assert_eq!(first.label, "Поиск или изменение памяти кода");
        let Geometry::Edge(route, true) = &first.geometry else {
            panic!("ожидалась стрелка")
        };
        assert_eq!(route.first(), Some(&Point(75., 111.)));
        assert_eq!(route.last(), Some(&Point(513., 111.)));
        assert_eq!(view.hit(Point(294., 111.), 5.).unwrap().id, "31");
    }
}
