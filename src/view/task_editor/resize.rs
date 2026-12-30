use super::*;
use std::cell::Cell;

#[derive(Clone)]
struct Grip {
    field: &'static str,
    offset: Cell<Pixels>,
    last: Cell<usize>,
}

fn rows(height: f32, line: f32) -> usize {
    (height / line.max(1.)).round().clamp(1., 128.) as usize
}

pub(super) fn field(
    name: &'static str,
    input: &Entity<TextareaState>,
    editor: Textarea,
    cx: &mut Context<Desk>,
) -> AnyElement {
    let drag = Grip {
        field: name,
        offset: Cell::new(px(0.)),
        last: Cell::new(0),
    };
    let area = input.clone();
    let reset = input.clone();
    let grip = div()
        .id(eid(format!("task-resize-{name}")))
        .w_full()
        .h(px(13.))
        .flex_none()
        .flex()
        .justify_center()
        .items_center()
        .cursor(CursorStyle::ResizeUpDown)
        .text_color(c(pal::MUTED))
        .hover(|d| d.bg(c(pal::ACCENT_BG)).text_color(c(pal::ACCENT)))
        .child(
            div()
                .rounded_full()
                .w(px(32.))
                .h(px(3.))
                .bg(c(pal::MUTED))
                .opacity(0.5),
        )
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            let min = if matches!(name, "title" | "comment") {
                1
            } else {
                3
            };
            reset.update(cx, |field, cx| field.set_auto_grow(min, 24, cx));
            cx.notify();
        }))
        .on_drag(drag, |drag, offset, _, cx| {
            drag.offset.set(offset.y);
            cx.new(|_| Empty)
        })
        .tooltip(|win, cx| {
            gpui_kit::component::tooltip::Tooltip::new(
                "Потяните, чтобы изменить высоту. Щёлкните, чтобы вернуть автоматическую.",
            )
            .build(win, cx)
        });
    v_flex()
        .w_full()
        .min_w_0()
        .flex_none()
        .child(editor)
        .child(grip)
        .on_drag_move::<Grip>(cx.listener(move |_, ev: &DragMoveEvent<Grip>, _, cx| {
            let drag = ev.drag(cx);
            if drag.field != name {
                return;
            }
            let line = area.read(cx).line_height().unwrap_or(px(21.));
            let height = ev.event.position.y - ev.bounds.origin.y - drag.offset.get() - px(14.);
            let n = rows(f32::from(height), f32::from(line));
            if drag.last.replace(n) != n {
                area.update(cx, |field, cx| field.set_auto_grow(n, n, cx));
                cx.notify();
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn drag_follows_font_and_stays_usable() {
        assert_eq!(super::rows(-10., 22.), 1);
        assert_eq!(super::rows(136., 34.), 4);
        assert_eq!(super::rows(132., 22.), 6);
        assert_eq!(super::rows(50000., 22.), 128);
    }
}
