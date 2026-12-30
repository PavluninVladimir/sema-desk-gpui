use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
};
use std::path::PathBuf;

fn file_kind(name: &str) -> Option<(&'static str, u32, u32)> {
    match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "docx" => Some(("DOCX", pal::ACCENT, pal::INFO_BG)),
        "xlsx" => Some(("XLSX", pal::OK, pal::OK_BG)),
        "pdf" => Some(("PDF", pal::ALERT, pal::ALERT_BG)),
        _ => None,
    }
}

pub(super) fn mark(name: &str) -> Div {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_uppercase())
        .filter(|ext| {
            (1..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        });
    let (label, ink, bg) =
        file_kind(name).unwrap_or((ext.as_deref().unwrap_or("Файл"), pal::MUTED, pal::SURFACE));
    h_flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h(px(36.))
        .rounded(px(7.))
        .bg(c(bg))
        .child(text(label, 10., ink).font_weight(FontWeight::BOLD))
}

impl Desk {
    fn project_upload(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy || !self.visible.get() || !self.screen.starts_with("tasks:personal~hub:files")
        {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let screen = self.screen.clone();
        self.request_generation += 1;
        let generation = self.request_generation;
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let target = screen.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    anyhow::ensure!(
                        file_kind(name).is_some() && path.is_file(),
                        "Выберите документ DOCX, XLSX или PDF"
                    );
                    let file = std::fs::File::open(&path)?;
                    let size = file.metadata()?.len();
                    anyhow::ensure!(
                        size > 0 && size <= 32 << 20,
                        "Выберите непустой документ до 32 МБ"
                    );
                    client.upload_project_document(&target, name, file, size)
                })
                .await;
            let _ = owner.update(cx, |desk, cx| {
                if desk.request_generation != generation || desk.screen != screen {
                    return;
                }
                desk.busy = false;
                match result {
                    Ok(doc) => desk.sync_screen(doc, None, screen, cx),
                    Err(err) => desk.error = Some(format!("{err:#}")),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn library_picker(&mut self, cx: &mut Context<Self>) {
        let screen = self.screen.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Загрузить".into()),
        });
        cx.spawn(async move |owner, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await
                && let Some(path) = paths.pop()
            {
                let _ = owner.update(cx, |desk, cx| {
                    if desk.screen == screen {
                        desk.project_upload(path, cx)
                    }
                });
            }
        })
        .detach()
    }

