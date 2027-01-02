use super::*;
use gpui_kit::component::input::{EditorState, InputEvent};

mod code;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Edit {
    Add {
        x: f32,
        y: f32,
        label: String,
    },
    Rename {
        id: String,
        label: String,
    },
    Move {
        id: String,
        x: f32,
        y: f32,
    },
    Link {
        source: String,
        target: String,
        label: String,
    },
}

fn id() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Не удалось создать идентификатор схемы.")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(in crate::view::wiki) fn starter() -> Result<String, String> {
    Ok(native::starter(&id()?))
}

pub(crate) fn apply(raw: &str, edit: Edit) -> Result<String, String> {
    native::apply(raw, edit, BlockShape::default().name())
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum BlockShape {
    #[default]
    Rectangle,
    Diamond,
    Oval,
}

impl BlockShape {
    fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Diamond => "diamond",
            Self::Oval => "oval",
        }
    }
}

pub(super) fn readable_code(code: &str) -> Option<String> {
    let source = serde_json::from_str::<serde_json::Value>(code).ok()?;
    let fields = source.as_object()?;
    let mut lines = Vec::new();
    for (name, value) in fields {
        let name = serde_json::to_string(name).ok()?;
        let serialized = match value.as_array().filter(|entries| !entries.is_empty()) {
            Some(entries) => {
                let records = entries
                    .iter()
                    .map(serde_json::to_string)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                format!("[\n    {}\n  ]", records.join(",\n    "))
            }
            None => serde_json::to_string(value).ok()?,
        };
        lines.push(format!("  {name}: {serialized}"));
    }
    Some(format!("{{\n{}\n}}", lines.join(",\n")))
}

fn compact_code(code: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(code)
        .and_then(|value| serde_json::to_string(&value))
        .ok()
}

fn fence_language(header: &str) -> Option<std::ops::Range<usize>> {
    let line = header.strip_suffix('\n')?;
    let trimmed = line.trim_start();
    let marker = trimmed.chars().next()?;
    if !matches!(marker, '`' | '~') {
        return None;
    }
    let marker_len = trimmed
        .bytes()
        .take_while(|&byte| byte == marker as u8)
        .count();
    if marker_len < 3 {
        return None;
    }
    let info = &trimmed[marker_len..];
    let language = info.trim_start();
    let len = language.find(char::is_whitespace).unwrap_or(language.len());
    let start = line.len() - language.len();
    (len != 0).then_some(start..start + len)
}

pub(in crate::view::wiki) fn replace_diagram(
    body: &str,
    block: &Block,
    original: &str,
    code: &str,
) -> Option<String> {
    if body.get(block.code.clone())? != original {
        return None;
    }
    let code = compact_code(code)?;
    let header = body.get(block.range.start..block.code.start)?;
    let language = fence_language(header)?;
    let line_start = body[..block.range.start].rfind('\n').map_or(0, |i| i + 1);
    let mut next = body.to_owned();
    next.replace_range(
        block.code.clone(),
        &indent_code(
            &code,
            &body[line_start..block.range.start],
            header.ends_with("\r\n"),
            original.ends_with('\r'),
        ),
    );
    next.replace_range(
        block.range.start + language.start..block.range.start + language.end,
        "sema",
    );
    checked_diagram(next, block.range.start, &code)
}

fn indent_code(code: &str, indent: &str, crlf: bool, trailing_cr: bool) -> String {
    let indent = if indent.bytes().all(|byte| matches!(byte, b' ' | b'\t')) {
        indent
    } else {
        ""
    };
    let separator = if crlf { "\r\n" } else { "\n" };
    let mut out = code
        .lines()
        .map(|line| format!("{indent}{line}"))
        .collect::<Vec<_>>()
        .join(separator);
    if trailing_cr {
        out.push('\r');
    }
    out
}

