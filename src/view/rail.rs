//! Основная полоса остаётся доступной при скрытом списке ящиков.
use super::*;

pub(super) const RAIL: f32 = 52.;
pub(super) const MENU: f32 = today::MENU;
const KEY: &str = "sidebarVisible";

pub(super) fn initial(dir: &std::path::Path) -> bool {
    crate::link::read_flag(dir, KEY)
        .unwrap_or(true)
}

fn icon(id: &str) -> &'static str {
    match id {
        "ask" => "icons/messages-square.svg",
        "notifications" => "icons/bell.svg",
        "files" => "icons/files.svg",
        "scripts" => "icons/code-xml.svg",
        "vault" => "icons/lock.svg",
        "modules" => "icons/puzzle.svg",
        "health" => "icons/activity.svg",
        "settings" => "icons/settings.svg",
        _ => nav_icon(id).unwrap_or("icons/blocks.svg"),
    }
}

// Ровно один пункт основной полосы определяет контекст. Для списков
// нескольких ящиков и писем активный адрес может быть глубже дерева.
pub(super) fn section<'a>(doc: &'a dsl::Document, current: &str) -> Option<&'a dsl::Screen> {
    let active = if is_workspace(doc) && doc.screens.iter().any(|s| s.id == "tasks:personal~wiki") {
        "tasks:personal~wiki"
    } else if doc.panel_kind == "mail" || doc.active_tab.starts_with("mail-client:") {
        "inbox"
    } else if doc.active.is_empty() {
        current
    } else {
        &doc.active
    };
    doc.screens
        .iter()
        .find(|s| s.id == active)
        .or_else(|| doc.screens.iter().find(|s| contains_screen(s, active)))
}

// Сервер может также прислать общий входящий ящик среди отдельных ящиков.
// Не повторяем глобальные переходы, но сохраняем уникальные вложенные пункты.
pub(super) fn children<'a>(
    roots: &[dsl::Screen],
    items: &'a [dsl::Screen],
) -> Vec<&'a dsl::Screen> {
    let mut result = Vec::new();
    for item in items {
        if roots.iter().any(|r| r.id == item.id) {
            result.extend(children(roots, &item.children));
        } else {
            result.push(item);
        }
    }
    result
}

pub(super) fn context<'a>(doc: &'a dsl::Document, current: &str) -> Option<&'a dsl::Screen> {
    if !doc.panel.is_empty() && doc.panel_kind != "mail" {
        return None;
    }
    section(doc, current).filter(|s| {
        s.add.is_some()
            || (s.id == "inbox"
                && (doc.tabs.len() > 1 || doc.toolbar_actions.iter().any(mail_menu::is_new)))
            || !children(&doc.screens, &s.children).is_empty()
    })
}

pub(super) fn workspace_visibility(preferred: bool, width: Pixels) -> Option<bool> {
    (width >= px(755.)).then_some(preferred)
}

impl Desk {
    pub(super) fn set_sidebar_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.sidebar_visible = visible;
        if let Err(e) = crate::link::save_value(&self.profile.data, KEY, visible.into()) {
            self.error = Some(format!("Не удалось сохранить вид меню. {e}"));
        }
        cx.notify();
    }

    pub(super) fn rail(
        &self,
        doc: &dsl::Document,
        visibility: Option<bool>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = visibility.unwrap_or(false);
        let short = self.short_nav;
        let hint = if shown {
            "Скрыть боковое меню"
        } else {
            "Показать боковое меню"
        };
        let toggle = Button::new("sidebar-toggle")
            .ghost()
            .size(px(32.))
            .icon(Icon::default().path("icons/menu.svg").size(px(19.)))
            .accessibility_label(hint)
            .tooltip(hint)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !shown && this.agenda.open && compact {
                    this.agenda.close();
                }
                this.set_sidebar_visible(!shown, cx);
            }));
        let (bell, ordered) = sidebar_order(&doc.screens);
        let selected = section(doc, &self.screen);
        let mut list = v_flex().items_center().gap(px(if short {1.} else {6.}));
        let mut foot = v_flex().flex_none().items_center().gap(px(if short {1.} else {6.})).child(self.theme_picker(cx));
        for scr in ordered.into_iter().chain(bell)
            .filter(|scr| scr.id != "vault" && self.can_navigate(&scr.id))
        {
            let target = scr.id.clone();
            let active = if self.local_vault_visible() {
                false
            } else if (self.code.open || self.openspec.open) && !self.centre_open {
                target == "tasks:personal~wiki"
            } else if self.centre_open {
                target == "settings"
            } else {
                selected.is_some_and(|s| s.id == target)
            };
            let title = if scr.badge.is_empty() {
                scr.title.clone()
            } else {
                format!("{} · {}", scr.title, scr.badge)
            };
            let act = Button::new(eid(format!("rail-{target}")))
                .ghost()
                .size(px(if short {30.} else {32.}))
                .icon(Icon::default().path(icon(&target)).size(px(18.))
                    .when(active, |i| i.text_color(c(pal::ACCENT))))
                .tooltip(s(&title))
                .accessibility_label(s(&title))
                .selected(active)
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.close_local_secrets(cx);
                    if this.centre_open {
                        this.hide_centre(win, cx);
                        if target == "settings" || target == this.screen {
                            return;
                        }
                    }
                    this.navigate(target.clone(), cx)
                }));
            let item = v_flex()
                .flex_none()
                .items_center()
                .child(act)
                .when(scr.id == "notifications", |el| {
                    el.child(text(&scr.badge, 11., pal::ACCENT).h(px(15.)).max_w(px(44.)).truncate())
                });
            if matches!(scr.id.as_str(), "settings" | "notifications") {
                foot = foot.child(item)
            } else {
                list = list.child(item)
            }
        }
        list = list.child(
            Button::new("rail-vault-local")
                .ghost()
                .size(px(if short {30.} else {32.}))
                .icon(Icon::default().path(icon("vault")).size(px(18.)))
                .selected(self.local_vault_visible())
                .tooltip("Хранилище · на этом Mac")
                .accessibility_label("Хранилище на этом Mac")
                .on_click(cx.listener(|this, _, win, cx| {
                    this.open_local_secrets(crate::api::LocalSecrets::Vault, win, cx)
                })),
        );
        if visibility.is_none()
            && !self.centre_open
            && doc.screen.starts_with("tasks:personal")
        {
            list = list.child(Button::new("rail-openspec").ghost()
                .size(px(if short {30.} else {32.}))
                .icon(Icon::default().path("icons/list-checks.svg").size(px(18.)))
                .tooltip("Замысел · все проекты").accessibility_label("Замысел · все проекты")
                .selected(self.openspec.open && self.openspec.all_projects)
                .on_click(cx.listener(|desk, _, _, cx| {
                    if !desk.busy && !(desk.openspec.open && desk.openspec.all_projects) {
                        desk.open_openspec(true, cx);
                    }
                })));
        }
        v_flex()
            .flex_none()
            .w(px(RAIL))
            .h_full()
            .bg(c(pal::MENU))
            .border_r_1()
            .border_color(c(pal::BORDER))
            .py(px(if short {5.} else {12.}))
            .items_center()
            .gap(px(if short {4.} else {12.}))
            .when_some(self.space_button(cx), |rail, button| rail.child(button))
            .child(if visibility.is_some() {
                toggle.into_any_element()
            } else {
                div().flex_none().h(px(32.)).into_any_element()
            })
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

