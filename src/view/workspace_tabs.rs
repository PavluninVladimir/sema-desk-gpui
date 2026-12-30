//! Главное меню рабочей области и отдельный выбор статуса в задачах.
//! Сервер задаёт набор доступных адресов. Не конструируем ссылок сами.
use super::*;

const ROOT: &str = "tasks:personal";
const TITLES: [&str; 7] = [
    "Вики",
    "Задачи",
    "Список",
    "Доска",
    "Календарь",
    "Доступ",
    "Проект",
];
const STATES: [&str; 3] = ["Открытые", "В работе", "Выполненные"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Main(usize),
    Status(usize),
}

// Для классификации достаточно раздела. В переходе используются полные ID,
// включая сохранённый сервером фильтр, дату и суффикс проекта.
fn tab(id: &str) -> Option<Tab> {
    let path = id.split('@').next()?.strip_prefix(ROOT)?;
    match path {
        "~wiki" => Some(Tab::Main(0)),
        "" => Some(Tab::Status(0)),
        "~working" => Some(Tab::Status(1)),
        "~done" => Some(Tab::Status(2)),
        "~hub:access" => Some(Tab::Main(5)),
        "~hub:summary" => Some(Tab::Main(6)),
        _ => match path.strip_prefix("~hub:")?.split(':').next()? {
            "list" => Some(Tab::Main(2)),
            "board" => Some(Tab::Main(3)),
            "calendar" => Some(Tab::Main(4)),
            _ => None,
        },
    }
}

struct Rows {
    primary: Vec<dsl::Filter>,
    states: Vec<dsl::Filter>,
    active: String,
}

fn rows(doc: &dsl::Document) -> Option<Rows> {
    let base = doc.screen.split('@').next()?;
    if doc.tabs.is_empty() || !(base == ROOT || base.starts_with("tasks:personal~")) {
        return None;
    }
    let mut primary: [Option<dsl::Filter>; TITLES.len()] = Default::default();
    let mut states: [Option<dsl::Filter>; STATES.len()] = Default::default();
    for item in &doc.tabs {
        let (slot, title) = match tab(&item.id)? {
            Tab::Main(i) => (&mut primary[i], TITLES[i]),
            Tab::Status(i) => (&mut states[i], STATES[i]),
        };
        // Не теряем специфичные для будущих версий сервера команды.
        if slot.is_some() {
            return None;
        }
        let mut link = item.clone();
        link.title = title.into();
        *slot = Some(link);
    }
    let active = if doc.tabs.iter().any(|t| t.id == doc.screen) {
        doc.screen.clone()
    } else {
        doc.active_tab.clone()
    };
    let mut states: Vec<_> = states.into_iter().flatten().collect();
    let on_tasks = matches!(tab(&doc.screen), Some(Tab::Status(_)));
    if let Some(selected) = states
        .iter()
        .find(|t| t.id == active)
        .or_else(|| states.first())
    {
        let mut link = selected.clone();
        link.title = TITLES[1].into();
        if on_tasks {
            // Счётчик статуса относится только к нижнему ряду.
            link.badge.clear();
            link.level.clear();
        }
        primary[1] = Some(link);
    }
    if !on_tasks {
        // Это самостоятельный переход на экран задач. Не скрываем фильтры,
        // которые сервер мог добавить на другом экране.
        if states.len() > 1 {
            return None;
        }
        states.clear();
    }
    Some(Rows {
        primary: primary.into_iter().flatten().collect(),
        states,
        active,
    })
}

