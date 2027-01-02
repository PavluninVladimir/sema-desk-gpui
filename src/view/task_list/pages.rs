//! Список страниц Вики.
use super::*;

pub(super) fn screen(id: &str) -> bool {
    id.split('@').next() == Some("tasks:personal~wiki")
}

pub(super) fn open(row: &dsl::Component) -> Option<&dsl::Action> {
    let [a, rest @ ..] = row.actions.as_slice() else {
        return None;
    };
    let mut additional = rest.iter().chain(&row.menu);
    let known = additional
        .next()
        .is_none_or(|delete| delete.action == "desk_wiki_delete" && !delete.confirm.is_empty());
    (known
        && additional.next().is_none()
        && row.kind == "row"
        && !row.name().is_empty()
        && a.action == "$goto"
        && a.target.starts_with("tasks:personal~wiki:view:")
        && row.selects.is_empty()
        && row.toggle.is_empty()
        && row.badges.is_empty()
        && row.badge.is_empty()
        && row.progress.is_none()
        && row.facts.is_empty()
        && row.text.is_empty())
    .then_some(a)
}

fn preview(text: &str) -> String {
    // Сервер сворачивает переносы до передачи списка. Маркеры заголовков
    // могут оказаться в середине строки, а конец выделения — после обрезки.
    let cleaned = text
        .split_whitespace()
        .filter(|v| !(v.len() <= 6 && v.bytes().all(|b| b == b'#')))
        .collect::<Vec<_>>()
        .join(" ");
    let plain = markdown::to_mdast(&cleaned, &markdown::ParseOptions::gfm())
        .map_or_else(|_| cleaned.clone(), |node| node.to_string());
    plain.replace("**", "")
}

fn delete_action(row: &dsl::Component, page: Option<&dsl::WikiPage>) -> Option<dsl::Action> {
    row.actions
        .iter()
        .chain(&row.menu)
        .find(|a| a.action == "desk_wiki_delete" && !a.confirm.is_empty())
        .cloned()
        .or_else(|| page.filter(|p| p.version > 0).map(wiki::delete_page_action))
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
        let mut body = v_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(5.))
            .child(
                text(title, 16., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(22.))
                    .w_full()
                    .min_w_0()
                    .truncate(),
            );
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
                            .line_height(px(18.))
                            .truncate(),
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
        let link = h_flex()
            .id(eid(format!("wiki-page-{path}")))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_start()
            .gap(px(8.))
            .py(px(12.))
            .when(nested, |d| d.pl(px(18.)))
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
            .child(
                text(updated, 13., pal::MUTED)
                    .w(px(130.))
                    .flex_none()
                    .line_height(px(22.))
                    .text_right()
                    .truncate(),
            )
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
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.run(action.clone(), HashMap::new(), false, win, cx)
                    }))
            });
        let delete = delete_action(row, page);
        let unavailable = delete.is_none();
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_none()
                .items_start()
                .gap(px(8.))
                .border_b_1()
                .border_color(c(pal::BORDER))
                .id(eid(format!("wiki-item-{path}")))
                .role(accesskit::Role::ListItem)
                .when(!self.busy, |d| {
                    d.hover(|d| d.bg(c(pal::ACCENT_BG).opacity(0.6)))
                })
                .child(link)
                .child(
                    div()
                        .w(px(32.))
                        .flex_none()
                        .mt(px(7.))
                        .flex()
                        .justify_center()
                        .child(self.wiki_delete_control(
                            format!("wiki-delete-{path}"),
                            delete.unwrap_or_default(),
                            unavailable,
                            cx,
                        )),
                )
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{delete_action, heading, open, preview, screen};
    use crate::dsl::{Action, Component, WikiPage};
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
        assert_eq!(
            preview("**Правила** и *примеры* [ссылка](https://example.org)"),
            "Правила и примеры ссылка"
        );
        assert_eq!(
            preview("Введение **обрезанный текст…"),
            "Введение обрезанный текст…"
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
        row.actions.push(Action {
            action: "desk_wiki_delete".into(),
            confirm: "Удалить страницу?".into(),
            ..Default::default()
        });
        assert!(open(&row).is_some());
        row.menu.push(row.actions.pop().unwrap());
        assert!(open(&row).is_some());
        assert!(delete_action(&row, None).is_some());
        row.menu[0].confirm.clear();
        assert!(open(&row).is_none());
    }

    #[test]
    fn wiki_list_uses_page_version_when_server_omits_delete_action() {
        let row = Component::default();
        let mut page = WikiPage {
            id: "ABC".into(),
            title: "План".into(),
            ..Default::default()
        };
        assert!(delete_action(&row, Some(&page)).is_none());
        page.version = 2;
        let action = delete_action(&row, Some(&page)).unwrap();
        assert_eq!(action.action, "desk_wiki_delete");
        assert_eq!(action.target, "2~ABC");
        assert!(action.confirm.contains("План"));
    }
}