#[cfg(test)]
mod tests {
    use super::{children, context, dsl, section};
    fn screen(id: &str, children: Vec<dsl::Screen>) -> dsl::Screen {
        dsl::Screen {
            id: id.into(),
            children,
            ..Default::default()
        }
    }
    fn leaf(id: &str) -> dsl::Screen {
        screen(id, vec![])
    }
    #[test]
    fn workspace_keeps_its_anchor_and_saved_visibility() {
        for screen in ["tasks:personal", "tasks:personal~hub:board", "tasks:personal~wiki:view:abc"] {
            let doc = dsl::Document {
                screen: screen.into(),
                screens: vec![leaf("tasks:personal~wiki"), leaf("inbox")],
                ..Default::default()
            };
            assert_eq!(section(&doc, screen).unwrap().id, "tasks:personal~wiki");
        }
        for saved in [true, false] {
            assert_eq!(super::workspace_visibility(saved, super::px(754.)), None);
            assert_eq!(super::workspace_visibility(saved, super::px(755.)), Some(saved));
        }
    }
    #[test]
    fn only_the_active_branch_supplies_links() {
        let doc = dsl::Document {
            screens: vec![
                screen("inbox", vec![leaf("inbox@a")]),
                screen("ask", vec![screen("my", vec![leaf("topic~1")])]),
                leaf("settings"),
            ],
            active: "topic~1".into(),
            ..Default::default()
        };
        let chosen = context(&doc, "inbox").unwrap();
        assert_eq!(chosen.id, "ask");
        assert_eq!(children(&doc.screens, &chosen.children)[0].id, "my");
        let setup = dsl::Document {
            active: "setup".into(),
            ..doc
        };
        assert!(context(&setup, "ask").is_none());
    }
    #[test]
    fn repeated_root_is_not_a_second_link_and_unique_nested_links_survive() {
        let mut doc = dsl::Document {
            screens: vec![
                screen(
                    "inbox",
                    vec![
                        leaf("inbox"),
                        leaf("inbox@a"),
                        leaf("inbox@b"),
                        screen("calendar", vec![leaf("nested")]),
                        leaf("notifications"),
                    ],
                ),
                leaf("calendar"),
                leaf("notifications"),
            ],
            panel_kind: "mail".into(),
            panel: vec![dsl::PanelItem::default()],
            active: "inbox@b".into(),
            ..Default::default()
        };
        let chosen = context(&doc, "inbox@b").unwrap();
        assert_eq!(chosen.id, "inbox");
        let ids = children(&doc.screens, &chosen.children)
            .into_iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["inbox@a", "inbox@b", "nested"]);
        doc.panel.clear();
        doc.panel_kind.clear();
        doc.active_tab = "mail-client:sent".into();
        assert_eq!(context(&doc, "mail-client:sent").unwrap().id, "inbox");
    }
    #[test]
    fn an_existing_panel_or_leaf_does_not_get_a_copy_of_the_rail() {
        let mut doc = dsl::Document {
            screens: vec![
                leaf("health"),
                screen("settings", vec![leaf("settings:behavior")]),
            ],
            active: "settings".into(),
            panel: vec![dsl::PanelItem::default()],
            panel_kind: "sections".into(),
            ..Default::default()
        };
        assert_eq!(section(&doc, "settings:behavior").unwrap().id, "settings");
        assert!(context(&doc, "settings:behavior").is_none());
        doc.panel.clear();
        doc.active = "health".into();
        assert!(context(&doc, "health").is_none());
    }
}