fn insert_native_diagram(body: &str, at: usize, code: &str) -> Option<String> {
    let code = compact_code(code)?;
    let (generated, range) = insertion(body, at, Kind::Draw)?;
    let relative = range.start - at..range.end - at;
    let language = fence_language(generated[..relative.start].trim_start_matches('\n'))?;
    let leading = usize::from(generated.starts_with('\n'));
    let mut generated = generated;
    generated.replace_range(relative, &code);
    generated.replace_range(leading + language.start..leading + language.end, "sema");
    let mut next = body.to_owned();
    next.insert_str(at, &generated);
    checked_diagram(next, at + leading, &code)
}

fn checked_diagram(next: String, start: usize, code: &str) -> Option<String> {
    let expected = serde_json::from_str::<serde_json::Value>(code).ok()?;
    blocks(&next).into_iter().find(|block| {
        block.range.start == start
            && next
                .get(block.code.clone())
                .and_then(|code| serde_json::from_str::<serde_json::Value>(code).ok())
                .as_ref()
                == Some(&expected)
    })?;
    Some(next)
}

use draw_view::DrawView;

pub(super) struct Draft {
    code: String,
    selection: Option<String>,
    deletion: Option<native::Deletion>,
    link_from: Option<String>,
    linking: bool,
    shape: BlockShape,
    renaming: Option<String>,
    drag: draw_view::DragState,
    undo: Vec<String>,
    redo: Vec<String>,
    source_editor: Option<Entity<EditorState>>,
    pending_template: Option<usize>,
    suggest_example: bool,
    name: Entity<InputState>,
    focus: FocusHandle,
    replacement_body: Option<String>,
    baseline_body: String,
}

impl Draft {
    fn replace_code(&mut self, code: String) {
        if self.code == code {
            return;
        }
        if self.undo.len() == 32 {
            self.undo.remove(0);
        }
        self.undo.push(std::mem::replace(&mut self.code, code));
        self.redo.clear();
        self.deletion = None;
    }
}