    fn mail_link_card(
        &self,
        item: &dsl::Component,
        path: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let form = form_key(item, path);
        let mut col = v_flex()
            .w_full()
            .max_w(px(670.))
            .min_w(px(0.))
            .rounded(px(14.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .p(px(24.))
            .gap(px(14.))
            .child(text(&item.title, 18., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(text(&item.caption, 13., pal::MUTED));
        let mut valid_project = false;
        if let Some(field) = item.fields.iter().find(|f| f.name == "project") {
            let key = Self::field_key(&form, &field.name);
            let current = self.values.get(&key).unwrap_or(&field.value).clone();
            let choices: Vec<_> = field
                .options
                .iter()
                .cloned()
                .zip(field.option_labels.iter().cloned())
                .collect();
            let label = choices
                .iter()
                .find(|(id, _)| id == &current)
                .map(|(_, label)| label.as_str())
                .unwrap_or("Выберите проект");
            valid_project = !current.is_empty() && choices.iter().any(|(id, _)| id == &current);
            let owner = cx.weak_entity();
            let screen = self.screen.clone();
            let showing_hint = !field.hint.is_empty() && current == field.value;
            let picker = Button::new("link-project-picker")
                .outline()
                .min_w_0()
                .max_w_full()
                .flex_1()
                .accessibility_label(s(&format!("Проект · {label}")))
                .child(
                    Icon::default()
                        .path("icons/folder.svg")
                        .size(px(16.))
                        .text_color(c(pal::ACCENT)),
                )
                .child(text(label, 14., pal::TEXT).flex_1().min_w_0().truncate())
                .child(Icon::default().path("icons/chevron-down.svg").size(px(14.)))
                .disabled(self.busy)
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                    menu = menu.max_h(px(320.)).max_w(px(450.)).scrollable(true);
                    for (id, label) in &choices {
                        if id.is_empty() {
                            continue;
                        }
                        let (owner, screen, key, id) =
                            (owner.clone(), screen.clone(), key.clone(), id.clone());
                        menu = menu.item(
                            PopupMenuItem::new(s(label))
                                .checked(id == current)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |desk, cx| {
                                        if desk.screen == screen && !desk.busy && desk.visible.get()
                                        {
                                            desk.values.insert(key.clone(), id.clone());
                                            cx.notify();
                                        }
                                    });
                                }),
                        );
                    }
                    menu
                });
            col = col.child(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .min_w_0()
                    .child(text("Проект", 14., pal::TEXT).w(px(90.)))
                    .child(picker),
            );
            if showing_hint {
                col = col.child(text(&field.hint, 12., pal::MUTED))
            }
        }
        let keys: Vec<_> = item
            .fields
            .iter()
            .filter(|f| f.name == "message" || f.name.starts_with("file."))
            .map(|f| Self::field_key(&form, &f.name))
            .collect();
        let count = keys
            .iter()
            .filter(|k| self.values.get(*k).is_some_and(|v| v == "true"))
            .count();
        let all = !keys.is_empty() && count == keys.len();
        let label = if keys.len() == 1 {
            "Письмо"
        } else {
            "Письмо и все вложения"
        };
        col = col.child(
            h_flex()
                .border_t_1()
                .border_color(c(pal::BORDER))
                .pt(px(16.))
                .child(
                    Checkbox::new("pick-all-materials")
                        .checked(all)
                        .indeterminate(count > 0 && !all)
                        .disabled(self.busy)
                        .label(label)
                        .on_change(cx.listener(move |desk, on: &bool, _, cx| {
                            for key in &keys {
                                desk.values.insert(key.clone(), on.to_string());
                            }
                            cx.notify()
                        })),
                ),
        );
        for f in item
            .fields
            .iter()
            .filter(|f| f.name == "message")
            .chain(item.fields.iter().filter(|f| f.name.starts_with("file.")))
            .chain(item.fields.iter().filter(|f| f.name == "library"))
        {
            if f.name == "library" {
                col = col.child(
                    text(&f.hint, 12., pal::MUTED)
                        .pt(px(14.))
                        .border_t_1()
                        .border_color(c(pal::BORDER)),
                )
            }
            let key = Self::field_key(&form, &f.name);
            let checked = self.values.get(&key).is_some_and(|v| v == "true");
            let mut row = h_flex()
                .min_h(px(36.))
                .items_center()
                .min_w_0()
                .flex_wrap()
                .gap(px(12.))
                .child(
                    Checkbox::new(eid(format!("pick-{key}")))
                        .accessibility_label(s(&f.label))
                        .checked(checked)
                        .disabled(self.busy)
                        .on_change(cx.listener(move |desk, on: &bool, _, cx| {
                            desk.values.insert(key.clone(), on.to_string());
                            cx.notify()
                        })),
                );
            if f.name == "message" {
                row = row.child(
                    h_flex().w(px(46.)).justify_center().child(
                        Icon::default()
                            .path("icons/mail.svg")
                            .size(px(18.))
                            .text_color(c(pal::MUTED)),
                    ),
                )
            }
            if f.name.starts_with("file.") {
                row = row.child(mark(&f.label))
            }
            row = row.child(text(&f.label, 14., pal::TEXT).min_w(px(100.)).flex_1());
            if f.name != "library" && !f.hint.is_empty() {
                row = row.child(text(&f.hint, 12., pal::OK).max_w_full())
            }
            col = col.child(row)
        }
        let mut buttons = h_flex().justify_end().flex_wrap().gap(px(10.));
        for (i, a) in item.actions.iter().enumerate() {
            buttons = buttons.child(self.button(a, format!("{path}-cancel{i}"), false, cx))
        }
        if let Some(a) = item.submit.clone() {
            let fields = item.fields.clone();
            buttons = buttons.child(
                Button::new("project-confirm")
                    .primary()
                    .label(s(&a.label))
                    .disabled(self.busy || !valid_project || count == 0)
                    .on_click(cx.listener(move |desk, _, win, cx| {
                        let params = desk.collect(&form, &fields, cx);
                        desk.run(a.clone(), params, false, win, cx)
                    })),
            )
        }
        h_flex()
            .w_full()
            .justify_center()
            .child(col.child(buttons))
            .into_any_element()
    }

    pub(super) fn project_library(
        &self,
        item: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = h_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .flex_wrap()
            .items_center();
        match item.style.as_str() {
            "library-link" => return self.mail_link_card(item, &path, cx),
            "library-search" => {
                let key = format!("library-search-{}", item.id);
                let open = self.more.contains(&key);
                let mut col = v_flex().w_full().gap(px(12.)).items_start();
                let toggle = Button::new("ask-project")
                    .ghost()
                    .label(s(&format!(
                        "✦  {}  {}",
                        item.title,
                        if open { "⌃" } else { "⌄" }
                    )))
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if !desk.more.remove(&key) {
                            desk.more.insert(key.clone());
                        }
                        cx.notify()
                    }));
                col = col.child(toggle);
                if open {
                    let mut form = item.clone();
                    form.title.clear();
                    col = col.child(self.form(&form, path, cx));
                }
                return col.into_any_element();
            }
            "library-heading" => {
                return row
                    .child(dot(pal::ACCENT))
                    .child(text(&item.subtitle, 15., pal::ACCENT).font_weight(FontWeight::SEMIBOLD))
                    .child(text(&item.caption, 14., pal::MUTED))
                    .into_any_element();
            }
            "library-tabs" => {
                for (i, a) in item.actions.iter().enumerate() {
                    let active = a.style == "primary";
                    let act = a.clone();
                    row = row.child(
                        text(&a.label, 14., if active { pal::ACCENT } else { pal::MUTED })
                            .font_weight(FontWeight::SEMIBOLD)
                            .py(px(12.))
                            .border_b_2()
                            .border_color(c(if active { pal::ACCENT } else { pal::SUBTLE }))
                            .id(eid(format!("library-tab-{i}")))
                            .cursor_pointer()
                            .on_click(cx.listener(move |desk, _, win, cx| {
                                desk.run(act.clone(), HashMap::new(), false, win, cx)
                            })),
                    )
                }
                return row.gap(px(24.)).into_any_element();
            }
            "library-upload" => {
                return row
                    .id("library-upload")
                    .p(px(20.))
                    .rounded(px(12.))
                    .bg(c(pal::INFO_BG))
                    .border_1()
                    .border_color(c(pal::BORDER))
                    .child(
                        Icon::default()
                            .path("icons/folder.svg")
                            .size(px(24.))
                            .text_color(c(pal::ACCENT)),
                    )
                    .child(
                        v_flex()
                            .min_w(px(164.))
                            .flex_1()
                            .gap(px(6.))
                            .child(
                                text("Перетащите сюда Word, Excel или PDF", 16., pal::TEXT)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(text(&item.caption, 13., pal::MUTED)),
                    )
                    .child(
                        Button::new("choose-document")
                            .outline()
                            .label("Выбрать файл…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|desk, _, _, cx| desk.library_picker(cx))),
                    )
                    .on_drop(cx.listener(|desk, paths: &gpui::ExternalPaths, _, cx| {
                        if paths.0.len() == 1 {
                            desk.project_upload(paths.0[0].clone(), cx)
                        } else {
                            desk.error = Some("Загрузите по одному документу.".into());
                            cx.notify()
                        }
                    }))
                    .into_any_element();
            }
            "library-suggestion" => {
                row = row
                    .p(px(16.))
                    .rounded(px(10.))
                    .bg(c(pal::ACCENT_BG))
                    .child(text("✦", 18., pal::ACCENT))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(170.))
                            .gap(px(6.))
                            .child(
                                text(&item.subtitle, 14., pal::ACCENT)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(text(&item.caption, 13., pal::TEXT)),
                    );
                for (i, a) in item.actions.iter().enumerate() {
                    row = row.child(self.button(a, format!("{path}-{i}"), false, cx));
                }
                return row.into_any_element();
            }
            _ => {}
        }
        // Common cell constraints keep column headings aligned across rows with different actions.
        let mut name = h_flex()
            .flex_1()
            .min_w(px(164.))
            .items_center()
            .gap(px(12.));
        let mut source = h_flex().flex_1().min_w(px(128.)).items_center();
        let mut state = h_flex().w(px(160.)).flex_none().items_center();
        let mut download = h_flex()
            .w(px(72.))
            .flex_none()
            .items_center()
            .justify_center();
        if item.style == "library-columns" {
            name = name.child(text("Название", 12., pal::MUTED));
            source = source.child(text("Связано с", 12., pal::MUTED));
            state = state.child(text("База знаний", 12., pal::MUTED));
            download = download.child(text("Скачать", 12., pal::MUTED));
        } else {
            row = row.py(px(13.)).border_b_1().border_color(c(pal::SUBTLE));
            name = name.child(mark(&item.subtitle)).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(text(&item.subtitle, 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(text(&item.caption, 12., pal::MUTED)),
            );
            if let Some(action) = item.actions.iter().find(|a| a.action == "$goto").cloned() {
                source = source.child(
                    text(&item.meta, 13., pal::ACCENT)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .id(eid(format!("{path}-source")))
                        .cursor_pointer()
                        .hover(|el| el.underline())
                        .on_click(cx.listener(move |desk, _, w, cx| {
                            desk.run(action.clone(), HashMap::new(), false, w, cx)
                        })),
                )
            } else {
                source = source.child(
                    text(&item.meta, 13., pal::MUTED)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
            }
            for b in &item.badges {
                state = state.child(capsule(&b.text, &b.level));
            }
            for (i, a) in item.actions.iter().enumerate() {
                if a.action == "$file" {
                    let act = a.clone();
                    let label = item.subtitle.clone();
                    download = download.child(
                        Button::new(eid(format!("{path}-download")))
                            .ghost()
                            .label("↓")
                            .tooltip("Сохранить оригинал")
                            .accessibility_label("Сохранить оригинал")
                            .on_click(cx.listener(move |desk, _, _, cx| {
                                desk.save_mail_part(act.clone(), label.clone(), cx)
                            })),
                    );
                } else if a.action != "$goto" {
                    state = state.child(self.button(a, format!("{path}-{i}"), true, cx))
                }
            }
        }
        row = row.child(name).child(source).child(state).child(download);
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_kinds_match_supported_uploads() {
        assert_eq!(super::file_kind("план.DoCx").unwrap().0, "DOCX");
        assert_eq!(super::file_kind("лист.XLSX").unwrap().0, "XLSX");
        assert_eq!(super::file_kind("счёт.pdf").unwrap().0, "PDF");
        assert!(super::file_kind("file.pdf.exe").is_none());
    }
}
