use super::*;
use std::rc::Rc;

use diagram_objects::DiagramAction;

const WIDTH: f32 = 234.;
const HEIGHT: f32 = 166.;
const EDGE: f32 = 5.;
const ENTRIES: [(DiagramAction, &str); 4] = [
    (DiagramAction::Comment, "Комментарий"),
    (DiagramAction::LinkPage, "Привязать страницу"),
    (DiagramAction::LinkTask, "Привязать задачу"),
    (DiagramAction::NewTask, "Новая задача"),
];

#[derive(Clone)]
pub(super) struct Target {
    page: Rc<WikiPage>,
    diagram: String,
}

impl Target {
    pub(super) fn new(page: &WikiPage, diagram: &str) -> Self {
        Self {
            page: Rc::new(page.clone()),
            diagram: diagram.into(),
        }
    }
}

pub(in crate::view::wiki) struct DrawMenu {
    target: Target,
    object: Option<(String, String)>,
    cursor: gpui::Point<Pixels>,
    screen: String,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

fn position_axis(cursor: f32, available: f32, popup: f32) -> f32 {
    cursor.clamp(EDGE, (available - popup - EDGE).max(EDGE))
}

pub(super) fn is_context_click(button: MouseButton, control: bool) -> bool {
    button == MouseButton::Right || button == MouseButton::Left && control
}

impl Desk {
    pub(super) fn show_draw_menu(
        &mut self,
        target: Target,
        hit: Option<&draw_view::Object>,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_focus = self
            .wiki
            .draw_menu
            .as_ref()
            .and_then(|menu| menu.previous_focus.clone())
            .or_else(|| window.focused(cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.wiki.draw_menu = Some(DrawMenu {
            target,
            object: hit.map(|object| (object.id.clone(), object.label.clone())),
            cursor: event.position,
            screen: self.screen.clone(),
            focus,
            previous_focus,
        });
        cx.stop_propagation();
        cx.notify();
    }

    fn close_draw_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.wiki.draw_menu.take()
            && let Some(previous) = menu.previous_focus
        {
            win.focus(&previous, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::view) fn draw_menu_overlay(
        &self,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self
            .wiki
            .draw_menu
            .as_ref()
            .filter(|menu| menu.screen == self.screen)?;
        let viewport = win.viewport_size();
        let width = WIDTH.min((f32::from(viewport.width) - 2. * EDGE).max(1.));
        let height = HEIGHT.min((f32::from(viewport.height) - 2. * EDGE).max(1.));
        let left = position_axis(menu.cursor.x.into(), viewport.width.into(), width);
        let top = position_axis(menu.cursor.y.into(), viewport.height.into(), height);
        let title = match &menu.object {
            Some((id, label)) if label.is_empty() => format!("Объект {id}"),
            Some((_, label)) => label.clone(),
            None => "Вся схема".into(),
        };
        let mut popup = v_flex()
            .id("draw-context-actions")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .overflow_y_scroll()
            .p(px(5.))
            .rounded(px(9.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .shadow_lg()
            .track_focus(&menu.focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|desk, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape" {
                    desk.close_draw_menu(win, cx);
                }
            }))
            .child(
                text(&title, 12., pal::MUTED)
                    .px(px(7.))
                    .h(px(24.))
                    .truncate(),
            );
        for (i, (action, label)) in ENTRIES.into_iter().enumerate() {
            popup = popup.child(
                Button::new(eid(format!("draw-context-action-{i}")))
                    .ghost()
                    .w_full()
                    .h(px(32.))
                    .flex_shrink_0()
                    .justify_start()
                    .label(label)
                    .on_click(cx.listener(move |desk, _, win, cx| {
                        let Some(menu) = desk
                            .wiki
                            .draw_menu
                            .as_ref()
                            .filter(|menu| menu.screen == desk.screen)
                        else {
                            return;
                        };
                        let target = menu.target.clone();
                        let object = menu.object.clone();
                        desk.close_draw_menu(win, cx);
                        desk.open_diagram_object_action(
                            &target.page,
                            &target.diagram,
                            object
                                .as_ref()
                                .map(|(id, title)| (id.as_str(), title.as_str())),
                            action,
                            win,
                            cx,
                        );
                    })),
            );
        }
        Some(
            deferred(
                div()
                    .id("draw-context-overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|desk, _, win, cx| desk.close_draw_menu(win, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|desk, _, win, cx| desk.close_draw_menu(win, cx)),
                    )
                    .child(popup),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{EDGE, MouseButton, is_context_click, position_axis};

    #[test]
    fn context_gesture_includes_control_click_only_for_left_or_right() {
        assert!(is_context_click(MouseButton::Left, true));
        assert!(is_context_click(MouseButton::Right, false));
        assert!(!is_context_click(MouseButton::Left, false));
        assert!(!is_context_click(MouseButton::Middle, true));
    }

    #[test]
    fn popup_remains_inside_both_window_edges() {
        assert_eq!(position_axis(50., 800., 234.), 50.);
        assert_eq!(position_axis(798., 800., 234.), 561.);
        assert_eq!(position_axis(-3., 800., 234.), EDGE);
        assert_eq!(position_axis(40., 100., 90.), EDGE);
    }
}
