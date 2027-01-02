use super::*;
use std::ops::Range;

pub(super) struct Active {
    start: usize,
    field: Entity<EditorState>,
}

#[derive(Clone, Debug)]
pub(super) struct Snippet {
    pub range: Range<usize>,
    lang: String,
    code: String,
    open: String,
    close: String,
    marker: char,
    newline: &'static str,
}

impl Snippet {
    fn render(&self, value: &str) -> String {
        let longest = value
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.chars().all(|c| c == self.marker).then_some(line.len())
            })
            .max()
            .unwrap_or(0);
        let extend = |line: &str| {
            let at = line.find(self.marker).unwrap();
            let n = line[at..].chars().take_while(|c| *c == self.marker).count();
            let extra = (longest + 1).saturating_sub(n);
            format!(
                "{}{}{}",
                &line[..at],
                self.marker.to_string().repeat(extra),
                &line[at..]
            )
        };
        let nl = self.newline;
        let mut raw = extend(&self.open) + nl;
        if !value.is_empty() {
            raw.push_str(&value.replace("\r\n", "\n").replace('\n', nl));
            raw.push_str(nl);
        }
        raw + &extend(&self.close)
    }
}

// Только завершённые блоки верхнего уровня. Вложенная разметка и схемы
// принадлежат своим редакторам.
pub(super) fn blocks(body: &str, origin: usize) -> Vec<Snippet> {
    use markdown::mdast::Node;
    if !body[origin..].contains("```") && !body[origin..].contains("~~~") {
        return vec![];
    }
    let Ok(Node::Root(root)) = markdown::to_mdast(&body[origin..], &markdown::ParseOptions::gfm())
    else {
        return vec![];
    };
    root.children
        .into_iter()
        .filter_map(|node| {
            let Node::Code(code) = node else { return None };
            let lang = code.lang.unwrap_or_default();
            if diagrams::Kind::resolve(&lang.to_ascii_lowercase()).is_some() {
                return None;
            }
            let pos = code.position?;
            let range = origin + pos.start.offset..origin + pos.end.offset;
            let raw = body.get(range.clone())?;
            let (open, rest) = raw.split_once('\n')?;
            let newline = if open.ends_with('\r') { "\r\n" } else { "\n" };
            let open = open.trim_end_matches('\r');
            let marker = open.trim_start().chars().next()?;
            let count = open
                .trim_start()
                .chars()
                .take_while(|c| *c == marker)
                .count();
            let (value, close) = rest.rsplit_once('\n').unwrap_or(("", rest));
            if !matches!(marker, '`' | '~')
                || count < 3
                || close.trim().len() < count
                || !close.trim().chars().all(|c| c == marker)
            {
                return None;
            }
            Some(Snippet {
                range,
                lang,
                open: open.into(),
                close: close.into(),
                marker,
                newline,
                code: value.trim_end_matches('\r').replace("\r\n", "\n"),
            })
        })
        .collect()
}

