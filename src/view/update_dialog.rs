//! Одно окно на установку. Свернуть можно само окно, загрузка живёт в Desk.
use super::*;
use gpui_kit::component::dialog::{DialogEntrance, DialogId};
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
    dialog: Option<DialogId>,
    origin: Option<Point<Pixels>>,
}

impl Installation {
    pub(super) fn new(release: &crate::update::Release) -> Self {
        Self {
            version: release.version.clone(),
            page: release.page.clone(),
            progress: Default::default(),
            dialog: None,
            origin: None,
        }
    }

    pub(super) fn report(&mut self, value: crate::update::Progress, cx: &mut Context<Self>) {
        if self.progress != value {
            self.progress = value;
            if self.dialog.is_some() {
                cx.notify();
            }
        }
    }

    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.dialog.take() {
            cx.defer(move |cx| {
                if let Some(win) = cx.windows().into_iter().next() {
                    let _ = win.update(cx, |_, window, cx| window.close_dialog_by_id(id, cx));
                }
            });
        }
    }
}

impl Render for Installation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .size_full()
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
    }
}

/// Действие меню и начало загрузки приходят без заимствования Window.
/// Не активируем приложение, если автоматическое обновление началось в фоне.
pub fn show_update_progress(cx: &mut App) {
    cx.defer(|cx| {
        let Some(win) = cx.windows().into_iter().next() else {
            return;
        };
        let Some(desk) = cx.try_global::<DeskHandle>().and_then(|h| h.0.upgrade()) else {
            return;
        };
        let Some(view) = desk.read(cx).installation.clone() else {
            return;
        };
        if view.read(cx).dialog.is_some() {
            return;
        }
        let _ = win.update(cx, |_, window, cx| {
            let body = view.clone();
            let id = window.open_dialog(cx, move |dialog, window, cx| {
                let escape = body.downgrade();
                let viewport = window.viewport_size();
                let origin = position(viewport, body.read(cx).origin);
                // Стандартный диалог расположен по центру горизонтали.
                let centered = (viewport.width - px(WIDTH)) / 2.;
                dialog
                    .width(px(WIDTH))
                    .h(px(HEIGHT))
                    .p_0()
                    .relative()
                    .left(origin.x - centered)
                    .margin_top(origin.y)
                    .bg(c(pal::CARD))
                    .border_color(c(pal::BORDER))
                    .rounded(px(15.))
                    .entrance(DialogEntrance::Fade)
                    .close_button(false)
                    .overlay_closable(false)
                    .on_close(move |_, _, cx| {
                        let _ = escape.update(cx, |v, _| v.dialog = None);
                    })
                    .child(body.clone())
            });
            view.update(cx, |v, _| v.dialog = Some(id));
        });
    });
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
