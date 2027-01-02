use super::*;
use diagrams::draw_edit::{self, Edit};
use serde::Deserialize;

#[derive(Default)]
pub(in crate::view::wiki) struct ProposalState {
    serial: u64,
    request: Option<Request>,
    pending: bool,
    problem: Option<String>,
    proposal: Option<Proposal>,
}

impl ProposalState {
    pub(in crate::view::wiki) fn clear(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Self::default()
        };
    }
}

struct Request {
    page: String,
    version: i64,
    diagram: String,
    object: Option<String>,
    raw: String,
    code: std::ops::Range<usize>,
}

impl Request {
    fn for_panel(&self, page: &WikiPage, diagram: &str, object: Option<&str>) -> bool {
        self.page == page.id && self.diagram == diagram && self.object.as_deref() == object
    }

    fn current(&self, page: &WikiPage, block: &diagrams::Block) -> bool {
        page.version == self.version
            && block.kind == diagrams::Kind::Draw
            && block.code == self.code
            && page.body.get(self.code.clone()) == Some(self.raw.as_str())
    }
}

struct Proposal {
    summary: String,
    code: String,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    text: String,
    #[serde(default)]
    status: String,
}

fn context(raw: &str, object: Option<&str>, comment: &str) -> Result<String, String> {
    let cells = match diagrams::native_proposal_cells(raw)? {
        Some(cells) => cells,
        None => legacy_cells(raw)?,
    };
    if cells.len() > 200 || object.is_some_and(|id| !cells.iter().any(|cell| cell["id"] == id)) {
        return Err("Не удалось собрать список объектов для предложения.".into());
    }
    let body =
        serde_json::json!({"comment": comment, "object": object.unwrap_or(""), "cells": cells})
            .to_string();
    if body.chars().count() > 16000 {
        return Err("Схема слишком велика для предложения по этому замечанию.".into());
    }
    Ok(body)
}

fn legacy_cells(raw: &str) -> Result<Vec<serde_json::Value>, String> {
    let source = diagrams::expanded_legacy_diagram(raw)?;
    let xml = roxmltree::Document::parse(&source)
        .map_err(|_| "Схема недоступна для анализа.".to_string())?;
    let model = xml.root_element();
    let mut cells = Vec::new();
    for cell in model
        .descendants()
        .filter(|node| node.has_tag_name("mxCell"))
    {
        let kind = if cell.attribute("vertex") == Some("1") {
            "vertex"
        } else if cell.attribute("edge") == Some("1") {
            "edge"
        } else {
            continue;
        };
        let id = cell.attribute("id").or_else(|| {
            cell.parent_element()
                .filter(|node| node.has_tag_name("object") || node.has_tag_name("UserObject"))
                .and_then(|node| node.attribute("id"))
        });
        let Some(id) = id else { continue };
        let label = cell
            .attribute("value")
            .or_else(|| {
                cell.parent_element()
                    .and_then(|node| node.attribute("label"))
            })
            .unwrap_or("");
        let geometry = cell.children().find(|node| node.has_tag_name("mxGeometry"));
        let coordinate = |key| {
            geometry
                .and_then(|node| node.attribute(key))
                .and_then(|v| v.parse::<f32>().ok())
        };
        cells.push(serde_json::json!({
            "id": id, "kind": kind, "label": label.chars().take(400).collect::<String>(),
            "source": cell.attribute("source").unwrap_or(""),
            "target": cell.attribute("target").unwrap_or(""),
            "x": coordinate("x"), "y": coordinate("y"),
        }));
    }
    Ok(cells)
}

fn proposed(raw: &str, answer: Answer) -> Result<Proposal, String> {
    if !answer.status.is_empty() {
        return Err(if answer.status == "Операция недоступна." {
            "Этот профиль ещё не поддерживает предложения правок схемы.".into()
        } else {
            answer.status
        });
    }
    let edit = serde_json::from_str::<Option<Edit>>(&answer.text)
        .map_err(|_| "Сёма не вернул допустимую операцию для схемы.".to_string())?
        .ok_or("Сёма не нашёл правку по этому замечанию.")?;
    let summary = match &edit {
        Edit::Add { x, y, label } => format!("Добавить «{label}» в точке ({x}, {y})"),
        Edit::Rename { id, label } => format!("Переименовать объект {id} в «{label}»"),
        Edit::Move { id, x, y } => format!("Переместить объект {id} в точку ({x}, {y})"),
        Edit::Link {
            source,
            target,
            label,
        } => format!("Соединить {source} → {target}: «{label}»"),
    };
    let source = diagrams::native_diagram_source(raw)?;
    let code = draw_edit::apply(&source, edit)?;
    if serde_json::from_str::<serde_json::Value>(&code).ok()
        == serde_json::from_str::<serde_json::Value>(&source).ok()
    {
        return Err("Схема уже соответствует предложению.".into());
    }
    Ok(Proposal { summary, code })
}

