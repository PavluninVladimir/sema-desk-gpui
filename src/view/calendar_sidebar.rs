//! Общая ширина мини-календаря и приглашений, в логических пунктах окна.
use super::*;
use std::cell::Cell;

const KEY: &str = "calendarSidebarWidth";
const DEFAULT: f32 = 288.;
const MIN: f32 = 272.;
const MAX: f32 = 480.;
const MAIN_MIN: f32 = 540.;

pub(super) struct Sidebar {
    preferred: Pixels,
    save: Option<Task<()>>,
}

#[derive(Clone, Default)]
struct Resize(Cell<Pixels>);

impl Sidebar {
    pub(super) fn load(profile: Option<&std::path::Path>) -> Self {
        let saved = profile
            .and_then(|dir| crate::link::read_value(dir, KEY))
            .and_then(|v| v.as_f64())
            .map(|w| w as f32)
            .unwrap_or(DEFAULT);
        Self {
            preferred: px(saved.clamp(MIN, MAX)),
            save: None,
        }
    }

    fn bounded(requested: Pixels, window: Pixels) -> Pixels {
        let limit = (window - px(rail::RAIL + MAIN_MIN)).clamp(px(MIN), px(MAX));
        requested.round().clamp(px(MIN), limit)
    }

    pub(super) fn width(&self, window: Pixels) -> Pixels {
        Self::bounded(self.preferred, window)
    }

    pub(super) fn handle(
        shown: Pixels,
        window: Pixels,
        cx: &mut Context<Desk>,
    ) -> impl IntoElement {
        div()
            .id("calendar-sidebar-resize")
            .absolute()
            .top_0()
            .right_0()
            .h_full()
            .w(px(8.))
            .cursor_col_resize()
            .hover(|d| d.border_r_2().border_color(c(pal::ACCENT)))
            .on_drag(Resize::default(), |data, offset, _, cx| {
                data.0.set(offset.x);
                cx.new(|_| Empty)
            })
            .on_drag_move::<Resize>(cx.listener(move |desk, ev: &DragMoveEvent<Resize>, _, cx| {
                let dx = ev.event.position.x - ev.bounds.origin.x - ev.drag(cx).0.get();
                let next = Self::bounded(shown + dx, window);
                if next == shown {
                    return;
                }
                let sidebar = &mut desk.calendar_sidebar;
                sidebar.preferred = next;
                // При следующем движении предыдущая задача отменяется.
                sidebar.save = Some(cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    if let Err(err) = crate::server::data_dir().and_then(|dir| {
                        crate::link::save_value(&dir, KEY, serde_json::json!(f32::from(next)))
                    }) {
                        eprintln!("Не удалось сохранить ширину календаря: {err}");
                    }
                }));
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn window_only_limits_the_displayed_width() {
        let mut sidebar = Sidebar::load(None);
        assert_eq!(sidebar.width(px(1280.)), px(DEFAULT));
        assert_eq!(Sidebar::bounded(px(-10.), px(1400.)), px(MIN));
        assert_eq!(Sidebar::bounded(px(1000.), px(1400.)), px(MAX));
        sidebar.preferred = px(412.);
        assert_eq!(sidebar.width(px(720.)), px(MIN));
        assert_eq!(sidebar.width(px(960.)), px(960. - rail::RAIL - MAIN_MIN));
        assert_eq!(sidebar.width(px(1280.)), px(412.));
    }
    #[::core::prelude::v1::test]
    fn profile_width_is_validated() {
        let dir = std::env::temp_dir().join(format!("desk-sidebar-test-{}", std::process::id()));
        for (value, expected) in [
            (serde_json::json!(372.), 372.),
            (1.into(), MIN),
            (9999.into(), MAX),
            ("bad".into(), DEFAULT),
        ] {
            crate::link::save_value(&dir, KEY, value).unwrap();
            assert_eq!(Sidebar::load(Some(&dir)).width(px(1440.)), px(expected));
        }
        let _ = std::fs::remove_file(dir.join("desk.json"));
        let _ = std::fs::remove_dir(dir);
    }
}
