use super::*;

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Answer {
    status: String,
    text: String,
}

#[derive(Default)]
pub(super) struct Advice {
    serial: u64,
    op: &'static str,
    selection: Option<Selection>,
    success: bool,
    role: &'static str,
    text: String,
    open: bool,
    pending: bool,
}
impl Advice {
    pub(super) fn clear(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Default::default()
        };
    }
}

#[derive(Clone)]
struct Selection {
    range: std::ops::Range<usize>,
    original: String,
    revision: u64,
}
impl Selection {
    fn matches(&self, revision: u64, body: &str) -> bool {
        self.revision == revision
            && self.range.start >= properties::end(body)
            && !self.range.is_empty()
            && body.get(self.range.clone()) == Some(self.original.as_str())
    }
}
impl Desk {
    pub(super) fn toggle_wiki_advice(&mut self, cx: &mut Context<Self>) {
        let open = !self.wiki.advice.open;
        self.wiki.advice.clear();
        if open {
            self.wiki.advice.open = true;
            self.wiki.advice.role = "Сёма · Редактор";
            self.wiki.advice.text = if self.wiki.editor.is_some() && !self.wiki.reading {
                "Выделите фрагмент для правки или проверьте весь текст."
            } else {
                "Проверка документа на этом компьютере."
            }
            .into();
        }
        cx.notify()
    }
    fn ask_editor(&mut self, op: &'static str, cx: &mut Context<Self>) {
        let mut selection = None;
        let body = if let Some(e) = &self.wiki.editor {
            let field = e.body.read(cx);
            let body = field.value();
            let range = field.selected_range();
            if !self.wiki.reading && !range.is_empty() && range.start >= properties::end(&body) {
                let Some(raw) = body.get(range.clone()) else {
                    return;
                };
                selection = Some(Selection {
                    original: raw.to_owned(),
                    range,
                    revision: e.serial,
                });
                raw.to_owned()
            } else {
                body[properties::end(&body)..].to_string()
            }
        } else if let Some(w) = self.doc.as_ref().and_then(|d| d.wiki.as_ref()) {
            w.current.body[properties::end(&w.current.body)..].to_string()
        } else {
            return;
        };
        if op != "wiki_document" && selection.is_none() {
            self.wiki.advice.clear();
            let a = &mut self.wiki.advice;
            a.open = true;
            a.role = "Сёма · Редактор";
            a.text = "Сначала выделите текст под свойствами страницы.".into();
            cx.notify();
            return;
        }
        self.ask_wiki(op, body, selection, cx)
    }
    fn apply_advice(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let a = &self.wiki.advice;
        let (Some(e), Some(sel)) = (&self.wiki.editor, &a.selection) else {
            return;
        };
        if !a.success
            || self.wiki.reading
            || !matches!(a.op, "wiki_shorten" | "wiki_clarify")
            || !sel.matches(e.serial, &e.body.read(cx).value())
        {
            return;
        }
        let replacement = a.text.clone();
        e.body.update(cx, |field, cx| {
            field.set_selections(vec![(sel.range.clone(), false)], cx);
            field.replace(replacement, win, cx);
            field.focus(win, cx)
        });
        self.wiki.advice.clear();
        self.wiki_changed(cx)
    }
    pub(super) fn request_wiki_advice(
        &mut self,
        diagram_only: bool,
        body: String,
        cx: &mut Context<Self>,
    ) {
        self.ask_wiki(
            if diagram_only {
                "wiki_diagram"
            } else {
                "wiki_compare"
            },
            body,
            None,
            cx,
        )
    }
    fn ask_wiki(
        &mut self,
        op: &'static str,
        body: String,
        selection: Option<Selection>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            self.error = Some("Нет соединения с Сёмой.".into());
            cx.notify();
            return;
        };
        let screen = self.screen.clone();
        let advice = &mut self.wiki.advice;
        advice.clear();
        advice.op = op;
        advice.selection = selection;
        advice.role = if op == "wiki_compare" {
            "Сверка с текстом"
        } else if op == "wiki_diagram" {
            "Аналитик схем"
        } else {
            "Редактор документа"
        };
        advice.open = true;
        cx.notify();
        if body.trim().is_empty() || body.chars().count() > 16000 {
            advice.text="Для проверки нужен текст от 1 до 16 000 знаков. В редакторе можно выделить фрагмент.".into();
            return;
        }
        let serial = advice.serial;
        advice.pending = true;
        let req = serde_json::json!({"screen":screen,"op":op,"fields":{"body":body}});
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { client.assist::<Answer>(&req) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let a = &mut this.wiki.advice;
                if a.serial != serial || this.screen != screen || !a.open {
                    return;
                }
                a.pending = false;
                a.text = match result {
                    Ok(answer) if !answer.text.trim().is_empty() && answer.status.is_empty() => {
                        a.success = true;
                        answer.text
                    }
                    Ok(answer) if !answer.status.is_empty() => answer.status,
                    _ => "Сёма не ответил. Повторите проверку.".into(),
                };
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn wiki_advice_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("wiki-advice")
            .small()
            .ghost()
            .icon(Icon::default().path("icons/bot.svg"))
            .tooltip("Помощь с текстом · ⌘/Ctrl J")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_wiki_advice(cx)))
    }
    pub(super) fn wiki_advice_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.wiki.advice;
        if !a.open {
            return None;
        }
        let editing = self.wiki.editor.is_some() && !self.wiki.reading;
        let mut actions = h_flex()
            .flex_wrap()
            .gap(px(6.))
            .child(text(a.role, 14., pal::ACCENT).font_weight(FontWeight::SEMIBOLD));
        if !a.pending && !matches!(a.op, "wiki_diagram" | "wiki_compare") {
            for (op, label) in [
                ("wiki_shorten", "Сократить"),
                ("wiki_clarify", "Уточнить"),
                ("wiki_document", "Проверить"),
            ] {
                if editing || op == "wiki_document" {
                    actions =
                        actions.child(
                            Button::new(op).small().outline().label(label).on_click(
                                cx.listener(move |this, _, _, cx| this.ask_editor(op, cx)),
                            ),
                        )
                }
            }
        }
        actions = actions.child(div().flex_1()).child(
            Button::new("close-wiki-advice")
                .small()
                .ghost()
                .label(
                    if a.success && matches!(a.op, "wiki_shorten" | "wiki_clarify") {
                        "Отменить"
                    } else {
                        "Закрыть"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.wiki.advice.clear();
                    cx.notify()
                })),
        );
        let mut panel = v_flex()
            .p(px(12.))
            .gap(px(6.))
            .bg(c(pal::BG))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(actions)
            .child(
                div()
                    .id("wiki-advice-text")
                    .max_h(px(112.))
                    .overflow_y_scroll()
                    .child(text(
                        if a.pending {
                            "Обрабатываю на этом компьютере…"
                        } else {
                            &a.text
                        },
                        14.,
                        pal::TEXT,
                    )),
            );
        if editing
            && a.success
            && matches!(a.op, "wiki_shorten" | "wiki_clarify")
            && let Some(sel) = &a.selection
            && let Some(e) = &self.wiki.editor
        {
            if sel.matches(e.serial, &e.body.read(cx).value()) {
                panel = panel.child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Button::new("wiki-replace")
                                .small()
                                .primary()
                                .label("Заменить")
                                .on_click(
                                    cx.listener(|this, _, win, cx| this.apply_advice(win, cx)),
                                ),
                        )
                        .child(
                            Button::new("wiki-retry")
                                .small()
                                .ghost()
                                .label("Другой вариант")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let a = &this.wiki.advice;
                                    if let Some(s) = a.selection.clone() {
                                        this.ask_wiki(a.op, s.original.clone(), Some(s), cx)
                                    }
                                })),
                        ),
                )
            } else {
                panel = panel.child(text(
                    "Документ изменился. Выделите текст ещё раз.",
                    14.,
                    pal::WARN,
                ))
            }
        }
        Some(panel.into_any_element())
    }
}
#[cfg(test)]
mod tests {
    use super::Selection;
    #[test]
    fn replacement_requires_exact_selection_and_revision() {
        let s = Selection {
            range: 1..5,
            revision: 7,
            original: "Да".into(),
        };
        assert!(s.matches(7, " Да."));
        assert!(!s.matches(8, " Да."));
        assert!(!s.matches(7, " Ты."));
        assert!(!s.matches(7, "."));
    }
}