impl Desk {
    pub(in crate::view::wiki) fn request_diagram_proposal(
        &mut self,
        page: &WikiPage,
        block: &diagrams::Block,
        diagram_id: &str,
        cell_id: Option<&str>,
        comment: &str,
        cx: &mut Context<Self>,
    ) {
        let (Some(client), Some(raw)) = (self.client.clone(), page.body.get(block.code.clone()))
        else {
            return;
        };
        if block.kind != diagrams::Kind::Draw
            || page.version <= 0
            || diagram_id.is_empty()
            || self.busy
        {
            return;
        }
        let state = &mut self.wiki.diagram_proposal;
        state.clear();
        state.request = Some(Request {
            page: page.id.clone(),
            version: page.version,
            diagram: diagram_id.into(),
            object: cell_id.map(str::to_owned),
            raw: raw.into(),
            code: block.code.clone(),
        });
        let comment = comment.trim();
        if comment.is_empty() || comment.chars().count() > 2000 {
            state.problem = Some("Выберите замечание длиной от 1 до 2 000 знаков.".into());
            cx.notify();
            return;
        }
        let body = match context(raw, cell_id, comment) {
            Ok(body) => body,
            Err(error) => {
                state.problem = Some(error);
                cx.notify();
                return;
            }
        };
        let screen = self.screen.clone();
        let request =
            serde_json::json!({"screen":screen,"op":"wiki_diagram_edit","fields":{"body":body}});
        let serial = state.serial;
        state.pending = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_executor().spawn(async move { client.assist::<Answer>(&request) }).await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.wiki.diagram_proposal;
                if this.screen != screen || state.serial != serial {
                    return;
                }
                state.pending = false;
                let Some(snapshot) = state.request.as_ref() else { return };
                match answer.map_err(|_| "Не удалось получить предложение. Проверьте соединение и поддержку редактора этим профилем.".to_string())
                    .and_then(|answer| proposed(&snapshot.raw, answer))
                {
                    Ok(proposal) => state.proposal = Some(proposal),
                    Err(error) => state.problem = Some(error),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(in crate::view::wiki) fn diagram_proposal_panel(
        &self,
        page: &WikiPage,
        block: &diagrams::Block,
        diagram_id: &str,
        cell_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = &self.wiki.diagram_proposal;
        let request = state
            .request
            .as_ref()
            .filter(|request| request.for_panel(page, diagram_id, cell_id))?;
        let current = request.current(page, block);
        let mut panel = v_flex()
            .gap(px(5.))
            .child(text("Предложение Сёмы", 14., pal::TEXT))
            .child(
                Button::new("discard-diagram-proposal")
                    .small()
                    .ghost()
                    .label("Закрыть")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.diagram_proposal.clear();
                        cx.notify();
                    })),
            );
        if !current {
            panel = panel.child(text(
                "Схема изменилась. Запросите новое предложение.",
                13.,
                pal::MUTED,
            ));
        } else if state.pending {
            panel = panel.child(text("Сёма готовит предложение…", 13., pal::MUTED));
        } else if let Some(error) = &state.problem {
            panel = panel.child(text(error, 13., pal::MUTED));
        } else if let Some(proposal) = &state.proposal {
            if let Some(preview) = self.proposed_draw_preview(&proposal.code, block.code.start, cx)
            {
                panel = panel.child(preview);
            }
            let page = page.clone();
            let block = block.clone();
            let serial = state.serial;
            panel = panel.child(text(&proposal.summary, 13., pal::TEXT))
                .when(diagrams::has_notation_source(&request.raw), |panel| {
                    panel.child(text(
                        "После применения этой правки схема откроется в режиме JSON. Текстовый исходник сохранится в предыдущей версии страницы.",
                        12., pal::MUTED,
                    ).whitespace_normal())
                })
                .child(
                Button::new("apply-diagram-proposal")
                    .small()
                    .primary()
                    .label("Применить")
                    .disabled(
                        self.busy
                            || self.wiki.editor.as_ref().is_some_and(|editor| {
                                editor.dirty || editor.saving || editor.recovery.is_some()
                            }),
                    )
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.apply_diagram_proposal(&page, &block, serial, win, cx)
                    })),
            );
        }
        Some(panel.into_any_element())
    }

    fn apply_diagram_proposal(
        &mut self,
        rendered: &WikiPage,
        block: &diagrams::Block,
        serial: u64,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self
                .wiki
                .editor
                .as_ref()
                .is_some_and(|editor| editor.dirty || editor.saving || editor.recovery.is_some())
        {
            return;
        }
        let state = &mut self.wiki.diagram_proposal;
        if state.serial != serial {
            return;
        }
        let (Some(request), Some(proposal)) = (&state.request, &state.proposal) else {
            return;
        };
        let page = if let Some(editor) = &self.wiki.editor {
            Some(editor.snapshot(cx))
        } else {
            self.doc
                .as_ref()
                .and_then(|doc| doc.wiki.as_ref())
                .and_then(|wiki| {
                    if wiki.current.id == rendered.id {
                        Some(&wiki.current)
                    } else {
                        wiki.pages.iter().find(|page| page.id == rendered.id)
                    }
                })
                .cloned()
        };
        let Some(mut page) =
            page.filter(|page| page.id == rendered.id && request.current(page, block))
        else {
            state.problem = Some("Схема изменилась. Запросите новое предложение.".into());
            state.proposal = None;
            cx.notify();
            return;
        };
        let Some(next) =
            draw_edit::replace_diagram(&page.body, block, &request.raw, &proposal.code)
        else {
            state.problem = Some("Предложение изменяет границы блока схемы.".into());
            state.proposal = None;
            cx.notify();
            return;
        };
        let original_len = page.body.len();
        page.body = next;
        state.clear();
        if let Some(editor) = &self.wiki.editor {
            editor.body.update(cx, |body, cx| {
                body.set_selections(vec![(0..original_len, false)], cx);
                body.replace(page.body, win, cx);
            });
            self.wiki_changed(cx);
            return;
        }
        self.post(
            dsl::Action {
                action: "desk_wiki_save".into(),
                target: format!("{}~{}", page.id, page.version),
                ..Default::default()
            },
            params(&page),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Request, WikiPage, context, diagrams, proposed};

    const SOURCE: &str = r#"<mxfile><diagram id="d"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" parent="1" value="Одинаково" vertex="1"><mxGeometry x="10" y="12" width="80" height="40" as="geometry"/></mxCell><mxCell id="b" parent="1" value="Одинаково" vertex="1"><mxGeometry x="15" y="12" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

    #[test]
    fn typed_proposal_edits_only_the_referenced_object() {
        let data = context(SOURCE, Some("b"), "Переименовать второй").unwrap();
        let data: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(data["object"], "b");
        assert_eq!(data["cells"].as_array().unwrap().len(), 2);
        let answer = Answer {
            text: r#"{"operation":"rename","id":"b","label":"Новое"}"#.into(),
            status: String::new(),
        };
        let proposal = proposed(SOURCE, answer).ok().unwrap();
        let data = context(&proposal.code, Some("b"), "Проверка").unwrap();
        let data: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(data["cells"][0]["label"], "Одинаково");
        assert_eq!(data["cells"][1]["label"], "Новое");
    }

    #[test]
    fn native_context_omits_visual_details_and_applies_typed_proposal() {
        let source = r#"{"version":1,"id":"d","blocks":[{"id":"a","text":"Старое","x":10,"y":12,"shape":"rectangle"}],"links":[]}"#;
        let data = context(source, Some("a"), "Уточнить").unwrap();
        assert!(!data.contains("shape"));
        let proposal = proposed(
            source,
            Answer {
                text: r#"{"operation":"rename","id":"a","label":"Новое"}"#.into(),
                status: String::new(),
            },
        )
        .unwrap();
        assert!(
            context(&proposal.code, Some("a"), "Проверка")
                .unwrap()
                .contains("Новое")
        );
    }

    #[test]
    fn command_and_extra_fields_are_rejected() {
        for raw in [
            r#"{"operation":"shell","command":"anything"}"#,
            r#"{"operation":"rename","id":"b","label":"Новое","command":"anything"}"#,
            r#"{"operation":"rename","id":"missing","label":"Новое"}"#,
            "null",
        ] {
            assert!(
                proposed(
                    SOURCE,
                    Answer {
                        text: raw.into(),
                        status: String::new()
                    }
                )
                .is_err()
            );
        }
    }

    #[test]
    fn version_and_source_must_match_before_apply() {
        let mut page = WikiPage {
            id: "p".into(),
            version: 3,
            body: format!("```drawio\n{SOURCE}\n```"),
            ..Default::default()
        };
        let block = diagrams::blocks(&page.body).remove(0);
        let request = Request {
            page: "p".into(),
            version: 3,
            diagram: "d".into(),
            object: Some("b".into()),
            raw: SOURCE.into(),
            code: block.code.clone(),
        };
        assert!(request.current(&page, &block));
        page.version += 1;
        assert!(!request.current(&page, &block));
        page.version -= 1;
        page.body = page.body.replace("Одинаково", "Изменено");
        assert!(!request.current(&page, &block));
    }
}
