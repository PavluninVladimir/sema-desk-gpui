use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

fn task_target(page: &WikiPage) -> Option<String> {
    let safe = |id: &str| {
        id.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    };
    if page.id.is_empty() || !safe(&page.id) || !safe(&page.project) {
        return None;
    }
    Some(format!(
        "tasks:personal~new:page:{}{}",
        page.id,
        scope(&page.project)
    ))
}

// Текущий API требует непустой object. NUL допустим в JSON, но невозможен
// в XML-идентификаторе, поэтому метка всей схемы не совпадёт с узлом.
const WHOLE_DIAGRAM: &str = "\0sema:diagram";

fn task_details(page: &WikiPage, diagram: &str, cell: Option<&str>) -> String {
    // JSON экранирует пользовательские идентификаторы и сохраняет их точное значение.
    let reference = serde_json::json!({"page": page.id, "diagram": diagram, "object": cell.unwrap_or(WHOLE_DIAGRAM)});
    let title: String = page
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect();
    let subject = if cell.is_some() {
        "Объект схемы"
    } else {
        "Схема"
    };
    format!("{subject} на странице «{title}»\n\nСвязь со схемой\n{reference}")
}

#[derive(serde::Deserialize)]
struct DiagramReference {
    page: String,
    diagram: String,
    object: String,
}

fn row_task(
    row: &dsl::Component,
    page: &str,
    diagram: &str,
    cell: Option<&str>,
) -> Option<(String, String)> {
    let (task, encoded) = row.id.strip_prefix("diagram-task:")?.split_once(':')?;
    if task.is_empty() || row.kind != "row" || row.subtitle.is_empty() {
        return None;
    }
    let data = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let reference: DiagramReference = serde_json::from_slice(&data).ok()?;
    if reference.page != page
        || reference.diagram != diagram
        || reference.object != cell.unwrap_or(WHOLE_DIAGRAM)
        || !row.actions.iter().any(|a| {
            a.action == "$goto" && a.target.strip_prefix("tasks:personal~edit:") == Some(task)
        })
    {
        return None;
    }
    Some((task.to_owned(), row.subtitle.clone()))
}

impl Desk {
    pub(in crate::view::wiki) fn linked_diagram_tasks(
        &self,
        page: &WikiPage,
        diagram: &str,
        cell: Option<&str>,
    ) -> Vec<(String, String)> {
        let Some(doc) = self.doc.as_ref() else {
            return Vec::new();
        };
        doc.components
            .iter()
            .filter_map(|row| row_task(row, &page.id, diagram, cell))
            .collect()
    }

    pub(in crate::view::wiki) fn create_diagram_task(
        &mut self,
        page: &WikiPage,
        diagram_id: &str,
        cell_id: Option<&str>,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = task_target(page) else {
            self.error = Some("Сначала сохраните страницу схемы.".into());
            cx.notify();
            return;
        };
        if page.version <= 0
            || diagram_id.is_empty()
            || cell_id.is_some_and(|id| id.is_empty() || id.contains('\0'))
            || self.busy
            || self.client.is_none()
        {
            return;
        }
        let label: String = label
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(180)
            .collect();
        let title = if label.is_empty() {
            if cell_id.is_some() {
                "Проверить объект схемы".into()
            } else {
                "Проверить схему".into()
            }
        } else {
            format!("Проверить: {label}")
        };
        self.capture_draft = Some(crate::view::task_capture::Draft::linked(
            target.clone(),
            title,
            page.project.clone(),
            task_details(page, diagram_id, cell_id),
        ));
        self.navigate(target, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{URL_SAFE_NO_PAD, WHOLE_DIAGRAM, WikiPage, row_task, task_details, task_target};
    use base64::Engine as _;

    #[test]
    fn same_label_object_ids_stay_distinct() {
        let p = WikiPage {
            id: "page-1".into(),
            project: "project-2".into(),
            ..Default::default()
        };
        assert_eq!(
            task_target(&p).as_deref(),
            Some("tasks:personal~new:page:page-1@project-2")
        );
        assert_ne!(
            task_details(&p, "d", Some("first")),
            task_details(&p, "d", Some("second"))
        );
        assert!(task_details(&p, "d", Some("a\nb")).contains(r#""object":"a\nb""#));
    }

    #[test]
    fn linked_rows_match_page_diagram_and_cell() {
        let marker = URL_SAFE_NO_PAD.encode(br#"{"page":"p","diagram":"d","object":"cell-B"}"#);
        let row: crate::dsl::Component = serde_json::from_value(serde_json::json!({
            "type": "row",
            "id": format!("diagram-task:t:{marker}"),
            "subtitle": "Проверить",
            "actions": [{"action": "$goto", "target": "tasks:personal~edit:t"}]
        }))
        .unwrap();
        assert_eq!(
            row_task(&row, "p", "d", Some("cell-B")),
            Some(("t".into(), "Проверить".into()))
        );
        assert_eq!(row_task(&row, "p", "d", Some("cell-A")), None);
        assert_eq!(row_task(&row, "other", "d", Some("cell-B")), None);
        assert_eq!(row_task(&row, "p", "other", Some("cell-B")), None);
    }

    #[test]
    fn background_task_uses_nonempty_reference_and_is_only_visible_on_the_diagram() {
        let p = WikiPage {
            id: "p".into(),
            title: "Схема".into(),
            ..Default::default()
        };
        let details = task_details(&p, "d", None);
        let reference = details.lines().last().unwrap();
        let data: serde_json::Value = serde_json::from_str(reference).unwrap();
        assert_eq!(data["object"], WHOLE_DIAGRAM);
        let marker = URL_SAFE_NO_PAD.encode(reference);
        let row: crate::dsl::Component = serde_json::from_value(serde_json::json!({
            "type": "row",
            "id": format!("diagram-task:t:{marker}"),
            "subtitle": "Проверить схему",
            "actions": [{"action": "$goto", "target": "tasks:personal~edit:t"}]
        }))
        .unwrap();
        assert_eq!(
            row_task(&row, "p", "d", None),
            Some(("t".into(), "Проверить схему".into()))
        );
        assert_eq!(row_task(&row, "p", "d", Some("cell-A")), None);
        assert_eq!(row_task(&row, "p", "other", None), None);
        assert_eq!(row_task(&row, "other", "d", None), None);
    }
}
