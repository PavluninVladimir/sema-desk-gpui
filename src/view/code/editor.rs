use super::*;
use gpui_kit::component::{
    input::{Editor, EditorState, Position},
    text::TextView,
};

pub(super) struct Source {
    pub(super) file: String,
    root: String,
    original: String,
    field: Entity<EditorState>,
    crlf: bool,
    markdown: bool,
    preview: bool,
    writable: bool,
    saving: bool,
    confirm_discard: bool,
}

impl Source {
    fn value(&self, cx: &App) -> String {
        let value = self.field.read(cx).value();
        if self.crlf {
            value.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            value.to_string()
        }
    }

    fn dirty(&self, cx: &App) -> bool {
        self.writable && self.value(cx) != self.original
    }
}

pub(super) fn is_markdown(file: &str) -> bool {
    PathBuf::from(file)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn language(file: &str) -> &str {
    if is_markdown(file) {
        return "markdown";
    }
    match leaf(file) {
        "Dockerfile" => return "dockerfile",
        "Makefile" => return "make",
        _ => {}
    }
    match file.rsplit_once('.').map(|(_, ext)| ext) {
        Some("rs") => "rust",
        Some("go") => "go",
        Some("js" | "jsx" | "mjs" | "cjs") => "javascript",
        Some("ts") => "typescript",
        Some("tsx") => "tsx",
        Some("py") => "python",
        Some("sh" | "bash") => "bash",
        Some("json" | "jsonc") => "json",
        Some("yaml" | "yml") => "yaml",
        Some("toml") => "toml",
        Some("html" | "htm") => "html",
        Some("css") => "css",
        Some("c" | "h") => "c",
        Some("cpp" | "cc" | "hpp") => "cpp",
        Some("java") => "java",
        Some("rb") => "ruby",
        Some("sql") => "sql",
        Some("xml" | "svg") => "xml",
        _ => "plaintext",
    }
}

fn uses_crlf(body: &str) -> bool {
    body.contains("\r\n")
        && body.as_bytes().iter().enumerate().all(|(index, &byte)| {
            byte != b'\n' || (index > 0 && body.as_bytes()[index - 1] == b'\r')
        })
}

fn preview_markdown(raw: &str) -> String {
    use markdown::mdast::Node;
    use std::{ops::Range, sync::LazyLock};

    static IMAGE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?i)<img(?:\s+(?:[^>"']|"[^"]*"|'[^']*')*)?\s*/?>"#).unwrap()
    });
    static WRAPPERS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)^(?:\s|</?(?:a|center|div|p|picture|source)(?:\s+(?:[^>"']|"[^"]*"|'[^']*')*)?\s*/?>)*$"#,
        )
        .unwrap()
    });

    fn collect(node: &Node, raw: &str, edits: &mut Vec<(Range<usize>, String)>) {
        if let Some(pos) = node.position() {
            let range = pos.start.offset..pos.end.offset;
            match node {
                Node::Image(_) | Node::ImageReference(_) => edits.push((range, String::new())),
                Node::Html(_) if let Some(html) = raw.get(range.clone()) => {
                    let without_image = IMAGE.replace_all(html, "");
                    if without_image != html {
                        let replacement = if WRAPPERS.is_match(&without_image) {
                            String::new()
                        } else {
                            without_image.into_owned()
                        };
                        edits.push((range, replacement));
                    }
                }
                _ => {}
            }
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, raw, edits);
            }
        }
    }

    let mut preview = raw.to_owned();
    if let Ok(tree) = markdown::to_mdast(raw, &markdown::ParseOptions::gfm()) {
        let mut edits = Vec::new();
        collect(&tree, raw, &mut edits);
        for (range, replacement) in edits.into_iter().rev() {
            preview.replace_range(range, &replacement);
        }
    }
    preview
}

fn editor_button(id: &'static str, icon: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .icon(Icon::default().path(icon))
        .tooltip(label)
        .accessibility_label(label)
}

impl Desk {
    pub(in crate::view) fn code_has_draft(&self, cx: &App) -> bool {
        self.code
            .source
            .as_ref()
            .is_some_and(|source| source.dirty(cx))
    }

    pub(in crate::view) fn code_is_saving(&self) -> bool {
        self.code
            .source
            .as_ref()
            .is_some_and(|source| source.saving)
    }

    pub(super) fn code_preserve_source(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(source) = &self.code.source else {
            return false;
        };
        if source.saving {
            return true;
        }
        if !source.dirty(cx) {
            return false;
        }
        self.code.error = "Сохраните или отмените правки в открытом файле.".into();
        cx.notify();
        true
    }

    pub(super) fn code_cancel_read(&mut self) {
        if self.code.reading_source {
            self.code.reading_source = false;
            self.code.busy = false;
            self.code.ticket += 1;
        }
    }

    pub(super) fn read_code(
        &mut self,
        file: String,
        line: usize,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_code_source(file, line, false, win, cx);
    }

