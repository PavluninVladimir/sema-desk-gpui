use super::*;
use gpui_kit::component::input::{Editor as MarkdownEditor, EditorState, InputEvent};
const EMPTY_NOTATION: &str = "flowchart TD\n";

fn default_example() -> &'static str {
    notation::TEMPLATES[0].1
}

fn blank_source(source: &str) -> bool {
    let mut lines = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("%%") && !line.starts_with("//"));
    let Some(header) = lines.next() else {
        return true;
    };
    if lines.next().is_some() {
        return false;
    }
    let mut words = header.split_whitespace();
    let kind = words.next().unwrap_or("").trim_end_matches(';');
    let supported = notation::TEMPLATES
        .iter()
        .any(|(_, template)| template.split_whitespace().next() == Some(kind))
        || matches!(kind, "graph" | "flowchart" | "sequence");
    supported
        && words.next().is_none_or(|word| {
            matches!(word.trim_end_matches(';'), "TD" | "TB" | "BT" | "LR" | "RL")
        })
        && words.next().is_none()
}

struct CodePreview {
    stored: String,
    drawing: String,
}

fn validate_code(
    previous: &str,
    current: &str,
    protect_objects: bool,
) -> Result<CodePreview, String> {
    let before = native::read(previous)?;
    let (stored, drawing) = if native::is_native(current) {
        let graph = native::read_graph(current)?;
        let json = graph.encode()?;
        (json.clone(), json)
    } else if blank_source(current) {
        let empty = native::starter(&before.id);
        (empty.clone(), empty)
    } else {
        native::compile_notation(&before.id, current)?
    };
    let after = native::read_graph(&drawing)?;
    if before.id != after.id {
        return Err("Идентификатор схемы нельзя менять.".into());
    }
    if protect_objects {
        native::validate_graphs(&before, &after)?;
    }
    Ok(CodePreview { stored, drawing })
}

fn protects_objects(state: &Draft) -> bool {
    state.replacement_body.is_none() || native::notation_source(&state.code).is_none()
}

fn display_code(code: &str, suggest_example: bool) -> String {
    if let Some(source) = native::notation_source(code) {
        return source;
    }
    if native::read_graph(code).is_ok_and(|graph| graph.blocks.is_empty() && graph.links.is_empty())
    {
        return if suggest_example {
            default_example()
        } else {
            EMPTY_NOTATION
        }
        .into();
    }
    readable_code(code).unwrap_or_else(|| code.to_owned())
}

