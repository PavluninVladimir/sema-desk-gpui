use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use diagrams::Kind;
pub(in crate::view) const GALLERY: &str = "tasks:personal~wiki:diagrams";

// Number blocks before filtering, using their position in the source page.
// The index may contain formats not supported by this Desk version.
fn block_numbers(entries: &[dsl::DiagramEntry]) -> HashMap<(&str, usize), usize> {
    let mut pages: HashMap<&str, Vec<usize>> = HashMap::new();
    for entry in entries
        .iter()
        .filter(|e| Kind::resolve(&e.language).is_some())
    {
        pages.entry(&entry.page_id).or_default().push(entry.offset);
    }
    let mut numbers = HashMap::new();
    for (id, mut offsets) in pages {
        if offsets.len() < 2 {
            continue;
        }
        offsets.sort_unstable();
        for (i, offset) in offsets.into_iter().enumerate() {
            numbers.insert((id, offset), i + 1);
        }
    }
    numbers
}

const REMOVED: &str = "Схема удалена. Страница оставлена в Вики.";
const CONFLICT: &str = "Страница или положение схемы изменились. Обновите список схем.";

#[derive(serde::Deserialize)]
struct TaskRef {
    page: String,
    diagram: String,
}

fn has_task_reference(rows: &[dsl::Component], page: &str, diagram: Option<&str>) -> bool {
    rows.iter()
        .filter_map(|row| row.id.strip_prefix("diagram-task:"))
        .any(|value| {
            let reference = value
                .split_once(':')
                .and_then(|(_, data)| URL_SAFE_NO_PAD.decode(data).ok())
                .and_then(|bytes| serde_json::from_slice::<TaskRef>(&bytes).ok());
            reference
                .is_none_or(|ref_| ref_.page == page && diagram.is_none_or(|id| id == ref_.diagram))
        })
}

fn block_diagram_id(kind: Kind, source: &str) -> Option<String> {
    if kind != Kind::Draw {
        return None;
    }
    let source = source.trim();
    if source.starts_with('{') {
        return serde_json::from_str::<serde_json::Value>(source)
            .ok()?
            .get("id")?
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
    }
    let doc = roxmltree::Document::parse(source).ok()?;
    let mut ids = doc
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("diagram"));
    let first = ids.next()?;
    if ids.next().is_some() {
        return None;
    }
    first
        .attribute("id")
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn explicitly_closed(source: &str) -> bool {
    let Some((head, body)) = source.split_once('\n') else {
        return false;
    };
    let head = head.trim_start();
    let Some(marker @ ('`' | '~')) = head.chars().next() else {
        return false;
    };
    let width = head.chars().take_while(|ch| *ch == marker).count();
    let end = body.lines().last().unwrap_or("").trim();
    width >= 3 && end.len() >= width && end.chars().all(|ch| ch == marker)
}

fn without_diagram(
    entry: &dsl::DiagramEntry,
    page: &WikiPage,
    rows: &[dsl::Component],
) -> Result<String, String> {
    if entry.version <= 0
        || page.id != entry.page_id
        || page.project != entry.project
        || page.version != entry.version
    {
        return Err(CONFLICT.into());
    }
    let kind = Kind::resolve(&entry.language).ok_or(CONFLICT)?;
    let blocks = diagrams::blocks(&page.body);
    let mut candidates = blocks
        .iter()
        .filter(|block| block.code.start == entry.offset && block.kind == kind);
    let block = candidates.next().ok_or(CONFLICT)?;
    let source = page.body.get(block.range.clone()).ok_or(CONFLICT)?;
    if candidates.next().is_some() || !explicitly_closed(source) {
        return Err(CONFLICT.into());
    }
    let id = block_diagram_id(kind, page.body.get(block.code.clone()).ok_or(CONFLICT)?);
    let scope = id.as_deref().filter(|id| {
        blocks
            .iter()
            .filter(|other| {
                block_diagram_id(other.kind, &page.body[other.code.clone()]).as_deref() == Some(*id)
            })
            .count()
            == 1
    });
    if diagram_objects::has_diagram_records(&page.body, scope)
        || has_task_reference(rows, &page.id, scope)
    {
        return Err(
            "У схемы или её объектов есть обсуждения или привязки. Сначала разберите эти связи."
                .into(),
        );
    }
    let mut body = page.body.clone();
    body.replace_range(block.range.clone(), "");
    if body[diagram_objects::body_start(&body)..].trim().is_empty() {
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        body.push_str(REMOVED);
        body.push('\n');
    }
    Ok(body)
}