    fn open_code_source(
        &mut self,
        file: String,
        line: usize,
        edit: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.code_preserve_source(cx) {
            return;
        }
        let root = self.code.map.root.clone();
        self.code.branches_open = false;
        self.code.ticket += 1;
        let ticket = self.code.ticket;
        self.code.bind = false;
        self.code.profiles = false;
        self.code.busy = true;
        self.code.reading_source = true;
        self.code.error.clear();
        let client = self.client.clone();
        let cached = self.code.cached;
        let job = cx.background_executor().spawn(async move {
            if cached {
                let body: String = client
                    .ok_or("Локальная копия кода недоступна")?
                    .cached_code(&root, Some(&file))
                    .map_err(|_| "Не удалось прочитать файл из локальной копии")?;
                return Ok((root, file, body, false));
            }
            let mode = if edit { "-code-edit" } else { "-code-file" };
            let raw = agent(&root, &[mode, &file])?;
            let body = serde_json::from_slice::<String>(&raw)
                .map_err(|_| "Не удалось прочитать файл".to_owned())?;
            Ok::<_, String>((root, file, body, edit))
        });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |desk, win, cx| {
                if desk.code.ticket != ticket {
                    return;
                }
                desk.code.busy = false;
                desk.code.reading_source = false;
                match result {
                    Ok((root, file, original, writable)) if root == desk.code.map.root => {
                        let markdown = is_markdown(&file);
                        let crlf = uses_crlf(&original);
                        let value = if crlf {
                            original.replace("\r\n", "\n")
                        } else {
                            original.clone()
                        };
                        let field = cx.new(|cx| {
                            EditorState::new(win, cx)
                                .language(language(&file))
                                .line_number(true)
                                .soft_wrap(markdown)
                                .smart_indent(!markdown)
                                .default_value(value)
                        });
                        cx.subscribe(&field, |_, _, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::Change) {
                                cx.notify();
                            }
                        })
                        .detach();
                        desk.code.source = Some(Source {
                            file,
                            root,
                            original,
                            field: field.clone(),
                            crlf,
                            markdown,
                            preview: markdown && !edit,
                            writable,
                            saving: false,
                            confirm_discard: false,
                        });
                        if (edit || line > 1 && !markdown) && desk.code.open {
                            field.update(cx, |field, cx| {
                                let row = line.min(field.value().lines().count().max(1)) - 1;
                                field.set_cursor_position(Position::new(row as u32, 0), win, cx);
                            });
                        }
                    }
                    Ok(_) => desk.code.error = "Откройте файл заново в текущем репозитории.".into(),
                    Err(error) => desk.code.error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_code(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.code.source.as_mut() else {
            return;
        };
        if self.code.busy || source.saving || !source.dirty(cx) {
            return;
        }
        if source.root != self.code.map.root {
            self.code.error =
                "Репозиторий изменился. Вернитесь к репозиторию открытого файла.".into();
            cx.notify();
            return;
        }
        let root = source.root.clone();
        let file = source.file.clone();
        let field = source.field.clone();
        let original = source.original.clone();
        let content = source.value(cx);
        source.saving = true;
        source.confirm_discard = false;
        self.code.error.clear();
        let job = cx.background_executor().spawn(async move {
            let payload = serde_json::to_vec(&serde_json::json!({
                "original": original,
                "content": content,
            }))
            .map_err(|_| "Не удалось подготовить изменения".to_owned())?;
            agent_with_input(&root, &["-code-save", &file], Some(&payload))?;
            Ok::<_, String>(content)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let Some(source) = desk.code.source.as_mut().filter(|s| s.field == field) else {
                    return;
                };
                source.saving = false;
                match result {
                    Ok(content) => source.original = content,
                    Err(error) => desk.code.error = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn discard_code(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.code.source.as_mut() else {
            return;
        };
        if source.saving || !source.dirty(cx) {
            return;
        }
        if !source.confirm_discard {
            source.confirm_discard = true;
        } else {
            let value = if source.crlf {
                source.original.replace("\r\n", "\n")
            } else {
                source.original.clone()
            };
            source
                .field
                .update(cx, |field, cx| field.set_value(value, win, cx));
            source.confirm_discard = false;
            self.code.error.clear();
        }
        cx.notify();
    }

    pub(super) fn code_editor(&self, source: &Source, cx: &mut Context<Self>) -> AnyElement {
        let dirty = source.dirty(cx);
        let busy = self.code.busy || source.saving;
        let mut toolbar = h_flex().flex_none().gap(px(2.)).items_center();
        if source.markdown {
            for (id, icon, label, preview) in [
                ("code-preview", "icons/book-open.svg", "Просмотр", true),
                ("code-source", "icons/code.svg", "Исходник", false),
            ] {
                toolbar = toolbar.child(
                    editor_button(id, icon, label)
                        .selected(source.preview == preview)
                        .toggled(source.preview == preview)
                        .on_click(cx.listener(move |this, _, win, cx| {
                            if let Some(source) = this.code.source.as_mut() {
                                source.preview = preview;
                                if !preview {
                                    source.field.update(cx, |field, cx| field.focus(win, cx));
                                }
                            }
                            cx.notify();
                        })),
                );
            }
        }
        if source.writable {
            toolbar = toolbar
                .child(
                    editor_button(
                        "code-save",
                        "icons/save.svg",
                        if source.saving {
                            "Сохранение…"
                        } else {
                            "Сохранить"
                        },
                    )
                    .disabled(!dirty || busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save_code(cx))),
                )
                .child(
                    editor_button("code-discard", "icons/x.svg", "Отменить правки")
                        .disabled(!dirty || busy)
                        .on_click(cx.listener(|this, _, win, cx| this.discard_code(win, cx))),
                );
        } else if !self.code.cached {
            let file = source.file.clone();
            let root = source.root.clone();
            let line = source.field.read(cx).cursor_position().line as usize + 1;
            toolbar = toolbar.child(
                editor_button("code-edit", "icons/pencil.svg", "Редактировать")
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if this.code.map.root != root {
                            this.code.error = "Откройте файл заново в текущем репозитории.".into();
                            cx.notify();
                            return;
                        }
                        this.open_code_source(file.clone(), line, true, win, cx);
                    })),
            );
        }
        let header = h_flex()
            .items_center()
            .flex_none()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(self.code_back_to_graph(cx))
            .child(
                text(&source.file, 14., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(dirty || self.code.cached, |row| {
                row.child(
                    caption(if self.code.cached {
                        "Только чтение"
                    } else if source.saving {
                        "Сохранение…"
                    } else {
                        "Есть несохранённые правки"
                    })
                    .min_w_0()
                    .truncate(),
                )
            })
            .child(toolbar);
        let editor = if source.preview {
            v_flex()
                .id("code-markdown-scroll")
                .overflow_y_scroll()
                .size_full()
                .child(
                    TextView::markdown(
                        "code-markdown",
                        preview_markdown(&source.field.read(cx).value()),
                    )
                    .selectable(true)
                    .image_source(|_| ImageSource::Custom(std::sync::Arc::new(|_, _| None)))
                    .on_link_click(|url, _, _, cx| {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            cx.open_url(url);
                        }
                    }),
                )
                .into_any_element()
        } else {
            Editor::new(&source.field)
                .h(relative(1.))
                .w_full()
                .font_family("monospace")
                .text_size(px(14.))
                .line_height(px(22.))
                .aria_label(s(&format!("Исходник · {}", source.file)))
                .readonly(!source.writable || busy)
                .into_any_element()
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(header)
            .when(source.confirm_discard && dirty, |panel| {
                panel.child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(5.))
                        .child(text("Отменить несохранённые правки?", 13., pal::TEXT))
                        .child(
                            Button::new("code-confirm-discard")
                                .small()
                                .label("Отменить")
                                .on_click(
                                    cx.listener(|this, _, win, cx| this.discard_code(win, cx)),
                                ),
                        )
                        .child(
                            Button::new("code-keep")
                                .small()
                                .ghost()
                                .label("Продолжить редактирование")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(source) = &mut this.code.source {
                                        source.confirm_discard = false;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .p(px(8.))
                    .child(editor),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{is_markdown, language, preview_markdown, uses_crlf};

    #[test]
    fn markdown_extensions_are_case_insensitive() {
        assert!(is_markdown("docs/README.MD"));
        assert!(is_markdown("docs/readme.markdown"));
        assert!(!is_markdown("docs/readme.md.txt"));
        assert_eq!(language("src/main.rs"), "rust");
    }

    #[test]
    fn markdown_preview_omits_logo_blocks_and_keeps_code_examples() {
        let body = r#"<p align="center">
  <img src="https://example.test/logo.svg" height="340" alt="Logo > example">
</p>

# README

![Image with height](https://example.test/photo.png)

Read `<img src=x>`.

```html
<img src=x height=340>
```
"#;
        let preview = preview_markdown(body);
        assert!(preview.trim_start().starts_with("# README"));
        assert!(!preview.contains("example.test"));
        assert!(preview.contains("Read `<img src=x>`."));
        assert!(preview.contains("<img src=x height=340>"));
    }

    #[test]
    fn markdown_preview_preserves_text_and_links_around_image_markup() {
        let body = "Перед <IMG src=x> после [ссылка](https://example.test).\r\n\r\n![Logo][brand]\r\n\r\n[brand]: https://example.test/logo";
        let preview = preview_markdown(body);
        assert!(preview.starts_with("Перед  после [ссылка](https://example.test).\r\n"));
        assert!(!preview.contains("![Logo]"));
    }

    #[test]
    fn preserves_consistent_windows_line_endings() {
        assert!(uses_crlf("a\r\nb\r\n"));
        assert!(!uses_crlf("a\nb\r\n"));
        assert!(!uses_crlf("a\nb\n"));
        assert!(!uses_crlf(""));
    }
}