impl Desk {
    pub(super) fn set_native_code_mode(
        &mut self,
        want_code: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !want_code {
            if self.commit_native_code(cx)
                && let Some(state) = self.native_draft()
            {
                win.focus(&state.focus, cx);
            }
            return;
        }
        if !self.flush_native_rename(cx) {
            return;
        }
        let Some(draft) = &mut self.wiki.diagram_edit else {
            return;
        };
        let draft::Surface::Native(state) = &mut draft.input else {
            return;
        };
        if state.source_editor.is_none() {
            let code = display_code(&state.code, state.suggest_example);
            state.suggest_example = false;
            let editor = cx.new(|cx| {
                EditorState::new(win, cx)
                    .line_number(true)
                    .soft_wrap(false)
                    .smart_indent(false)
                    .default_value(code)
            });
            cx.subscribe(&editor, |desk, editor, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(state) = desk.native_draft_mut()
                        && state.source_editor.as_ref() == Some(&editor)
                    {
                        state.pending_template = None;
                    }
                    cx.notify();
                }
            })
            .detach();
            state.source_editor = Some(editor);
            state.deletion = None;
            state.linking = false;
            state.renaming = None;
            state.drag = Default::default();
            state.link_from = None;
            self.error = None;
        }
        if let Some(editor) = &state.source_editor {
            editor.update(cx, |editor, cx| editor.focus(win, cx));
        }
        cx.notify();
    }

    pub(super) fn commit_native_code(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = &mut self.wiki.diagram_edit else {
            return false;
        };
        let draft::Surface::Native(state) = &mut draft.input else {
            return false;
        };
        let Some(editor) = &state.source_editor else {
            return true;
        };
        let source = editor.read(cx).value().to_string();
        let code = match validate_code(&state.code, &source, protects_objects(state)) {
            Ok(code) => code.stored,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return false;
            }
        };
        if compact_code(&state.code) != compact_code(&code) {
            state.replace_code(code);
        }
        state.source_editor = None;
        state.pending_template = None;
        self.error = None;
        cx.notify();
        true
    }

    fn set_native_template(
        &mut self,
        index: usize,
        confirm: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, template)) = notation::TEMPLATES.get(index) else {
            return;
        };
        let Some(state) = self.native_draft_mut() else {
            return;
        };
        let Some(editor) = state.source_editor.clone() else {
            return;
        };
        if let Err(error) = validate_code(&state.code, template, protects_objects(state)) {
            self.error = Some(error);
            cx.notify();
            return;
        }
        let current = editor.read(cx).value();
        if current == *template {
            return;
        }
        if !(blank_source(&current)
            || state.replacement_body.is_some() && current == default_example()
            || confirm && state.pending_template == Some(index))
        {
            state.pending_template = Some(index);
            cx.notify();
            return;
        }
        state.pending_template = None;
        editor.update(cx, |editor, cx| {
            editor.set_value(*template, win, cx);
            editor.focus(win, cx);
        });
        self.error = None;
        cx.notify();
    }

    pub(super) fn native_code_panel(
        &self,
        state: &Draft,
        key: usize,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let Some(editor) = &state.source_editor else {
            return div().into_any_element();
        };
        let value = editor.read(cx).value();
        let json = native::is_native(&value);
        let preview = if blank_source(&value) {
            Some(
                text(
                    "Добавьте строку с блоком, например A[Начало], или выберите тип схемы.",
                    13.,
                    pal::MUTED,
                )
                .whitespace_normal()
                .into_any_element(),
            )
        } else {
            match validate_code(&state.code, &value, protects_objects(state)) {
                Ok(preview) => DrawView::parse(&preview.drawing)
                    .map(|view| draw_view::code_preview(view, key, 0.75, cx)),
                Err(error) => Some(
                    text(&error, 13., pal::ALERT)
                        .whitespace_normal()
                        .into_any_element(),
                ),
            }
        };
        let empty_canvas = state.replacement_body.is_some()
            && (value == default_example() || blank_source(&value));
        let owner = cx.weak_entity();
        let toolbar = h_flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("native-template")
                    .small()
                    .outline()
                    .label("Тип схемы ▾")
                    .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                        for (index, (title, _)) in notation::TEMPLATES.iter().enumerate() {
                            let owner = owner.clone();
                            menu = menu.item(PopupMenuItem::new(*title).on_click(
                                move |_, win, cx| {
                                    let _ = owner.update(cx, |desk, cx| {
                                        desk.set_native_template(index, false, win, cx)
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            )
            .when(empty_canvas, |toolbar| {
                toolbar.child(
                    Button::new("native-empty-canvas")
                        .small()
                        .ghost()
                        .label("Пустой холст")
                        .on_click(cx.listener(|desk, _, win, cx| {
                            if let Some(editor) = desk
                                .native_draft()
                                .and_then(|state| state.source_editor.clone())
                            {
                                editor.update(cx, |editor, cx| {
                                    editor.set_value(EMPTY_NOTATION, win, cx)
                                });
                                desk.set_native_code_mode(false, win, cx);
                            }
                        })),
                )
            })
            .child(text(
                if json {
                    "JSON · геометрия и связи"
                } else {
                    "Текст схемы · тип указывается в первой строке"
                },
                12.,
                pal::MUTED,
            ));
        let input = div().flex_1().min_w_0().min_h_0().overflow_hidden().child(
            MarkdownEditor::new(editor)
                .size_full()
                .items_start()
                .font_family("monospace")
                .text_size(px(13.)),
        );
        let preview = v_flex()
            .min_w_0()
            .min_h_0()
            .gap(px(4.))
            .when(wide, |panel| {
                panel
                    .flex_1()
                    .border_l_1()
                    .border_color(c(pal::BORDER))
                    .pl(px(10.))
            })
            .when(!wide, |panel| panel.h(relative(0.45)).flex_shrink_0())
            .child(text("Предпросмотр", 12., pal::MUTED))
            .child(
                div()
                    .id("native-code-preview")
                    .min_h_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(preview.unwrap_or_else(|| {
                        text("Предпросмотр недоступен.", 13., pal::MUTED).into_any_element()
                    })),
            );
        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(8.))
            .child(toolbar)
            .when_some(state.pending_template, |panel, index| {
                panel.child(
                    h_flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(text(
                            "Заменить текущий код выбранным шаблоном?",
                            13.,
                            pal::TEXT,
                        ))
                        .child(
                            Button::new("native-template-confirm")
                                .small()
                                .label("Заменить")
                                .on_click(cx.listener(move |desk, _, win, cx| {
                                    desk.set_native_template(index, true, win, cx)
                                })),
                        )
                        .child(
                            Button::new("native-template-cancel")
                                .small()
                                .ghost()
                                .label("Отмена")
                                .on_click(cx.listener(|desk, _, _, cx| {
                                    if let Some(state) = desk.native_draft_mut() {
                                        state.pending_template = None;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            .child(if wide {
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(px(10.))
                    .child(input)
                    .child(preview)
                    .into_any_element()
            } else {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(10.))
                    .child(input)
                    .child(preview)
                    .into_any_element()
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EMPTY_NOTATION, blank_source, default_example, display_code, native, starter, validate_code,
    };

    #[test]
    fn code_rejects_xml_markdown_and_changed_diagram_id() {
        let source = starter().unwrap();
        let other = starter().unwrap();
        assert!(validate_code(&source, &source, true).is_ok());
        assert!(validate_code(&source, &other, true).is_err());
        assert!(validate_code(&source, "<mxfile/>", true).is_err());
        assert!(validate_code(&source, &format!("```json\n{source}\n```"), true).is_err());
    }
    #[test]
    fn text_uses_compact_storage_and_raw_json_cannot_supply_a_source() {
        let empty = starter().unwrap();
        assert_eq!(display_code(&empty, true), default_example());
        assert_eq!(display_code(&empty, false), EMPTY_NOTATION);
        let sample = "flowchart TD\nA[Начало] --> B[Конец]";
        let compiled = validate_code(&empty, sample, true).ok().unwrap();
        let stored: serde_json::Value = serde_json::from_str(&compiled.stored).unwrap();
        assert!(stored.get("blocks").is_none());
        assert_eq!(display_code(&compiled.stored, false), sample);
        assert_eq!(native::read(&compiled.stored).unwrap().blocks.len(), 2);
        assert!(validate_code(&empty, &compiled.stored, true).is_err());
        assert!(validate_code(&compiled.stored, EMPTY_NOTATION, true).is_err());
        assert!(validate_code(&compiled.stored, EMPTY_NOTATION, false).is_ok());
    }
    #[test]
    fn blank_source_uses_an_empty_graph_and_default_example_compiles() {
        let empty = starter().unwrap();
        assert!(blank_source(""));
        assert!(blank_source("flowchart TD"));
        assert!(!blank_source("flowchart WAT"));
        let preview = validate_code(&empty, EMPTY_NOTATION, true).ok().unwrap();
        assert!(native::read(&preview.stored).unwrap().blocks.is_empty());
        let example = validate_code(&empty, default_example(), true).ok().unwrap();
        assert!(!native::read(&example.stored).unwrap().blocks.is_empty());
    }
}
