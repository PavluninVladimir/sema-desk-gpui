//! Основная полоса остаётся доступной при скрытом списке ящиков.
use super::*;

pub(super) const RAIL: f32 = 52.;
pub(super) const MENU: f32 = 236.;
const KEY: &str = "sidebarVisible";

pub(super) fn initial() -> bool {
    crate::server::data_dir()
        .ok()
        .and_then(|d| crate::link::read_flag(&d, KEY))
        .unwrap_or(true)
}

fn icon(id: &str) -> &'static str {
    match id {
        "ask" => "icons/messages-square.svg",
        "notifications" => "icons/bell.svg",
        "files" => "icons/files.svg",
        "scripts" => "icons/code-xml.svg",
        "modules" => "icons/puzzle.svg",
        "health" => "icons/activity.svg",
        "settings" => "icons/settings.svg",
        _ => nav_icon(id).unwrap_or("icons/blocks.svg"),
    }
}

impl Desk {
    pub(super) fn rail(
        &self,
        doc: &dsl::Document,
        shown: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hint = if shown {
            "Скрыть боковое меню"
        } else {
            "Показать боковое меню"
        };
        let toggle = Button::new("sidebar-toggle")
            .ghost()
            .icon(Icon::default().path("icons/menu.svg").size(px(19.)))
            .accessibility_label(hint)
            .tooltip(hint)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sidebar_visible = !shown;
                if !shown && this.agenda.open && compact {
                    this.agenda.close();
                }
                if let Err(e) = crate::server::data_dir()
                    .and_then(|dir| crate::link::save_value(&dir, KEY, this.sidebar_visible.into()))
                {
                    this.error = Some(format!("Не удалось сохранить вид меню. {e}"));
                }
                cx.notify()
            }));
        let (bell, ordered) = sidebar_order(&doc.screens);
        let mut list = v_flex().items_center().gap(px(6.));
        let mut foot = v_flex().items_center().gap(px(6.));
        for scr in ordered.into_iter().chain(bell) {
            let target = scr.id.clone();
            let active = doc.active == target
                || contains_screen(scr, &doc.active)
                || (target == "inbox"
                    && (doc.panel_kind == "mail" || doc.active_tab.starts_with("mail-client:")));
            let title = if scr.badge.is_empty() {
                scr.title.clone()
            } else {
                format!("{} · {}", scr.title, scr.badge)
            };
            let act = Button::new(eid(format!("rail-{target}")))
                .ghost()
                .icon(Icon::default().path(icon(&target)).size(px(18.)))
                .tooltip(s(&title))
                .accessibility_label(s(&title))
                .selected(active)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)));
            let item = v_flex()
                .items_center()
                .child(act)
                .when(scr.id == "notifications" && !scr.badge.is_empty(), |el| {
                    el.child(text(&scr.badge, 11., pal::ACCENT))
                });
            if matches!(scr.id.as_str(), "settings" | "notifications") {
                foot = foot.child(item)
            } else {
                list = list.child(item)
            }
        }
        v_flex()
            .flex_none()
            .w(px(RAIL))
            .h_full()
            .bg(c(pal::MENU))
            .border_r_1()
            .border_color(c(pal::BORDER))
            .py(px(12.))
            .items_center()
            .gap(px(12.))
            .child(toggle)
            .child(
                div()
                    .id("rail-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(foot)
            .into_any_element()
    }
}
