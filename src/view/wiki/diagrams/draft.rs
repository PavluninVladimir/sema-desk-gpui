use super::*;
mod canvas;
use canvas::Canvas;
pub(in crate::view::wiki) struct Draft {
    pub(super) block: Block,
    pub(super) original: String,
    pub(super) input: Surface,
}
pub(super) enum Surface {
    Native(draw_edit::Draft),
    Code(Entity<EditorState>),
    Visual(Canvas),
}
pub(super) fn valid(body: &str, block: &Block, original: &str, code: &str) -> bool {
    if original.is_empty()
        || body.get(block.code.clone()) != Some(original)
        || code.trim().is_empty()
    {
        return false;
    }
    let mut next = body.to_owned();
    next.replace_range(block.code.clone(), code);
    blocks(&next).iter().any(|b| {
        b.kind == block.kind
            && b.code.start == block.code.start
            && next.get(b.code.clone()) == Some(code)
    })
}
impl Desk {
    pub(super) fn graph_view(&self, d: &Diagram, key: usize, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.wiki.zoom.get(&key).copied().unwrap_or(100);
        let button = |delta: i32, label: &'static str, cx: &mut Context<Self>| {
            Button::new(eid(format!("scale-{key}-{delta}")))
                .small()
                .ghost()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.wiki.zoom.insert(
                        key,
                        if delta == 0 {
                            100
                        } else {
                            (scale + delta).clamp(50, 180)
                        },
                    );
                    cx.notify()
                }))
        };
        v_flex()
            .min_w_0()
            .w_full()
            .child(graph::preview(d, key, scale as f32 / 100.))
            .child(
                h_flex()
                    .justify_end()
                    .child(button(-10, "−", cx))
                    .child(text(&format!("{scale} %"), 13., pal::MUTED))
                    .child(button(10, "+", cx))
                    .child(button(0, "Сбросить", cx)),
            )
            .into_any_element()
    }
    pub(in crate::view::wiki) fn start_diagram(
        &mut self,
        block: Block,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = &self.wiki.editor else { return };
        let body = e.body.read(cx).value();
        let Some(raw) = body.get(block.code.clone()) else {
            return;
        };
        let original = raw.to_owned();
        if block.kind == Kind::Draw {
            self.start_native_diagram(block, original, None, win, cx);
            return;
        }
        if block.kind.visual() {
            self.open_canvas(block, original, None, win, cx);
            return;
        }
        let input = cx.new(|cx| {
            EditorState::new(win, cx)
                .line_number(false)
                .soft_wrap(true)
                .smart_indent(false)
                .default_value(original.clone())
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        input.update(cx, |field, cx| field.focus(win, cx));
        self.wiki.advice.clear();
        self.wiki.diagram_edit = Some(Draft {
            block,
            original,
            input: Surface::Code(input),
        });
        cx.notify()
    }
    pub(in crate::view::wiki) fn diagram_editor(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = self.wiki.diagram_edit.as_ref().unwrap();
        let input = match &d.input {
            Surface::Code(input) => input,
            Surface::Visual(_) => return self.canvas_panel(cx),
            Surface::Native(native) => return self.native_diagram_panel(d, native, width, cx),
        };
        let code = input.read(cx).value();
        let graph = Diagram::parse(d.block.kind, &code);
        let header = h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(text("Изменить схему", 18., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(text(d.block.kind.label(), 14., pal::ACCENT))
            .child(div().flex_1())
            .child(
                Button::new("cancel-diagram")
                    .ghost()
                    .label("Отмена")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.diagram_edit = None;
                        this.error = None;
                        cx.notify()
                    })),
            )
            .child(
                Button::new("save-diagram")
                    .primary()
                    .label("Сохранить схему")
                    .on_click(cx.listener(|this, _, win, cx| {
                        let (Some(e), Some(d)) = (&this.wiki.editor, &this.wiki.diagram_edit)
                        else {
                            return;
                        };
                        let Surface::Code(input) = &d.input else {
                            return;
                        };
                        let code = input.read(cx).value().to_string();
                        if !valid(&e.body.read(cx).value(), &d.block, &d.original, &code) {
                            this.error = Some(
                                "Исходник пуст, содержит границу блока или изменился в документе."
                                    .into(),
                            );
                            cx.notify();
                            return;
                        }
                        let changed = code != d.original;
                        if changed {
                            e.body.update(cx, |b, cx| {
                                b.set_selections(vec![(d.block.code.clone(), false)], cx);
                                b.replace(code, win, cx);
                            });
                        }
                        this.wiki.diagram_edit = None;
                        this.error = None;
                        this.wiki.reading = true;
                        if changed {
                            this.wiki_changed(cx)
                        } else {
                            cx.notify()
                        }
                    })),
            );
        v_flex().size_full().min_h_0().p(px(16.)).gap(px(12.)).child(header)
            .child(div().flex_1().min_h(px(100.)).child(MarkdownEditor::new(input).h(relative(1.)).w_full().font_family("monospace").text_size(px(14.)).line_height(px(22.))))
            .child(text("Предпросмотр",14.,pal::MUTED))
            .child(div().id("diagram-preview").max_h(relative(0.45)).overflow_y_scroll().child(match graph{
                Some(g)=>self.graph_view(&g,d.block.range.start,cx),
                None=>text("Нет структурного просмотра. Сверьте формат и связи. Сохранится исходник.",14.,pal::MUTED).into_any_element()
            })).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{blocks, valid};
    #[test]
    fn prevents_crossing_fences_and_stale_replacements() {
        let body = "~~~mermaid\nflowchart LR\nА-->Б\n~~~\nЕщё";
        let b = blocks(body).remove(0);
        let raw = &body[b.code.clone()];
        assert!(valid(body, &b, raw, "flowchart LR\nА-->В"));
        assert!(!valid(body, &b, "stale", "new"));
        assert!(!valid(body, &b, raw, "узел\n~~~\n# Вне схемы"));
    }
}