impl Desk {
    fn edit_article_code(&mut self, item: Snippet, win: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(w) = &doc.wiki else { return };
        if self.wiki.editor.is_none() {
            self.start_article_editor(&doc, w, win, cx);
        }
        let Some(editor) = self.wiki.editor.as_ref().filter(|e| e.recovery.is_none()) else {
            cx.notify();
            return;
        };
        let body = editor.body.clone();
        let raw = body.read(cx).value().to_string();
        let Some(mut old) = raw.get(item.range.clone()).map(str::to_owned) else {
            return;
        };
        if !blocks(&raw, diagram_objects::body_start(&raw))
            .iter()
            .any(|b| b.range == item.range && b.code == item.code && b.open == item.open)
        {
            return;
        }
        let start = item.range.start;
        let field = cx.new(|cx| {
            EditorState::new(win, cx)
                .line_number(true)
                .soft_wrap(false)
                .smart_indent(false)
                .default_value(item.code.clone())
        });
        cx.subscribe_in(
            &field,
            win,
            move |this, input, event: &InputEvent, win, cx| {
                if !this
                    .wiki
                    .snippet
                    .as_ref()
                    .is_some_and(|s| s.field == *input)
                {
                    return;
                }
                match event {
                    InputEvent::Blur => {
                        this.wiki.snippet = None;
                        cx.notify();
                    }
                    InputEvent::Change => {
                        let next = item.render(&input.read(cx).value());
                        let range = start..start + old.len();
                        if body.read(cx).value().get(range.clone()) != Some(old.as_str()) {
                            this.error = Some("Текст изменился. Откройте блок заново.".into());
                            cx.notify();
                            return;
                        }
                        body.update(cx, |b, cx| {
                            b.set_selections(vec![(range, false)], cx);
                            b.replace(next.clone(), win, cx);
                        });
                        old = next;
                    }
                    _ => {}
                }
            },
        )
        .detach();
        self.wiki.reading = true;
        self.wiki.snippet = Some(Active {
            start,
            field: field.clone(),
        });
        field.update(cx, |b, cx| b.focus(win, cx));
        cx.notify();
    }
    pub(super) fn article_code(&self, item: Snippet, cx: &mut Context<Self>) -> AnyElement {
        let active = self
            .wiki
            .snippet
            .as_ref()
            .filter(|s| s.start == item.range.start);
        let mut block = v_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .bg(c(pal::SURFACE))
            .rounded_md()
            .border_1()
            .border_color(c(if active.is_some() {
                pal::ACCENT
            } else {
                pal::BORDER
            }))
            .p(px(10.))
            .gap(px(6.));
        let mut head = h_flex().child(
            text(
                if item.lang.is_empty() {
                    "Код"
                } else {
                    &item.lang
                },
                12.,
                pal::MUTED,
            )
            .flex_1(),
        );
        if let Some(active) = active {
            head = head.child(text("Esc · к чтению", 12., pal::MUTED));
            block
                .child(head)
                .child(
                    div()
                        .h(px(
                            (item.code.split('\n').count() as f32 * 22. + 22.).clamp(88., 480.)
                        ))
                        .w_full()
                        .child(
                            MarkdownEditor::new(&active.field)
                                .size_full()
                                .font_family("Menlo")
                                .text_size(px(14.))
                                .line_height(px(22.)),
                        ),
                )
                .into_any_element()
        } else {
            head = head.child(Icon::default().path("icons/pencil.svg").size(px(14.)));
            block = block.child(head).child(
                text(
                    if item.code.is_empty() {
                        "Нажмите, чтобы ввести код"
                    } else {
                        &item.code
                    },
                    14.,
                    pal::TEXT,
                )
                .font_family("Menlo")
                .line_height(px(22.))
                .whitespace_normal(),
            );
            block
                .id(eid(format!("edit-code-{}", item.range.start)))
                .cursor_text()
                .focusable()
                .tab_stop(true)
                .role(accesskit::Role::Button)
                .aria_label("Изменить код")
                .hover(|b| b.border_color(c(pal::ACCENT)))
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.edit_article_code(item.clone(), win, cx)
                }))
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::blocks;
    #[test]
    fn preserve_article() {
        let body = "До\n\n```rust title\r\n  привет\r\n```\r\nПосле";
        let a = blocks(body, 0).remove(0);
        assert_eq!(a.render(&a.code), &body[a.range.clone()]);
        let mut changed = body.to_owned();
        changed.replace_range(a.range.clone(), &a.render("abc\n```\nxyz"));
        assert_eq!(blocks(&changed, 0)[0].code, "abc\n```\nxyz");
        assert!(changed.ends_with("\r\nПосле"));
    }
    #[test]
    fn only_complete_plain_blocks() {
        let body = "~~~\n~~~\n\n```sema\n{}\n```\n\n```go\nunfinished";
        let v = blocks(body, 0);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].render("x"), "~~~\nx\n~~~");
    }
}
