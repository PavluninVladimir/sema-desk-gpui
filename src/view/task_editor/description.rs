use super::*;
use std::ops::Range;

const PREVIEW: &str = "personal-task/preview";
const BODY: &str = "personal-task/details";
const COMMENT: &str = "personal-task/comment";

#[derive(Clone, Copy)]
enum Format {
    Inline(&'static str),
    Lines(&'static str),
    Link,
}
struct Edit {
    range: Range<usize>,
    value: String,
    select: Range<usize>,
}

fn format_edit(raw: &str, mut range: Range<usize>, style: Format) -> Option<Edit> {
    let selection = raw.get(range.clone())?;
    let (value, select) = match style {
        Format::Inline(mark) => {
            let start = range.start;
            let len = mark.len();
            if raw[..start].ends_with(mark)
                && raw[range.end..].starts_with(mark)
                && !(mark == "*"
                    && raw[..start].ends_with("**")
                    && raw[range.end..].starts_with("**"))
            {
                range = start - len..range.end + len;
                (
                    selection.to_owned(),
                    range.start..range.start + selection.len(),
                )
            } else {
                let middle = if selection.is_empty() {
                    "текст"
                } else {
                    selection
                };
                (
                    format!("{mark}{middle}{mark}"),
                    start + len..start + len + middle.len(),
                )
            }
        }
        Format::Lines(prefix) => {
            range.start = raw[..range.start].rfind('\n').map_or(0, |i| i + 1);
            if selection.ends_with('\n') {
                range.end -= 1
            } else if let Some(i) = raw[range.end..].find('\n') {
                range.end += i
            } else {
                range.end = raw.len()
            }
            let lines = &raw[range.clone()];
            let prefixes = lines
                .split('\n')
                .enumerate()
                .map(|(i, line)| {
                    let mark = if prefix == "1. " {
                        format!("{}. ", i + 1)
                    } else {
                        prefix.to_owned()
                    };
                    (mark, line)
                })
                .collect::<Vec<_>>();
            let remove = prefixes.iter().all(|(mark, line)| line.starts_with(mark));
            let value = prefixes
                .into_iter()
                .map(|(mark, line)| {
                    if remove {
                        line[mark.len()..].to_string()
                    } else {
                        format!("{mark}{line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let end = range.start + value.len();
            (
                value,
                if lines.is_empty() {
                    end..end
                } else {
                    range.start..end
                },
            )
        }
        Format::Link => {
            let label = if selection.is_empty() {
                "Ссылка"
            } else {
                selection
            };
            let url = "https://";
            let pos = range.start + label.len() + 3;
            (format!("[{label}]({url})"), pos..pos + url.len())
        }
    };
    Some(Edit {
        range,
        value,
        select,
    })
}

impl Desk {
    fn format_description(&mut self, style: Format, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.values.contains_key(PREVIEW) {
            return;
        }
        if let Some(input) = self.areas.get(BODY) {
            input.update(cx, |field, cx| {
                if let Some(edit) = format_edit(&field.value(), field.selected_range(), style) {
                    field.set_selections(vec![(edit.range, false)], cx);
                    field.replace(edit.value, win, cx);
                    field.set_selections(vec![(edit.select, false)], cx);
                    field.focus(win, cx);
                }
            });
            cx.notify();
        }
    }
    pub(super) fn task_description(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let input = self.areas.get(BODY)?;
        let preview = self.values.contains_key(PREVIEW);
        let mut tools = h_flex().flex_wrap().w_full().items_center().gap(px(2.));
        if !preview {
            for (name, icon, format) in [
                ("Заголовок", "icons/heading-2.svg", Format::Lines("## ")),
                ("Полужирный", "icons/bold.svg", Format::Inline("**")),
                ("Курсив", "icons/italic.svg", Format::Inline("*")),
                (
                    "Зачёркнутый",
                    "icons/strikethrough.svg",
                    Format::Inline("~~"),
                ),
                (
                    "Маркированный список",
                    "icons/list.svg",
                    Format::Lines("- "),
                ),
                (
                    "Нумерованный список",
                    "icons/list-ordered.svg",
                    Format::Lines("1. "),
                ),
                ("Цитата", "icons/quote.svg", Format::Lines("> ")),
                ("Код", "icons/code.svg", Format::Inline("`")),
                ("Ссылка", "icons/link.svg", Format::Link),
            ] {
                tools = tools.child(
                    Button::new(eid(format!("task-format-{name}")))
                        .small()
                        .ghost()
                        .icon(Icon::default().path(icon).size(px(16.)))
                        .tooltip(name)
                        .accessibility_label(name)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |desk, _, win, cx| {
                            desk.format_description(format, win, cx)
                        })),
                );
            }
        }
        let toggle = Button::new("task-preview")
            .small()
            .ghost()
            .label(if preview {
                "Редактировать"
            } else {
                "Просмотр"
            })
            .disabled(self.busy)
            .on_click(cx.listener(|desk, _, win, cx| {
                if desk.values.remove(PREVIEW).is_none() {
                    desk.values.insert(PREVIEW.into(), "yes".into());
                } else if let Some(body) = desk.areas.get(BODY) {
                    body.update(cx, |b, cx| b.focus(win, cx));
                }
                cx.notify();
            }));
        let mut panel = v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .rounded(px(9.))
            .border_1()
            .border_color(c(pal::BORDER))
            .overflow_hidden();
        if preview {
            let raw = input.read(cx).value().to_string();
            let content = if raw.trim().is_empty() {
                text("Пока нет описания", 14., pal::MUTED).into_any_element()
            } else {
                gpui_kit::component::text::TextView::markdown("task-description-preview", raw)
                    .image_source(|_| "icons/image.svg".into())
                    .selectable(true)
                    .on_link_click(|url, _, _, cx| {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            cx.open_url(url)
                        }
                    })
                    .into_any_element()
            };
            panel = panel.child(div().w_full().p(px(12.)).min_h(px(80.)).child(content));
        } else {
            panel = panel
                .child(
                    tools
                        .px(px(6.))
                        .py(px(4.))
                        .bg(c(pal::SURFACE))
                        .border_b_1()
                        .border_color(c(pal::BORDER)),
                )
                .child(resize::field(
                    "details",
                    input,
                    Textarea::new(input)
                        .aria_label("Описание задачи")
                        .appearance(false)
                        .disabled(self.busy),
                    cx,
                ));
        }
        Some(
            v_flex()
                .w_full()
                .flex_none()
                .gap(px(5.))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(title("Описание"))
                        .child(toggle),
                )
                .child(panel)
                .into_any_element(),
        )
    }

    pub(super) fn task_discussion(
        &self,
        history: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let input = self.areas.get(COMMENT)?;
        let mut block = v_flex()
            .w_full()
            .flex_none()
            .gap(px(8.))
            .border_t_1()
            .border_color(c(pal::BORDER))
            .pt(px(12.))
            .child(title("Комментарии"));
        let is_new = self.screen.starts_with("tasks:personal~new");
        let empty = input.read(cx).value().trim().is_empty();
        block = block
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div().min_w_0().flex_1().child(resize::field(
                            "comment",
                            input,
                            Textarea::new(input)
                                .aria_label("Новый комментарий")
                                .disabled(self.busy),
                            cx,
                        )),
                    )
                    .child(
                        Button::new("task-comment-save")
                            .outline()
                            .label(if is_new {
                                "Создать с комментарием"
                            } else {
                                "Добавить комментарий"
                            })
                            .disabled(self.busy || empty)
                            .tooltip("Сохранить задачу вместе с комментарием")
                            .on_click(
                                cx.listener(|desk, _, win, cx| desk.save_task_card(true, win, cx)),
                            ),
                    ),
            )
            .when(!empty, |v| {
                v.child(text(
                    "Вместе с комментарием сохранятся все изменения задачи.",
                    12.,
                    pal::MUTED,
                ))
            });
        if let Some(log) = history {
            let mut messages: Vec<(String, String)> = Vec::new();
            for line in log.lines() {
                let (meta, body) = line
                    .split_once(" · Я · ")
                    .map_or((String::new(), line), |(at, msg)| {
                        (format!("Я · {at}"), msg)
                    });
                if meta.is_empty()
                    && let Some((_, previous)) = messages.last_mut()
                {
                    previous.push('\n');
                    previous.push_str(body);
                } else {
                    messages.push((meta, body.to_owned()));
                }
            }
            for (meta, body) in messages.into_iter().rev() {
                block = block.child(
                    v_flex()
                        .w_full()
                        .gap(px(3.))
                        .when(!meta.is_empty(), |v| v.child(text(&meta, 12., pal::MUTED)))
                        .child(text(&body, 14., pal::TEXT)),
                );
            }
        }
        Some(block.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Format, format_edit};
    #[test]
    fn inline_and_link_keep_unicode_boundaries() {
        let text = "📌 Пример";
        let a = format_edit(text, 5..text.len(), Format::Inline("**")).unwrap();
        let mut raw = text.to_owned();
        raw.replace_range(a.range, &a.value);
        assert_eq!(&raw[a.select.clone()], "Пример");
        let b = format_edit(&raw, a.select, Format::Inline("**")).unwrap();
        raw.replace_range(b.range, &b.value);
        assert_eq!(raw, text);
        let c = format_edit(text, 0..text.len(), Format::Link).unwrap();
        assert_eq!(&c.value[c.select], "https://");
    }
    #[test]
    fn lists_toggle_complete_lines() {
        let raw = "Раз\nДва\nТри";
        let edit = format_edit(raw, 2.."Раз\nДва\n".len(), Format::Lines("1. ")).unwrap();
        assert_eq!(edit.value, "1. Раз\n2. Два");
        let back = format_edit(&edit.value, edit.select, Format::Lines("1. ")).unwrap();
        assert_eq!(back.value, "Раз\nДва");
    }
}