impl Desk {
    pub(super) fn workspace_tabs(
        &self,
        doc: &dsl::Document,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Rows {
            primary,
            states,
            active,
        } = rows(doc)?;
        let mut strip = v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(9.))
            .child(self.tabs(&primary, &active, "workspace-tab", false, cx));
        if !states.is_empty() {
            let mut filters = h_flex().w_full().min_w_0().flex_wrap().gap(px(5.));
            for (i, t) in states.into_iter().enumerate() {
                let selected = t.id == active;
                let label = if t.badge.is_empty() {
                    t.title.clone()
                } else {
                    format!("{} · {}", t.title, t.badge)
                };
                let mut control = h_flex()
                    .id(eid(format!("task-state-{i}")))
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .gap(px(6.))
                    .items_center()
                    .flex_none()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(if selected { pal::ACCENT } else { pal::MUTED }))
                    .role(accesskit::Role::Tab)
                    .aria_label(s(&label))
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(true)
                    .when(selected, |d| d.bg(c(pal::ACCENT_BG)))
                    .when(!selected, |d| {
                        d.cursor_pointer().hover(|d| d.bg(c(pal::SURFACE)))
                    })
                    .focus_visible(|d| d.underline())
                    .child(s(&t.title));
                if !t.badge.is_empty() {
                    control = control.child(capsule(&t.badge, &t.level))
                }
                let address = t.id;
                filters = filters.child(control.on_click(cx.listener(move |desk, _, _, cx| {
                    if !selected && !desk.busy {
                        desk.navigate(address.clone(), cx)
                    }
                })));
            }
            strip = strip.child(filters)
        }
        Some(strip.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{ROOT, STATES, TITLES, rows};
    use crate::dsl::{Document, Filter};

    fn document(current: &str, links: &[&str]) -> Document {
        Document {
            screen: format!("{ROOT}{current}"),
            active_tab: format!("{ROOT}{current}"),
            tabs: links
                .iter()
                .map(|suffix| Filter {
                    id: format!("{ROOT}{suffix}"),
                    title: "Старое название".into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn workspace_tabs_task_status_is_separate_and_keeps_scope() {
        let mut doc = document(
            "~working@P",
            &[
                "~hub:summary@P",
                "~done@P",
                "~hub:board@P",
                "~hub:list@P",
                "~wiki@P",
                "~working@P",
                "~hub:access@P",
                "@P",
                "~hub:calendar@P",
            ],
        );
        doc.tabs[5].badge = "17".into();
        doc.tabs[5].level = "warn".into();
        let r = rows(&doc).unwrap();
        assert_eq!(
            r.primary
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            TITLES
        );
        assert_eq!(
            r.states
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            STATES
        );
        assert_eq!(r.primary[1].id, r.active);
        assert_eq!(r.states[1].id, r.active);
        assert!(r.primary[1].badge.is_empty());
        assert_eq!(
            (&r.states[1].badge[..], &r.states[1].level[..]),
            ("17", "warn")
        );
        assert!(
            r.states
                .iter()
                .chain(&r.primary)
                .all(|t| doc.tabs.iter().any(|item| item.id == t.id))
        );
        assert_eq!(doc.tabs[5].title, "Старое название");
    }
    #[test]
    fn workspace_tabs_preserve_filter_tokens_and_server_permissions() {
        let doc = document(
            "~hub:calendar:ABC-1@P",
            &[
                "~hub:calendar:ABC-1@P",
                "~hub:list:ABC-1@P",
                "~wiki@P",
                "@P",
            ],
        );
        let r = rows(&doc).unwrap();
        assert!(r.states.is_empty());
        assert_eq!(
            r.primary
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["Вики", "Задачи", "Список", "Календарь"]
        );
        assert_eq!(r.primary[2].id, doc.tabs[1].id);
        assert_eq!(r.primary[3].id, doc.screen);
        let restricted = rows(&document("~done", &["~wiki", "~done"])).unwrap();
        assert_eq!(restricted.states.len(), 1);
        assert_eq!(restricted.primary[1].id, "tasks:personal~done");
        assert!(
            rows(&document("~wiki", &["~wiki", ""]))
                .unwrap()
                .states
                .is_empty()
        );
    }
    #[test]
    fn workspace_tabs_leave_other_panels_and_unknown_options_untouched() {
        assert!(rows(&document("~wiki", &["~wiki", "~new-kind"])).is_none());
        assert!(rows(&document("", &["~wiki", "~wiki"])).is_none());
        assert!(rows(&document("", &[])).is_none());
        let mut mail = document("", &["~wiki", ""]);
        mail.screen = "inbox".into();
        assert!(rows(&mail).is_none());
    }
}