impl Desk {
    fn confirm_gallery_diagram_delete(
        &mut self,
        entry: dsl::DiagramEntry,
        description: &str,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let gallery = self.screen.clone();
        let detail = format!("{description}\n\nСтраница Вики и соседний текст сохранятся.");
        ask(
            cx,
            PromptLevel::Warning,
            "Удалить схему?".into(),
            detail,
            &["Отмена", "Удалить схему"],
            move |answer, cx| {
                if answer == 1 {
                    let _ = owner.update(cx, |desk, cx| {
                        desk.delete_gallery_diagram(entry, gallery, cx)
                    });
                }
            },
        );
    }

    fn delete_gallery_diagram(
        &mut self,
        entry: dsl::DiagramEntry,
        gallery: String,
        cx: &mut Context<Self>,
    ) {
        if self.screen != gallery {
            return;
        }
        if self.wiki.editor.is_some() || self.busy {
            self.error = Some(
                "Дождитесь сохранения или закройте редактор страницы и повторите удаление.".into(),
            );
            cx.notify();
            return;
        }
        let current = self
            .doc
            .as_ref()
            .and_then(|doc| doc.wiki.as_ref())
            .is_some_and(|wiki| wiki.diagrams.contains(&entry));
        if !current {
            self.error = Some(CONFLICT.into());
            cx.notify();
            return;
        }
        let Some(client) = self.client.clone() else {
            self.error = Some("Нет соединения с Сёмой.".into());
            cx.notify();
            return;
        };
        let request_screen = format!("{}{}", view(&entry.page_id), scope(&entry.project));
        self.busy = true;
        self.error = None;
        self.request_generation += 1;
        let generation = self.request_generation;
        let save = cx.background_executor().spawn(async move {
            let Fetched::Changed(doc, _) = client
                .screen(&request_screen, "", None)
                .map_err(|error| error.to_string())?
            else {
                return Err(CONFLICT.into());
            };
            let mut page = doc.wiki.ok_or(CONFLICT)?.current;
            page.body = without_diagram(&entry, &page, &doc.components)?;
            let request = ActionRequest {
                screen: request_screen,
                action: "desk_wiki_save".into(),
                target: format!("{}~{}", page.id, page.version),
                params: params(&page),
                ..Default::default()
            };
            let doc = client.action(&request).map_err(|error| error.to_string())?;
            if !doc.wiki.is_some_and(|wiki| {
                wiki.current.id == page.id
                    && wiki.current.version == page.version + 1
                    && wiki.current.body == page.body
            }) {
                return Err(
                    "Сёма не подтвердил новую версию страницы. Обновите список схем.".to_owned(),
                );
            }
            Ok(())
        });
        cx.spawn(async move |owner, cx| {
            let result = save.await;
            let _ = owner.update(cx, |desk, cx| {
                if desk.request_generation != generation || desk.screen != gallery {
                    return;
                }
                desk.busy = false;
                match result {
                    Ok(()) => {
                        desk.info = Some("Схема удалена. Страница сохранена.".into());
                        desk.load(gallery, cx);
                    }
                    Err(error) => {
                        desk.error = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::view) fn diagram_gallery(
        &self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let visibility = rail::workspace_visibility(self.sidebar_visible, width);
        let mut row = h_flex()
            .size_full()
            .bg(c(pal::CARD))
            .child(self.rail(doc, visibility, false, cx));
        if visibility.unwrap_or(false) {
            row = row.child(self.workspace_navigation(doc, cx))
        }
        let project_name = |id: &str| {
            doc.panel
                .iter()
                .find(|p| p.id.split_once('@').is_some_and(|(_, key)| key == id))
                .map(|p| p.title.as_str())
                .unwrap_or(if id.is_empty() {
                    "Общая база"
                } else {
                    id
                })
                .to_owned()
        };
        let scope_label = if w.project.is_empty() {
            "Все проекты".to_string()
        } else {
            project_name(&w.project)
        };
        let mut create = h_flex().gap(px(8.)).flex_wrap();
        for (kind, label) in [(Kind::Draw, "Создать схему"), (Kind::Bpmn, "BPMN 2.0")] {
            let target = format!("{ROOT}:new{}", scope(&w.project));
            create = create.child(
                Button::new(eid(format!("new-{}", kind.language())))
                    .outline()
                    .disabled(self.busy)
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy {
                            this.wiki.new_canvas = Some(kind);
                            this.navigate(target.clone(), cx);
                        }
                    })),
            );
        }
        let query = self
            .wiki
            .gallery_search
            .as_ref()
            .map(|s| s.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let numbers = block_numbers(&w.diagrams);
        let mut list = v_flex().w_full().min_w_0().flex_none();
        let mut count = 0;
        for entry in &w.diagrams {
            let Some(kind) = Kind::resolve(&entry.language) else {
                continue;
            };
            let project = project_name(&entry.project);
            let detail = match numbers.get(&(entry.page_id.as_str(), entry.offset)) {
                Some(index) => format!("Схема №{index} · {project}"),
                None => project,
            };
            if !format!(
                "{} {} {} {}",
                entry.title,
                detail,
                entry.language,
                kind.label()
            )
            .to_lowercase()
            .contains(&query)
            {
                continue;
            }
            let native = kind == Kind::Draw;
            let (view_label, edit_label) = if native {
                ("Открыть схему", "Изменить схему")
            } else {
                ("Документ", "Открыть схему")
            };
            let description = format!("{} · {} · {}", entry.title, kind.label(), detail);
            let hint = description.clone();
            let deletion = entry.clone();
            let deletion_label = format!("Удалить схему · {description}");
            let id = entry.page_id.clone();
            let open = id.clone();
            let version = entry.version;
            let at = entry.offset;
            let key = format!("{}-{at}", id);
            count += 1;
            list = list.child(
                h_flex()
                    .id(eid(format!("gallery-row-{key}")))
                    .tooltip(move |win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(win, cx)
                    })
                    .min_w_0()
                    .flex_none()
                    .gap(px(14.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(c(pal::BORDER))
                    .child(
                        text(kind.label(), 14., pal::ACCENT)
                            .w(px(100.))
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap(px(3.))
                            .child(text(&entry.title, 16., pal::TEXT).truncate())
                            .child(text(&detail, 13., pal::MUTED).truncate()),
                    )
                    .child(
                        Button::new(eid(format!("doc-{key}")))
                            .small()
                            .when(native, |button| button.outline())
                            .when(!native, |button| button.ghost())
                            .label(view_label)
                            .disabled(self.busy)
                            .accessibility_label(s(&format!("{view_label} · {description}")))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.navigate(view(&open), cx)),
                            ),
                    )
                    .child(
                        Button::new(eid(format!("edit-{key}")))
                            .small()
                            .when(native, |button| button.ghost())
                            .when(!native, |button| button.outline())
                            .label(edit_label)
                            .disabled(self.busy)
                            .accessibility_label(s(&format!("{edit_label} · {description}")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.busy {
                                    return;
                                }
                                this.wiki.code_target = Some((id.clone(), version, at));
                                this.navigate(format!("{ROOT}:edit:{id}"), cx);
                            })),
                    )
                    .child(
                        Button::new(eid(format!("delete-{key}")))
                            .small()
                            .ghost()
                            .label("Удалить схему")
                            .accessibility_label(s(&deletion_label))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |desk, _, _, cx| {
                                desk.confirm_gallery_diagram_delete(
                                    deletion.clone(),
                                    &description,
                                    cx,
                                );
                            })),
                    ),
            );
        }
        if count == 0 {
            list = list.child(
                text(
                    if query.is_empty() {
                        "Схем пока нет. Создайте схему или добавьте её в документ Вики."
                    } else {
                        "По этому запросу схем нет."
                    },
                    15.,
                    pal::MUTED,
                )
                .py(px(20.)),
            );
        }
        let content = v_flex()
            .id("gallery-content")
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(32.))
            .gap(px(16.))
            .child(text(&scope_label, 14., pal::MUTED))
            .child(text("Схемы", 30., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .when(!visibility.unwrap_or(false), |d| {
                d.when_some(self.wiki.gallery_search.as_ref(), |d, search| {
                    d.child(
                        div()
                            .max_w(px(400.))
                            .w_full()
                            .flex_none()
                            .child(Input::new(search)),
                    )
                })
            })
            .child(create.flex_none())
            .child(
                text(&format!("В документах · {count}"), 16., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(18.)),
            )
            .child(list);
        row.child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .children(self.bars(cx))
                .child(content),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{REMOVED, WikiPage, block_numbers, diagrams, dsl, without_diagram};
    use base64::{
        Engine as _,
        engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
    };
    #[test]
    fn block_order_is_stable_across_filters_and_projects() {
        let entry = |page: &str, offset, language: &str| dsl::DiagramEntry {
            page_id: page.into(),
            offset,
            language: language.into(),
            ..Default::default()
        };
        let entries = [
            entry("A", 500, "bpmn"),
            entry("B", 400, "swagger"),
            entry("A", 123, "unknown"),
            entry("A", 300, "bpmn"),
        ];
        let numbers = block_numbers(&entries);
        assert_eq!(numbers.len(), 2);
        assert_eq!(numbers[&("A", 300)], 1);
        assert_eq!(numbers[&("A", 500)], 2);
    }
    fn entry(page: &WikiPage, i: usize) -> dsl::DiagramEntry {
        let block = &diagrams::blocks(&page.body)[i];
        dsl::DiagramEntry {
            page_id: page.id.clone(),
            project: page.project.clone(),
            version: page.version,
            language: block.kind.language().into(),
            offset: block.code.start,
            ..Default::default()
        }
    }

    #[test]
    fn deletes_only_exact_block_and_preserves_surrounding_text() {
        let raw = "Заголовок\n\n```sema\n{\"id\":\"first\"}\n```\n\nЦелевой блок ниже\n\n~~~sema\n{\"id\":\"second\"}\n~~~\n\nПодпись\n";
        let page = WikiPage {
            id: "p".into(),
            project: "A".into(),
            version: 3,
            body: raw.into(),
            ..Default::default()
        };
        let target = entry(&page, 1);
        let body = without_diagram(&target, &page, &[]).unwrap();
        assert_eq!(body, raw.replace("~~~sema\n{\"id\":\"second\"}\n~~~", ""));
        let stale = dsl::DiagramEntry {
            version: 2,
            ..target.clone()
        };
        assert!(without_diagram(&stale, &page, &[]).is_err());
        let stale = dsl::DiagramEntry {
            offset: target.offset + 1,
            ..target
        };
        assert!(without_diagram(&stale, &page, &[]).is_err());
    }

    #[test]
    fn protects_links_and_unclosed_fences_and_explains_empty_page() {
        let source = "~~~sema\n{\"id\":\"chosen\"}\n~~~\n";
        let page = WikiPage {
            id: "p".into(),
            version: 1,
            body: source.into(),
            ..Default::default()
        };
        let target = entry(&page, 0);
        let body = without_diagram(&target, &page, &[]).unwrap();
        assert_eq!(body.trim(), REMOVED);
        let task = dsl::Component {
            id: format!(
                "diagram-task:t:{}",
                URL_SAFE_NO_PAD.encode(br#"{"page":"p","diagram":"chosen","object":"object"}"#)
            ),
            ..Default::default()
        };
        assert!(without_diagram(&target, &page, &[task]).is_err());
        let other_task = dsl::Component {
            id: format!(
                "diagram-task:t:{}",
                URL_SAFE_NO_PAD.encode(br#"{"page":"p","diagram":"other","object":"object"}"#)
            ),
            ..Default::default()
        };
        assert!(without_diagram(&target, &page, &[other_task]).is_ok());
        let record = STANDARD_NO_PAD
            .encode(br#"{"scope":{"diagram":"chosen"},"value":{"kind":"document","id":"other"}}"#);
        let linked = WikiPage {
            body: format!("<!-- sema-diagram-data:v1:{record} -->\n{source}"),
            ..page.clone()
        };
        assert!(without_diagram(&entry(&linked, 0), &linked, &[]).is_err());
        let open = WikiPage {
            body: "~~~sema\n{\"id\":\"chosen\"}\nСоседний текст\n".into(),
            ..page
        };
        assert!(without_diagram(&entry(&open, 0), &open, &[]).is_err());
    }
}