impl Desk {
    pub(in crate::view::wiki) fn start_native_diagram(
        &mut self,
        block: Block,
        original: String,
        replacement_body: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &self.wiki.editor else {
            return;
        };
        let baseline_body = editor.body.read(cx).value().to_string();
        let new_diagram = replacement_body.is_some();
        let code = if native::is_native(&original) {
            original.clone()
        } else {
            match legacy::convert(&original) {
                Ok(code) => code,
                Err(error) => {
                    self.error = Some(error);
                    cx.notify();
                    return;
                }
            }
        };
        let name = cx.new(|cx| InputState::new(win, cx).placeholder("Название объекта"));
        cx.subscribe_in(&name, win, |desk, field, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && desk
                    .native_draft()
                    .is_some_and(|state| state.name == *field)
            {
                desk.rename_native_object(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        win.focus(&focus, cx);
        self.wiki.advice.clear();
        self.wiki.diagram_edit = Some(draft::Draft {
            block,
            original: original.clone(),
            input: draft::Surface::Native(Draft {
                code,
                selection: None,
                deletion: None,
                link_from: None,
                linking: false,
                shape: BlockShape::default(),
                renaming: None,
                drag: Default::default(),
                undo: Vec::new(),
                redo: Vec::new(),
                source_editor: None,
                pending_template: None,
                suggest_example: new_diagram,
                name,
                focus,
                replacement_body,
                baseline_body,
            }),
        });
        self.error = None;
        if new_diagram {
            self.set_native_code_mode(true, win, cx);
        }
        cx.notify();
    }

    fn edit_native_diagram(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.wiki.diagram_edit else {
            return;
        };
        let draft::Surface::Native(state) = &mut draft.input else {
            return;
        };
        match native::apply(&state.code, edit, state.shape.name()) {
            Ok(code) => {
                state.replace_code(code);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn native_draft(&self) -> Option<&Draft> {
        match &self.wiki.diagram_edit.as_ref()?.input {
            draft::Surface::Native(state) => Some(state),
            _ => None,
        }
    }

    fn native_draft_mut(&mut self) -> Option<&mut Draft> {
        match &mut self.wiki.diagram_edit.as_mut()?.input {
            draft::Surface::Native(state) => Some(state),
            _ => None,
        }
    }

    fn rename_native_object(&mut self, cx: &mut Context<Self>) {
        self.flush_native_rename(cx);
    }

    fn flush_native_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.native_draft() else {
            return false;
        };
        let Some(id) = state.renaming.clone() else {
            return true;
        };
        let label = state.name.read(cx).value().to_string();
        self.edit_native_diagram(Edit::Rename { id, label }, cx);
        if self.error.is_some() {
            return false;
        }
        if let Some(state) = self.native_draft_mut() {
            state.renaming = None;
        }
        true
    }

    fn step_native_history(&mut self, redo: bool, cx: &mut Context<Self>) {
        let Some(state) = self.native_draft_mut() else {
            return;
        };
        let (from, to) = if redo {
            (&mut state.redo, &mut state.undo)
        } else {
            (&mut state.undo, &mut state.redo)
        };
        let Some(code) = from.pop() else { return };
        to.push(std::mem::replace(&mut state.code, code));
        state.selection = None;
        state.deletion = None;
        state.link_from = None;
        state.linking = false;
        state.renaming = None;
        self.error = None;
        cx.notify();
    }

    fn request_native_deletion(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.native_draft_mut() else {
            return;
        };
        let Some(id) = state.selection.as_deref() else {
            return;
        };
        if state.linking || state.renaming.is_some() || state.source_editor.is_some() {
            return;
        }
        match native::delete_object(&state.code, id) {
            Ok(deletion) => {
                state.deletion = Some(deletion);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn confirm_native_deletion(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.native_draft_mut() else {
            return;
        };
        let Some(deletion) = state.deletion.take() else {
            return;
        };
        state.replace_code(deletion.code);
        state.selection = None;
        self.error = None;
        cx.notify();
    }

    fn native_deletion_confirmation(
        &self,
        deletion: &native::Deletion,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = match (deletion.block, deletion.label.trim().is_empty()) {
            (true, false) => format!("Удалить блок «{}»?", deletion.label),
            (false, false) => format!("Удалить стрелку «{}»?", deletion.label),
            (false, true) => "Удалить выбранную стрелку?".into(),
            (true, true) => "Удалить выбранный блок?".into(),
        };
        v_flex()
            .gap(px(5.))
            .rounded_md()
            .border_1()
            .border_color(c(pal::BORDER))
            .p(px(8.))
            .child(text(&title, 14., pal::TEXT).whitespace_normal().line_clamp(2))
            .child(text(&format!("Будет удалено связей: {}.", deletion.links), 13., pal::TEXT))
            .when(deletion.detached > 0, |panel| panel.child(text(
                "Вложенные объекты сохранятся на прежних местах и выйдут из удаляемого блока.",
                12., pal::MUTED,
            ).whitespace_normal()))
            .child(text(
                "Комментарии и задачи сохранятся, но их привязки к удалённым объектам будут недоступны. До применения к странице «Отменить» восстановит объекты и привязки.",
                12., pal::MUTED,
            ).whitespace_normal())
            .child(h_flex().flex_wrap().gap(px(6.))
                .child(Button::new("native-delete-cancel").small().ghost().label("Отмена")
                    .on_click(cx.listener(|desk, _, _, cx| {
                        if let Some(state) = desk.native_draft_mut() {
                            state.deletion = None;
                            cx.notify();
                        }
                    })))
                .child(Button::new("native-delete-confirm").small().outline().label("Удалить")
                    .on_click(cx.listener(|desk, _, _, cx| desk.confirm_native_deletion(cx)))))
            .into_any_element()
    }

    fn handle_native_canvas(
        &mut self,
        event: draw_view::CanvasEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use draw_view::CanvasEvent;
        let Some(state) = self.native_draft_mut() else {
            return;
        };
        state.deletion = None;
        match event {
            CanvasEvent::Select { object, .. } => {
                state.selection = object.clone();
                if state.linking
                    && let Some(target) = object
                {
                    let is_block = DrawView::parse(&state.code)
                        .is_some_and(|view| view.vertex_origin(&target).is_some());
                    if is_block {
                        if let Some(source) = &state.link_from {
                            if source != &target {
                                let source = source.clone();
                                state.linking = false;
                                state.link_from = None;
                                self.edit_native_diagram(
                                    Edit::Link {
                                        source,
                                        target,
                                        label: String::new(),
                                    },
                                    cx,
                                );
                            }
                        } else {
                            state.link_from = Some(target);
                        }
                    }
                }
            }
            CanvasEvent::DoubleClick { object, x, y } if !state.linking => {
                if let Some(id) = object {
                    let name = DrawView::parse(&state.code)
                        .and_then(|view| view.objects.into_iter().find(|obj| obj.id == id))
                        .map_or_else(String::new, |object| object.label);
                    state.selection = Some(id.clone());
                    state.renaming = Some(id);
                    state.name.update(cx, |field, cx| {
                        field.set_value(name, win, cx);
                        field.focus(win, cx);
                    });
                } else {
                    self.edit_native_diagram(
                        Edit::Add {
                            x,
                            y,
                            label: "Новый блок".into(),
                        },
                        cx,
                    );
                }
            }
            CanvasEvent::Move { id, x, y } if !state.linking => {
                state.selection = Some(id.clone());
                self.edit_native_diagram(Edit::Move { id, x, y }, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn native_diagram_panel(
        &self,
        draft: &draft::Draft,
        state: &Draft,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = draft.block.range.start;
        let zoom = self.wiki.zoom.get(&key).copied().unwrap_or(100);
        let view = DrawView::parse(&state.code);
        let coordinates = view.as_ref().map(DrawView::new_block_origin);
        let source_mode = state.source_editor.is_some();
        let geometry_only = native::notation_source(&state.code).is_none()
            && state
                .undo
                .iter()
                .any(|entry| native::notation_source(entry).is_some());
        let tools = h_flex()
            .items_center()
            .flex_wrap()
            .gap(px(5.))
            .child(
                Button::new("native-add")
                    .small()
                    .ghost()
                    .label("Добавить блок")
                    .disabled(coordinates.is_none() || state.linking)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if let Some((x, y)) = coordinates {
                            desk.edit_native_diagram(
                                Edit::Add {
                                    x,
                                    y,
                                    label: "Новый блок".into(),
                                },
                                cx,
                            );
                        }
                    })),
            )
            .child({
                use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
                let owner = cx.weak_entity();
                Button::new("native-shape")
                    .small()
                    .ghost()
                    .label(match state.shape {
                        BlockShape::Rectangle => "Прямоугольник ▾",
                        BlockShape::Diamond => "Ромб ▾",
                        BlockShape::Oval => "Овал ▾",
                    })
                    .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                        for (shape, label) in [
                            (BlockShape::Rectangle, "Прямоугольник"),
                            (BlockShape::Diamond, "Ромб"),
                            (BlockShape::Oval, "Овал"),
                        ] {
                            let owner = owner.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |desk, cx| {
                                        if let Some(state) = desk.native_draft_mut() {
                                            state.shape = shape;
                                            cx.notify();
                                        }
                                    });
                                }));
                        }
                        menu
                    })
            })
            .child(
                Button::new("native-link")
                    .small()
                    .ghost()
                    .label(if state.linking {
                        "Отменить соединение"
                    } else {
                        "Соединить блоки"
                    })
                    .on_click(cx.listener(|desk, _, _, cx| {
                        let Some(state) = desk.native_draft_mut() else {
                            return;
                        };
                        state.deletion = None;
                        state.linking = !state.linking;
                        state.renaming = None;
                        state.link_from = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("native-delete")
                    .small()
                    .ghost()
                    .label("Удалить объект")
                    .disabled(
                        state.selection.is_none()
                            || state.linking
                            || state.renaming.is_some()
                            || state.deletion.is_some(),
                    )
                    .on_click(cx.listener(|desk, _, _, cx| desk.request_native_deletion(cx))),
            )
            .child(
                Button::new("native-undo")
                    .small()
                    .ghost()
                    .label("Отменить")
                    .disabled(state.undo.is_empty())
                    .on_click(cx.listener(|desk, _, _, cx| desk.step_native_history(false, cx))),
            )
            .child(
                Button::new("native-redo")
                    .small()
                    .ghost()
                    .label("Повторить")
                    .disabled(state.redo.is_empty())
                    .on_click(cx.listener(|desk, _, _, cx| desk.step_native_history(true, cx))),
            )
            .child(div().flex_1())
            .child(self.draw_zoom(key, zoom, cx))
            .when_some(view.clone(), |tools, view| {
                tools.child(self.draw_fullscreen_button(
                    "native-full-open",
                    view,
                    state.selection.as_deref(),
                    None,
                    cx,
                ))
            });
        let graphic = match view {
            Some(view) => draw_view::interactive(
                view,
                key,
                state.selection.as_deref(),
                zoom as f32 / 100.,
                &state.drag,
                cx,
                Desk::handle_native_canvas,
            ),
            None => text(
                "Геометрия этой схемы недоступна для встроенного редактирования.",
                14.,
                pal::MUTED,
            )
            .into_any_element(),
        };
        v_flex().id("native-diagram-editor").track_focus(&state.focus)
            .size_full().min_h_0().min_w_0().p(px(16.)).gap(px(10.))
            .on_key_down(cx.listener(|desk, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key != "escape" { return; }
                let Some(state) = desk.native_draft_mut() else { return };
                if !state.linking && state.renaming.is_none() && state.deletion.is_none() { return; }
                state.deletion = None;
                state.linking = false;
                state.link_from = None;
                state.renaming = None;
                win.focus(&state.focus, cx);
                desk.error = None;
                cx.stop_propagation();
                cx.notify();
            }))
            .child(h_flex().flex_wrap().gap(px(8.))
                .child(text("Схема Сёмы", 18., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .child(div().flex_1())
                .child(Button::new("native-visual").small()
                    .when(!source_mode, |button| button.primary())
                    .label("Схема")
                    .on_click(cx.listener(|desk, _, win, cx| desk.set_native_code_mode(false, win, cx))))
                .child(Button::new("native-code").small()
                    .when(source_mode, |button| button.primary())
                    .label("Код")
                    .on_click(cx.listener(|desk, _, win, cx| desk.set_native_code_mode(true, win, cx))))
                .child(Button::new("native-cancel").ghost().label("Отмена").on_click(cx.listener(|desk, _, _, cx| {
                    desk.wiki.diagram_edit = None;
                    desk.error = None;
                    cx.notify();
                })))
                .child(Button::new("native-save").primary().label("Применить к странице").disabled(state.deletion.is_some()).on_click(cx.listener(|desk, _, win, cx| {
                    if !desk.flush_native_rename(cx) || !desk.commit_native_code(cx) { return; }
                    let (Some(editor), Some(draft)) = (&desk.wiki.editor, &desk.wiki.diagram_edit) else { return };
                    let draft::Surface::Native(state) = &draft.input else { return };
                    let body = editor.body.read(cx).value().to_string();
                    let next = if let Some(insert_body) = &state.replacement_body {
                        (body == state.baseline_body)
                            .then(|| insert_native_diagram(insert_body, draft.block.range.start, &state.code))
                            .flatten()
                    } else {
                        replace_diagram(&body, &draft.block, &draft.original, &state.code)
                    };
                    let Some(next) = next else {
                        desk.error = Some("Документ изменился. Откройте актуальную схему перед применением.".into());
                        cx.notify();
                        return;
                    };
                    if next != body {
                        editor.body.update(cx, |field, cx| {
                            field.set_selections(vec![(0..body.len(), false)], cx);
                            field.replace(next, win, cx);
                        });
                    }
                    desk.wiki.diagram_edit = None;
                    desk.wiki.reading = true;
                    desk.error = None;
                    desk.wiki_changed(cx);
                }))))
            .when(geometry_only, |panel| panel.child(text(
                "Холст изменён. Схема теперь редактируется в JSON. Отмена вернёт текстовый исходник.",
                12., pal::MUTED,
            ).whitespace_normal()))
            .when(source_mode, |panel| panel.child(self.native_code_panel(state, key, width >= px(820.), cx)))
            .when(!source_mode, |panel| panel
                .child(tools)
                .when_some(state.deletion.as_ref(), |panel, deletion| panel.child(self.native_deletion_confirmation(deletion, cx)))
                .child(text(if state.linking {
                    if state.link_from.is_some() {
                        "Выберите блок, в который должна идти стрелка."
                    } else {
                        "Выберите начальный блок."
                    }
                } else {
                    "Перетащите блок мышью. Двойной щелчок по фону добавляет блок, по объекту — открывает его название."
                }, 12., pal::MUTED))
                .when(state.renaming.is_some(), |panel| panel.child(h_flex().items_center().gap(px(6.))
                    .child(Input::new(&state.name).w(px(250.)).aria_label("Название объекта"))
                    .child(Button::new("native-rename").small().label("Сохранить название")
                        .on_click(cx.listener(|desk, _, _, cx| desk.rename_native_object(cx))))
                    .child(Button::new("native-rename-cancel").small().ghost().label("Отмена")
                        .on_click(cx.listener(|desk, _, _, cx| {
                            if let Some(state) = desk.native_draft_mut() {
                                state.renaming = None;
                                cx.notify();
                            }
                        })))))
                .child(div().flex_1().min_w_0().min_h_0().overflow_hidden().child(graphic)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BlockShape, DrawView, Edit, apply, blocks, insert_native_diagram, replace_diagram, starter,
    };

    #[test]
    fn native_edit_preserves_ids_and_renders_shapes() {
        let original = starter().unwrap();
        let initial = DrawView::parse(&original).unwrap();
        assert_eq!(initial.objects.len(), 0);
        for shape in [BlockShape::Rectangle, BlockShape::Diamond, BlockShape::Oval] {
            let code = super::native::apply(
                &original,
                Edit::Add {
                    x: 420.,
                    y: 80.,
                    label: "Форма < A".into(),
                },
                shape.name(),
            )
            .unwrap();
            let json: serde_json::Value = serde_json::from_str(&code).unwrap();
            let encoded_shape = json["blocks"][0]
                .get("shape")
                .and_then(serde_json::Value::as_str);
            assert_eq!(
                encoded_shape,
                (shape != BlockShape::Rectangle).then_some(shape.name()),
            );
            assert_eq!(encoded_shape.unwrap_or("rectangle"), shape.name());
            let view = DrawView::parse(&code).unwrap();
            assert_eq!(view.page_id, initial.page_id);
            let id = view.objects[0].id.clone();
            assert_eq!(view.objects[0].label, "Форма < A");
            let moved = apply(
                &code,
                Edit::Move {
                    id: id.clone(),
                    x: 70.,
                    y: 80.,
                },
            )
            .unwrap();
            assert_eq!(
                DrawView::parse(&moved).unwrap().vertex_origin(&id),
                Some((70., 80.))
            );
        }
    }

    #[test]
    fn migrates_fence_without_changing_indent_or_neighbors() {
        let source = "до\n\n  ~~~~drawio meta\n  <mxGraphModel/>\n  ~~~~\n\nпосле";
        let block = blocks(source).remove(0);
        let code = starter().unwrap();
        let migrated = replace_diagram(source, &block, &source[block.code.clone()], &code).unwrap();
        assert!(migrated.starts_with("до\n\n  ~~~~sema meta\n  {"));
        assert!(migrated.ends_with("\n  ~~~~\n\nпосле"));
        assert!(replace_diagram(source, &block, "stale", &code).is_none());
    }

    #[test]
    fn inserts_native_fence_at_nonzero_offset() {
        let source = "до\n\n";
        let result = insert_native_diagram(source, source.len(), &starter().unwrap()).unwrap();
        assert!(result.starts_with("до\n\n```sema\n{"));
    }
}
