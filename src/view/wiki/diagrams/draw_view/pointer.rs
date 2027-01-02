use super::*;
use std::cell::RefCell;

const DRAG_THRESHOLD: f32 = 4.;

#[derive(Debug, PartialEq)]
pub(in crate::view::wiki::diagrams) enum CanvasEvent {
    Select {
        object: Option<String>,
        x: f32,
        y: f32,
    },
    DoubleClick {
        object: Option<String>,
        x: f32,
        y: f32,
    },
    Move {
        id: String,
        x: f32,
        y: f32,
    },
}

#[derive(Clone, Default)]
pub(in crate::view::wiki::diagrams) struct DragState(Rc<RefCell<Option<Gesture>>>);

#[derive(Clone)]
struct Gesture {
    object: Option<String>,
    vertex: Option<Point>,
    pressed: gpui::Point<Pixels>,
    anchor: Point,
    delta: Option<Point>,
    double_click: bool,
}

impl Gesture {
    fn new(
        view: &DrawView,
        cursor: Cursor,
        position: gpui::Point<Pixels>,
        click_count: usize,
    ) -> Self {
        let anchor = cursor.model(position);
        let hit = view.hit(anchor, 7. / cursor.zoom);
        let vertex =
            hit.filter(|object| object.moveable)
                .and_then(|object| match object.geometry {
                    Geometry::Vertex(rect, ..) => Some(rect.origin),
                    _ => None,
                });
        Self {
            object: hit.map(|object| object.id.clone()),
            vertex,
            pressed: position,
            anchor,
            delta: None,
            double_click: click_count >= 2,
        }
    }

    fn track(&mut self, cursor: Cursor, position: gpui::Point<Pixels>) -> bool {
        if self.vertex.is_none() {
            return false;
        }
        let displacement = position - self.pressed;
        if self.delta.is_none()
            && f32::from(displacement.x).hypot(f32::from(displacement.y)) < DRAG_THRESHOLD
        {
            return false;
        }
        let Point(x, y) = cursor.model(position);
        let delta = Point(x - self.anchor.0, y - self.anchor.1);
        let changed = self.delta != Some(delta);
        self.delta = Some(delta);
        changed
    }

