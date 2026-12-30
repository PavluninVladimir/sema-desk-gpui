//! Только обзор Wiki. Поиск, чтение и редактор работают независимо.
use super::*;

pub(super) fn screen(id: &str) -> bool {
    id.split('@').next() == Some("tasks:personal~wiki")
}

pub(super) fn open(row: &dsl::Component) -> Option<&dsl::Action> {
    let [a] = row.actions.as_slice() else {
        return None;
    };
    (row.kind == "row"
        && !row.name().is_empty()
        && a.action == "$goto"
        && a.target.starts_with("tasks:personal~wiki:view:")
        && row.menu.is_empty()
        && row.selects.is_empty()
        && row.toggle.is_empty()
        && row.badges.is_empty()
        && row.badge.is_empty()
        && row.progress.is_none()
        && row.facts.is_empty()
        && row.text.is_empty())
    .then_some(a)
}

// В списке сервер уже свернул переносы строк в пробелы. Очищаем только
// отдельные маркеры заголовков, сохраняя #тег, ссылки и знаки в словах.
fn preview(text: &str) -> String {
    text.split_whitespace()
        .filter(|v| !(v.len() <= 6 && v.bytes().all(|b| b == b'#')))
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn heading(label: &str) -> &str {
    match label.rsplit_once(" · ") {
        Some((title, count)) if count.parse::<usize>().is_ok() => title,
        _ => label,
    }
}

impl Desk {
    pub(super) fn page_item(
        &self,
        row: &dsl::Component,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let action = open(row)?.clone();
        let page_id = action
            .target
            .strip_prefix("tasks:personal~wiki:view:")?
            .split('@')
            .next()?;
        let page = self
            .doc
            .as_ref()
            .and_then(|d| d.wiki.as_ref())
            .and_then(|w| w.pages.iter().find(|p| p.id == page_id));
        let favorite = page.map_or_else(|| row.name().starts_with("★ "), |p| p.favorite);
        let label = if favorite {
            row.name().strip_prefix("★ ").unwrap_or(row.name())
        } else {
            row.name()
        };
        let nested = page.map_or_else(|| label.starts_with("↳ "), |p| !p.parent.is_empty());
        let title = if nested {
            label.strip_prefix("↳ ").unwrap_or(label)
        } else {
            label
        };
        let snippet = preview(&row.caption);
        let (project, updated) = row.meta.rsplit_once(" · ").unwrap_or((&row.meta, ""));
        let mut heading = h_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .gap(px(12.))
            .child(
                text(title, 16., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(22.))
                    .flex_1()
                    .min_w_0(),
            );
        if !updated.is_empty() {
            heading = heading.child(
                text(updated, 13., pal::MUTED)
                    .line_height(px(22.))
                    .max_w(relative(0.42))
                    .text_right(),
            );
        }
        let mut body = v_flex().flex_1().min_w_0().gap(px(5.)).child(heading);
        if !snippet.is_empty() {
            body = body.child(
                text(&snippet, 14., pal::MUTED)
                    .line_height(px(20.))
                    .line_clamp(2)
                    .w_full()
                    .overflow_hidden(),
            );
        }
        if !project.is_empty() {
            let color = planner::color_sample(&row.tint).or_else(|| {
                self.doc
                    .as_ref()?
                    .panel
                    .iter()
                    .find(|p| p.group == "Проекты" && p.title == project)
                    .and_then(|p| planner::color_sample(&p.meta))
            });
            body = body.child(
                h_flex()
                    .w_full()
                    .gap(px(7.))
                    .items_center()
                    .child(
                        div().size(px(7.)).flex_none().rounded_full().bg(color
                            .map(rgb)
                            .map(Hsla::from)
                            .unwrap_or_else(|| c(pal::ACCENT))),
                    )
                    .child(
                        text(project, 13., pal::MUTED)
                            .min_w_0()
                            .line_height(px(18.)),
                    ),
            );
        }
        let marker = if favorite {
            text("★", 18., pal::WARN)
                .line_height(px(22.))
                .into_any_element()
        } else {
            Icon::default()
                .path("icons/files.svg")
                .size(px(17.))
                .text_color(c(pal::MUTED))
                .into_any_element()
        };
        let row = h_flex()
            .id(eid(format!("wiki-page-{path}")))
            .w_full()
            .min_w_0()
            .flex_none()
            .items_start()
            .gap(px(8.))
            .py(px(12.))
            .when(nested, |d| d.pl(px(18.)))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(
                div()
                    .w(px(30.))
                    .h(px(22.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(marker),
            )
            .child(body)
            .when(!self.busy, |d| {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .role(accesskit::Role::Link)
                    .aria_label(s(&format!(
                        "{} · {} · {} · {}",
                        action.label,
                        row.name(),
                        row.meta,
                        snippet
                    )))
                    .focus_visible(|d| d.bg(c(pal::ACCENT_BG)))
                    .hover(|d| d.bg(c(pal::ACCENT_BG).opacity(0.6)))
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.run(action.clone(), HashMap::new(), false, win, cx)
                    }))
            });
        Some(row.into_any_element())
    }
}
#[cfg(test)]
mod tests {
    use super::{heading, open, preview, screen};
    use crate::dsl::{Action, Component};
    #[test]
    fn wiki_list_only_cleans_markdown_markers() {
        assert_eq!(
            preview("## Порядок выпуска  ### План #метка C#"),
            "Порядок выпуска План #метка C#"
        );
        assert_eq!(
            preview("# Первая строка\n###### Вторая строка ##"),
            "Первая строка Вторая строка"
        );
        assert_eq!(
            preview("Ссылка https://example.org/#раздел"),
            "Ссылка https://example.org/#раздел"
        );
        assert_eq!(heading("Страницы · 12"), "Страницы");
        assert_eq!(heading("Страницы · Проект"), "Страницы · Проект");
    }
    #[test]
    fn wiki_list_is_scoped_to_plain_page_links() {
        assert!(screen("tasks:personal~wiki"));
        assert!(screen("tasks:personal~wiki@ABC"));
        assert!(!screen("tasks:personal~wiki:edit:ABC"));
        assert!(!screen("tasks:personal~wiki:view:ABC@DEF"));
        let mut row = Component {
            kind: "row".into(),
            subtitle: "План".into(),
            actions: vec![Action {
                action: "$goto".into(),
                target: "tasks:personal~wiki:view:ABC@DEF".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            open(&row).unwrap().target,
            "tasks:personal~wiki:view:ABC@DEF"
        );
        row.actions.push(Action::default());
        assert!(open(&row).is_none());
    }
}
