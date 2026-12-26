//! Одно окно на установку. Свернуть можно само окно, загрузка живёт в Desk.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use std::cell::Cell;

const WIDTH: f32 = 360.;
const HEIGHT: f32 = 168.;
const MARGIN: f32 = 20.;

struct MovePanel(Cell<Point<Pixels>>);

fn position(viewport: gpui_kit::Size<Pixels>, stored: Option<Point<Pixels>>) -> Point<Pixels> {
    let edge = px(MARGIN);
    let corner = point(
        (viewport.width - px(WIDTH) - edge).max(edge),
        (viewport.height - px(HEIGHT) - edge).max(edge),
    );
    let pos = stored.unwrap_or(corner);
    point(pos.x.clamp(edge, corner.x), pos.y.clamp(edge, corner.y))
}

pub(super) struct Installation {
    version: String,
    page: String,
    progress: crate::update::Progress,
    visible: bool,
    origin: Option<Point<Pixels>>,
}

impl Installation {
    pub(super) fn new(release: &crate::update::Release) -> Self {
        Self {
            version: release.version.clone(),
            page: release.page.clone(),
            progress: Default::default(),
            visible: true,
            origin: None,
        }
    }

    pub(super) fn report(&mut self, value: crate::update::Progress, cx: &mut Context<Self>) {
        if self.progress != value {
            self.progress = value;
            if self.visible {
                cx.notify();
            }
        }
    }

    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.visible {
            self.visible = false;
            cx.notify();
            cx.refresh_windows();
        }
    }
}

impl Render for Installation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return Empty.into_any_element();
        }
        let (status, fraction) = self.progress.display();
        let downloading = matches!(
            self.progress,
            crate::update::Progress::Preparing | crate::update::Progress::Download { .. }
        );
        let (title, verb) = if downloading {
            ("Загрузка обновления", "Загружается")
        } else {
            ("Установка обновления", "Устанавливается")
        };
        let detail = self.progress.volume();
        let page = self.page.clone();
        let origin = position(window.viewport_size(), self.origin);
        let grip = text(title, 14., pal::TEXT)
            .id("move-update")
            .font_weight(FontWeight::SEMIBOLD)
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .cursor(CursorStyle::OpenHand)
            .on_drag(MovePanel(Cell::default()), |drag, offset, _, cx| {
                drag.0.set(offset);
                cx.new(|_| Empty)
            })
            .on_drag_move::<MovePanel>(cx.listener(
                move |view, event: &DragMoveEvent<MovePanel>, window, cx| {
                    let offset = event.drag(cx).0.get() + (event.bounds.origin - origin);
                    view.origin = Some(position(
                        window.viewport_size(),
                        Some(event.event.position - offset),
                    ));
                    window.refresh();
                },
            ));
        let minimize = Button::new("minimize-update")
            .ghost()
            .label("−")
            .tooltip("Свернуть")
            .text_color(c(pal::MUTED))
            .on_click(cx.listener(|view, _, _, cx| view.dismiss(cx)));
        v_flex()
            .id("desk-update-panel")
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .occlude()
            .shadow_md()
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(15.))
            .px(px(16.))
            .pt(px(10.))
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.))
                    .items_center()
                    .child(grip)
                    .child(minimize),
            )
            .child(
                text(
                    &format!("{verb} Sema Desk {}.", self.version),
                    14.,
                    pal::MUTED,
                )
                .mt(px(14.))
                .line_height(px(20.))
                .truncate(),
            )
            .child(
                h_flex().mt(px(10.)).child(
                    gpui_kit::component::link::Link::new("update-release-notes")
                        .href(page)
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(c(pal::ACCENT))
                        .underline()
                        .child("Описание выпуска"),
                ),
            )
            .child(
                div()
                    .mt(px(16.))
                    .h(px(6.))
                    .w_full()
                    .bg(c(pal::ACCENT_BG))
                    .rounded_full()
                    .when_some(fraction, |d, f| {
                        d.child(
                            div()
                                .h_full()
                                .w(relative(f))
                                .bg(c(pal::ACCENT))
                                .rounded_full(),
                        )
                    }),
            )
            .child(
                text(&status, 12., pal::MUTED)
                    .id("update-status")
                    .mt(px(7.))
                    .line_height(px(16.))
                    .when_some(detail, |d, volume| {
                        d.tooltip(move |window, cx| Tooltip::new(volume.clone()).build(window, cx))
                    }),
            )
            .into_any_element()
    }
}

// Ровно одна панель на всё рабочее окно. Показ не меняет фокус и не
// создаёт прозрачную подложку над остальными элементами.
pub fn show_update_progress(cx: &mut App) {
    cx.defer(|cx| {
        let Some(desk) = cx.try_global::<UpdateHandle>().and_then(|h| h.0.upgrade()) else {
            return;
        };
        let Some(view) = desk.read(cx).installation.clone() else {
            return;
        };
        view.update(cx, |v, cx| {
            v.visible = true;
            cx.notify();
        });
        cx.refresh_windows();
    });
}

#[cfg(target_os = "macos")]
pub(super) fn exclusion(window: &Window, cx: &App) -> [f64; 4] {
    if let Some(desk) = cx.try_global::<UpdateHandle>().and_then(|h| h.0.upgrade())
        && let Some(view) = desk.read(cx).installation.as_ref()
        && view.read(cx).visible
    {
        let pt = position(window.viewport_size(), view.read(cx).origin);
        return [
            f32::from(pt.x) as f64,
            f32::from(pt.y) as f64,
            WIDTH as f64,
            HEIGHT as f64,
        ];
    }
    [0.; 4]
}

#[cfg(test)]
mod tests {
    use super::{point, position, px, size};
    #[test]
    fn bottom_right_until_moved_and_clamped_when_resized() {
        let wide = size(px(1280.), px(820.));
        let small = size(px(900.), px(560.));
        assert_eq!(position(wide, None), point(px(900.), px(632.)));
        assert_eq!(position(small, None), point(px(520.), px(372.)));
        let chosen = point(px(123.), px(234.));
        assert_eq!(position(wide, Some(chosen)), chosen);
        assert_eq!(
            position(small, Some(point(px(-40.), px(600.)))),
            point(px(20.), px(372.))
        );
    }
}