    fn release(mut self, cursor: Cursor, position: gpui::Point<Pixels>) -> Option<CanvasEvent> {
        self.track(cursor, position);
        if let Some((id, Point(x, y))) = self.object.as_ref().zip(
            self.vertex
                .zip(self.delta)
                .map(|(vertex, delta)| vertex.offset(delta)),
        ) {
            return Some(CanvasEvent::Move {
                id: id.clone(),
                x,
                y,
            });
        }
        let displacement = position - self.pressed;
        if f32::from(displacement.x).hypot(f32::from(displacement.y)) >= DRAG_THRESHOLD {
            return None;
        }
        let Point(x, y) = cursor.model(position);
        if self.double_click {
            Some(CanvasEvent::DoubleClick {
                object: self.object,
                x,
                y,
            })
        } else {
            Some(CanvasEvent::Select {
                object: self.object,
                x,
                y,
            })
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cursor {
    pub(super) origin: Point,
    pub(super) surface: gpui::Point<Pixels>,
    pub(super) zoom: f32,
}

impl Cursor {
    pub(super) fn model(self, position: gpui::Point<Pixels>) -> Point {
        let offset = position - self.surface;
        self.origin.offset(Point(
            f32::from(offset.x) / self.zoom,
            f32::from(offset.y) / self.zoom,
        ))
    }
}

impl DragState {
    pub(super) fn press(&self, view: &DrawView, cursor: Cursor, event: &gpui::MouseDownEvent) {
        self.0.replace(Some(Gesture::new(
            view,
            cursor,
            event.position,
            event.click_count,
        )));
    }

    pub(super) fn track(&self, cursor: Cursor, event: &gpui::MouseMoveEvent) -> bool {
        if event.pressed_button != Some(MouseButton::Left) {
            return self.cancel();
        }
        self.0
            .borrow_mut()
            .as_mut()
            .is_some_and(|gesture| gesture.track(cursor, event.position))
    }

    pub(super) fn release(
        &self,
        cursor: Cursor,
        event: &gpui::MouseUpEvent,
    ) -> Option<CanvasEvent> {
        self.0.take()?.release(cursor, event.position)
    }

    pub(super) fn cancel(&self) -> bool {
        self.0.take().is_some_and(|gesture| gesture.delta.is_some())
    }

    pub(super) fn preview(&self, view: &DrawView) -> (Vec<Object>, Option<String>) {
        let state = self.0.borrow();
        let Some((id, delta)) = state
            .as_ref()
            .and_then(|g| g.object.as_deref().zip(g.delta))
        else {
            return (view.objects.clone(), None);
        };
        let mut moved = HashSet::from([id]);
        loop {
            let count = moved.len();
            for object in &view.objects {
                if object
                    .parent
                    .as_deref()
                    .is_some_and(|parent| moved.contains(parent))
                {
                    moved.insert(&object.id);
                }
            }
            if moved.len() == count {
                break;
            }
        }
        let mut objects = view.objects.clone();
        for object in &mut objects {
            let whole = moved.contains(object.id.as_str());
            match &mut object.geometry {
                Geometry::Vertex(rect, ..) if whole => rect.origin = rect.origin.offset(delta),
                Geometry::Edge(route, _) if whole => {
                    for point in route {
                        *point = point.offset(delta);
                    }
                }
                Geometry::Edge(route, _) => {
                    if object
                        .source
                        .as_deref()
                        .is_some_and(|source| moved.contains(source))
                    {
                        route[0] = route[0].offset(delta);
                    }
                    if object
                        .target
                        .as_deref()
                        .is_some_and(|target| moved.contains(target))
                    {
                        let last = route.last_mut().expect("edge has an endpoint");
                        *last = last.offset(delta);
                    }
                }
                _ => {}
            }
        }
        (objects, Some(id.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::{CanvasEvent, Cursor, DragState, DrawView, Gesture, Point};
    const LEGACY: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/diagram_modules/drawio.txt"
    ));
    use crate::gpui::{point, px};

    #[test]
    fn drag_keeps_grab_offset_and_tracks_scale_and_scroll() {
        let view = DrawView::parse(LEGACY).unwrap();
        let cursor = Cursor {
            origin: Point(0., 0.),
            surface: point(px(40.), px(60.)),
            zoom: 2.,
        };
        let down = point(px(140.), px(160.));
        let mut gesture = Gesture::new(&view, cursor, down, 1);
        assert!(!gesture.track(cursor, point(px(142.), px(161.))));
        let scrolled = Cursor {
            surface: point(px(30.), px(40.)),
            ..cursor
        };
        let end = point(px(160.), px(190.));
        assert!(gesture.track(scrolled, end));
        let drag = DragState::default();
        drag.0.replace(Some(gesture.clone()));
        let (preview, selected) = drag.preview(&view);
        assert_eq!(selected.as_deref(), Some("a"));
        let moved = DrawView {
            objects: preview,
            ..view.clone()
        };
        assert_eq!(moved.vertex_origin("a"), Some((35., 45.)));
        assert_eq!(view.vertex_origin("a"), Some((20., 20.)));
        assert_eq!(
            gesture.release(scrolled, end),
            Some(CanvasEvent::Move {
                id: "a".into(),
                x: 35.,
                y: 45.
            })
        );
    }

    #[test]
    fn double_click_preserves_object_or_background_and_edges_do_not_drag() {
        let view = DrawView::parse(LEGACY).unwrap();
        let cursor = Cursor {
            origin: Point(0., 0.),
            surface: point(px(0.), px(0.)),
            zoom: 1.,
        };
        for (x, y, id) in [
            (50., 50., Some("a")),
            (199., 50., Some("link")),
            (199., 20., None),
        ] {
            let at = point(px(x), px(y));
            assert_eq!(
                Gesture::new(&view, cursor, at, 2).release(cursor, at),
                Some(CanvasEvent::DoubleClick {
                    object: id.map(str::to_owned),
                    x,
                    y
                })
            );
        }
        let start = point(px(199.), px(50.));
        assert_eq!(
            Gesture::new(&view, cursor, start, 1).release(cursor, point(px(215.), px(60.))),
            None
        );
    }
}
