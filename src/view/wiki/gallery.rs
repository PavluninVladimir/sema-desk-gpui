use super::*;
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

impl Desk {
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
        for kind in Kind::ALL.into_iter().filter(|k| k.visual()) {
            let target = format!("{ROOT}:new{}", scope(&w.project));
            create = create.child(
                Button::new(eid(format!("new-{}", kind.language())))
                    .outline()
                    .disabled(self.busy)
                    .label(format!("＋  {}", kind.label()))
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
            let description = format!("{} · {} · {}", entry.title, kind.label(), detail);
            let hint = description.clone();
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
                            .ghost()
                            .label("Документ")
                            .disabled(self.busy)
                            .accessibility_label(s(&format!("Открыть документ · {}", entry.title)))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.navigate(view(&open), cx)),
                            ),
                    )
                    .child(
                        Button::new(eid(format!("edit-{key}")))
                            .small()
                            .outline()
                            .label("Открыть")
                            .disabled(self.busy)
                            .accessibility_label(s(&format!("Открыть схему · {description}")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.busy {
                                    return;
                                }
                                this.wiki.code_target = Some((id.clone(), version, at));
                                this.navigate(format!("{ROOT}:edit:{id}"), cx);
                            })),
                    ),
            );
        }
        if count == 0 {
            list = list.child(
                text(
                    if query.is_empty() {
                        "Схем пока нет. Выберите редактор выше или добавьте схему в документ Вики."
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
    use super::{block_numbers, dsl};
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
}
