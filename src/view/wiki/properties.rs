use super::*;
use serde_yaml_ng::Value;
use std::ops::Range;

pub(super) fn stamp(ts: i64) -> String {
    if ts <= 0 {
        return "Неизвестно".into();
    }
    jiff::Timestamp::from_second(ts)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
pub(super) fn matches_page(p: &WikiPage, q: &str) -> bool {
    if let Some(tag) = q.strip_prefix('#') {
        return p.properties.get("tags").is_some_and(|tags| {
            tags.iter().any(|t| {
                let key = t.to_lowercase();
                key == tag || key.starts_with(&format!("{tag}/"))
            })
        });
    }
    p.title.to_lowercase().contains(q)
        || stamp(p.created).contains(q)
        || stamp(p.updated).contains(q)
        || p.properties.iter().any(|(k, values)| {
            values.iter().any(|v| {
                format!("{k} {}{v}", if k == "tags" { "#" } else { "" })
                    .to_lowercase()
                    .contains(q)
            })
        })
}
pub(super) fn end(body: &str) -> usize {
    let mut lines = body.split_inclusive('\n');
    let Some(head) = lines
        .next()
        .filter(|x| x.trim_end_matches(['\r', '\n']) == "---")
    else {
        return 0;
    };
    let mut n = head.len();
    for line in lines {
        n += line.len();
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return n;
        }
    }
    0
}
fn wiki_folds(body: &str) -> Vec<FoldRange> {
    let n = end(body);
    let mut row = body[..n].lines().count();
    let mut offset = n;
    let mut ranges = vec![];
    if row > 1 {
        ranges.push(FoldRange::new(0, row))
    }
    if body.contains("```") || body.contains("~~~") {
        for b in diagrams::blocks(body)
            .into_iter()
            .filter(|b| b.kind != diagrams::Kind::Mermaid)
        {
            row += body[offset..b.range.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count();
            let height = body[b.range.clone()].lines().count();
            if height > 1 {
                ranges.push(FoldRange::new(row, row + height))
            }
            offset = b.range.start;
        }
    }
    // В обычном режиме длинный адрес картинки можно свернуть под
    // разделяющей пустой строкой, не пряча соседние абзацы и разметку.
    if body[n..].contains("](data:image/") {
        ranges.extend(
            embedded_images::editor_images(body, n).map(|(row, _)| FoldRange::new(row, row + 2)),
        );
        ranges.sort_by_key(|r| r.start_line);
    }
    ranges
}
pub(super) fn fold(b: &mut EditorState, source: bool, cx: &mut Context<EditorState>) {
    let ranges = wiki_folds(&b.value());
    b.apply_highlighter_fold_candidates(ranges.clone(), cx);
    for range in ranges {
        b.set_folded(range.start_line, !source, cx);
    }
}
#[derive(Clone, Debug)]
struct Field {
    key: String,
    value: String,
    kind: usize,
    range: Range<usize>,
}
const KINDS: [&str; 7] = [
    "Текст",
    "Список",
    "Число",
    "Флажок",
    "Дата",
    "Дата и время",
    "Теги",
];
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Null => Some(String::new()),
        _ => None,
    }
}
// Редактируем только отдельные простые ключи. Остальные байты остаются неизменными.
fn fields(body: &str) -> Option<Vec<Field>> {
    let n = end(body);
    if n == 0 {
        return Some(vec![]);
    }
    let raw = &body[..n];
    let mut out = vec![];
    let mut offset = 0;
    let mut spans: Vec<Range<usize>> = vec![];
    for line in raw.split_inclusive('\n') {
        let pos = offset;
        offset += line.len();
        if line.trim() == "---" || line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line.starts_with(char::is_whitespace) || line.starts_with("- ") {
            spans.last_mut()?.end = offset
        } else {
            spans.push(pos..offset)
        }
    }
    for range in spans {
        let m = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(&raw[range.clone()]).ok()?;
        if m.len() != 1 {
            return None;
        }
        let (k, v) = m.iter().next()?;
        let key = k.as_str()?.to_owned();
        let (value, kind) = match v {
            Value::Sequence(v) => match v.iter().map(scalar).collect::<Option<Vec<_>>>() {
                Some(v) => (v.join(", "), if key == "tags" { 6 } else { 1 }),
                None => continue,
            },
            Value::Bool(v) => (v.to_string(), 3),
            Value::Number(v) => (v.to_string(), 2),
            Value::String(s)
                if s.parse::<jiff::civil::Date>().is_ok()
                    || matches!(key.as_str(), "Дата" | "Дата проверки" | "Дата принятия") =>
            {
                (s.clone(), 4)
            }
            Value::String(s)
                if s.contains('T') && s.parse::<jiff::civil::DateTime>().is_ok()
                    || key == "Дата встречи" =>
            {
                (s.clone(), 5)
            }
            _ => match scalar(v) {
                Some(s) => (s, 0),
                None => continue,
            },
        };
        out.push(Field {
            key,
            value,
            kind,
            range,
        })
    }
    Some(out)
}
fn encode(value: &str, kind: usize) -> Option<String> {
    let v = value.trim();
    match kind {
        1 | 6 => serde_json::to_string(
            &v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>(),
        )
        .ok(),
        2 => serde_json::from_str::<serde_json::Number>(v)
            .ok()
            .map(|n| n.to_string()),
        3 => v.parse::<bool>().ok().map(|b| b.to_string()),
        4 if !v.is_empty() && v.parse::<jiff::civil::Date>().is_err() => None,
        5 if !v.is_empty()
            && v.parse::<jiff::civil::DateTime>().is_err()
            && v.parse::<jiff::Timestamp>().is_err() =>
        {
            None
        }
        _ => serde_json::to_string(value).ok(),
    }
}
fn patch(body: &str, key: &str, value: Option<&str>, old: Option<&str>) -> Option<String> {
    let fs = fields(body)?;
    let key = key.trim();
    if key.is_empty() || fs.iter().any(|f| f.key == key && Some(key) != old) {
        return None;
    }
    let mut raw = body[..end(body)].to_owned();
    let mut line = value
        .map(|s| format!("{}: {s}\n", serde_json::to_string(key).unwrap()))
        .unwrap_or_default();
    if let Some(name) = old {
        let field = fs.iter().find(|f| f.key == name)?;
        if !line.is_empty()
            && let Some((_, comment)) = raw[field.range.clone()].lines().next()?.split_once(" #")
        {
            line.pop();
            line.push_str(" #");
            line.push_str(comment);
            line.push('\n')
        }
        raw.replace_range(field.range.clone(), &line);
        if raw.lines().count() == 2 {
            raw.clear()
        }
    } else if raw.is_empty() {
        raw = format!("---\n{line}---\n")
    } else {
        let pos = raw.rfind("---")?;
        raw.insert_str(pos, &line)
    }
    Some(raw)
}
fn apply_template(body: &str, t: &str) -> Option<String> {
    let fs = fields(body)?;
    let old = fs.iter().any(|f| f.key == "Тип").then_some("Тип");
    let mut raw = patch(body, "Тип", Some(&encode(t, 0)?), old)?;
    let extras: &[(&str, &str)] = match t {
        "Встреча" => &[
            ("Дата встречи", "\"\""),
            ("Участники", "[]"),
            ("Протокол", "\"\""),
        ],
        "Решение" => &[
            ("Статус", "\"Проект\""),
            ("Дата принятия", "\"\""),
            ("Ответственный", "\"\""),
            ("Связанные решения", "[]"),
        ],
        "Инструкция" => &[
            ("Владелец", "\"\""),
            ("Версия документа", "\"\""),
            ("Дата проверки", "\"\""),
            ("Проверено", "false"),
        ],
        _ => &[],
    };
    for &(key, v) in [("tags", "[]"), ("aliases", "[]")].iter().chain(extras) {
        if !fs.iter().any(|f| f.key == key) {
            raw = patch(&raw, key, Some(v), None)?
        }
    }
    Some(raw)
}
pub(super) struct Form {
    old: Option<String>,
    key: Entity<InputState>,
    value: Entity<InputState>,
    kind: usize,
}
// На экране чтения сервер отдаёт связи отдельными строками. Команды
// создания и варианты выбора ещё не являются связанными задачами.
fn linked_tasks(components: &[dsl::Component]) -> Vec<(&str, &str)> {
    let mut seen = HashSet::new();
    components
        .iter()
        .filter(|row| row.kind == "row" && !row.subtitle.is_empty())
        .filter_map(|row| {
            let action = row.actions.iter().find(|action| {
                action.action == "$goto"
                    && action
                        .target
                        .strip_prefix("tasks:personal~edit:")
                        .is_some_and(|id| !id.is_empty())
            })?;
            seen.insert(action.target.as_str())
                .then_some((row.subtitle.as_str(), action.target.as_str()))
        })
        .collect()
}

fn tasks_caption(n: usize) -> String {
    let noun = match (n % 100, n % 10) {
        (11..=14, _) => "задач",
        (_, 1) => "задача",
        (_, 2..=4) => "задачи",
        _ => "задач",
    };
    format!("{n} {noun}")
}

impl Desk {
    pub(super) fn change_properties(
        &mut self,
        raw: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = &mut self.wiki.editor else {
            return;
        };
        let Some(raw) = raw else {
            self.wiki.prop_error = true;
            cx.notify();
            return;
        };
        e.body.update(cx, |b, cx| {
            let n = end(&b.value());
            let pos = b.selected_range().end.saturating_sub(n) + raw.len();
            b.set_folded(0, false, cx);
            b.set_selections(vec![(0..n, false)], cx);
            b.replace(raw, win, cx);
            b.set_selections(vec![(pos..pos, false)], cx);
            fold(b, false, cx)
        });
        self.wiki.form = None;
        self.wiki.templates = false;
        self.wiki.prop_error = false;
        self.wiki_changed(cx);
    }
    fn property_form(&mut self, f: Option<&Field>, win: &mut Window, cx: &mut Context<Self>) {
        let key = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("Название")
                .default_value(f.map(|f| f.key.clone()).unwrap_or_default())
        });
        let value = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("Значение")
                .default_value(f.map(|f| f.value.clone()).unwrap_or_default())
        });
        self.wiki.form = Some(Form {
            old: f.map(|f| f.key.clone()),
            key,
            value,
            kind: f.map_or(0, |f| f.kind),
        });
        self.wiki.prop_error = false;
        cx.notify()
    }
    pub(super) fn property_panel(
        &self,
        doc: &dsl::Document,
        p: &WikiPage,
        edit: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fs = fields(&p.body);
        let mut rows = v_flex()
            .gap(px(4.))
            .id("wiki-properties")
            .w_full()
            .pb(px(10.))
            .mb(px(10.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .max_h(px(if edit { 200. } else { 288. }))
            .overflow_y_scroll();
        let mut summary = h_flex().flex_wrap().gap(px(8.));
        if let Some((_, name)) = projects(doc).into_iter().find(|(id, _)| id == &p.project) {
            summary = summary.child(dot(pal::ACCENT)).child(
                text(&name, 14., pal::ACCENT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .max_w(px(170.))
                    .truncate(),
            );
        }
        if let Some(kind) = fs.as_ref().and_then(|v| v.iter().find(|f| f.key == "Тип")) {
            summary = summary.child(
                text(&kind.value, 14., pal::MUTED)
                    .max_w(px(140.))
                    .truncate(),
            );
        }
        let tasks = linked_tasks(&doc.components);
        if !tasks.is_empty() {
            summary = summary.child(
                Button::new("linked-tasks")
                    .small()
                    .ghost()
                    .label(tasks_caption(tasks.len()))
                    .tooltip(if self.wiki.tasks_open {
                        "Скрыть связанные задачи"
                    } else {
                        "Показать связанные задачи"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.tasks_open = !this.wiki.tasks_open;
                        cx.notify()
                    })),
            );
        }
        let tags = document_tags(&p.body);
        for name in tags
            .iter()
            .take(if self.wiki.expanded { usize::MAX } else { 2 })
        {
            let tag = format!("#{name}");
            let label = if tag.chars().count() > 18 {
                format!("{}…", tag.chars().take(17).collect::<String>())
            } else {
                tag.clone()
            };
            summary = summary.child(
                Button::new(eid(format!("tag-{name}")))
                    .small()
                    .ghost()
                    .label(label)
                    .tooltip(tag.clone())
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.wiki.focus_mode = false;
                        this.sidebar_visible = true;
                        if let Some(search) = &this.wiki.search {
                            search.update(cx, |field, cx| {
                                field.set_value(tag.clone(), win, cx);
                                field.focus(win, cx);
                            });
                        }
                        cx.notify()
                    })),
            )
        }
        let label = if self.wiki.expanded {
            "Свойства  ▴".to_owned()
        } else if tags.len() > 2 {
            format!("Свойства  +{}  ▾", tags.len() - 2)
        } else {
            "Свойства  ▾".to_owned()
        };
        rows = rows.child(
            summary.child(div().flex_1()).child(
                Button::new("properties")
                    .small()
                    .ghost()
                    .label(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.expanded = !this.wiki.expanded;
                        cx.notify()
                    })),
            ),
        );
        if self.wiki.tasks_open {
            for (name, target) in tasks {
                rows = rows.child(h_flex().child(self.wiki_nav(
                    format!("wiki-task-{target}"),
                    name,
                    target.to_owned(),
                    false,
                    cx,
                )));
            }
        }
        if !self.wiki.expanded {
            return rows.into_any_element();
        }
        let dates = if p.version == 0 {
            "Дата создания появится после сохранения".to_owned()
        } else {
            format!(
                "Создано   {}      Изменено   {}",
                stamp(p.created),
                stamp(p.updated)
            )
        };
        rows = rows.child(
            h_flex()
                .flex_wrap()
                .gap(px(8.))
                .child(text(&dates, 13., pal::MUTED))
                .when(edit, |line| {
                    line.child(
                        Button::new("types")
                            .ghost()
                            .small()
                            .label("Шаблоны ⌄")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.wiki.templates = !this.wiki.templates;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("add-property")
                            .ghost()
                            .small()
                            .label("+ Свойство")
                            .on_click(
                                cx.listener(|this, _, win, cx| this.property_form(None, win, cx)),
                            ),
                    )
                }),
        );
        let Some(fs) = fs else {
            return rows
                .child(text("Проверьте YAML в исходном тексте", 14., pal::MUTED))
                .into_any_element();
        };
        if edit {
            if self.wiki.templates {
                let mut tools = h_flex().flex_wrap().gap(px(4.));
                for label in ["Заметка", "Встреча", "Решение", "Инструкция"]
                {
                    tools = tools.child(
                        Button::new(eid(format!("template-{label}")))
                            .small()
                            .ghost()
                            .label(label)
                            .on_click(cx.listener(move |this, _, win, cx| {
                                if let Some(e) = &this.wiki.editor {
                                    let raw = apply_template(&e.body.read(cx).value(), label);
                                    this.change_properties(raw, win, cx)
                                }
                            })),
                    )
                }
                if !fs.iter().any(|f| f.key == "Шаблон") {
                    tools = tools.child(
                        Button::new("use-template")
                            .small()
                            .ghost()
                            .label("Использовать как шаблон")
                            .on_click(cx.listener(|this, _, win, cx| {
                                if let Some(e) = &this.wiki.editor {
                                    let raw = patch(
                                        &e.body.read(cx).value(),
                                        "Шаблон",
                                        Some("true"),
                                        None,
                                    );
                                    this.change_properties(raw, win, cx)
                                }
                            })),
                    );
                }
                if let Some(w) = self.doc.as_ref().and_then(|d| d.wiki.as_ref()) {
                    for template in w.pages.iter().filter(|x| {
                        x.id != p.id
                            && x.project == p.project
                            && x.properties
                                .get("Шаблон")
                                .is_some_and(|v| v.first().is_some_and(|s| s == "true"))
                    }) {
                        let template = template.clone();
                        tools = tools.child(
                            Button::new(eid(format!("custom-{}", template.id)))
                                .small()
                                .ghost()
                                .label(s(&template.title))
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    if let Some(e) = &this.wiki.editor {
                                        let raw = apply_template(
                                            &e.body.read(cx).value(),
                                            &template.title,
                                        )
                                        .and_then(|mut raw| {
                                            let existing = fields(&raw)?;
                                            for (key, values) in &template.properties {
                                                if key == "Шаблон"
                                                    || existing.iter().any(|f| &f.key == key)
                                                {
                                                    continue;
                                                }
                                                let value = match template
                                                    .property_types
                                                    .get(key)
                                                    .map(String::as_str)
                                                {
                                                    Some("list") => {
                                                        serde_json::to_string(values).ok()?
                                                    }
                                                    Some("checkbox") => {
                                                        encode(&values.first()?.to_lowercase(), 3)?
                                                    }
                                                    Some("number") => encode(values.first()?, 2)?,
                                                    _ => serde_json::to_string(values.first()?)
                                                        .ok()?,
                                                };
                                                raw = patch(&raw, key, Some(&value), None)?;
                                            }
                                            Some(raw)
                                        });
                                        this.change_properties(raw, win, cx)
                                    }
                                })),
                        );
                    }
                }
                rows = rows.child(tools);
            }
            if let Some(f) = &self.wiki.form {
                rows = rows.child(
                    h_flex()
                        .gap(px(4.))
                        .child(div().w(px(150.)).child(Input::new(&f.key)))
                        .child(div().flex_1().child(Input::new(&f.value)))
                        .child(
                            Button::new("kind")
                                .small()
                                .label(KINDS[f.kind])
                                .tooltip("Следующий тип свойства")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(f) = &mut this.wiki.form {
                                        f.kind = (f.kind + 1) % KINDS.len()
                                    }
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("apply-property")
                                .small()
                                .label("Применить")
                                .on_click(cx.listener(|this, _, win, cx| {
                                    if let (Some(e), Some(f)) = (&this.wiki.editor, &this.wiki.form)
                                    {
                                        let raw = encode(&f.value.read(cx).value(), f.kind)
                                            .and_then(|v| {
                                                patch(
                                                    &e.body.read(cx).value(),
                                                    &f.key.read(cx).value(),
                                                    Some(&v),
                                                    f.old.as_deref(),
                                                )
                                            });
                                        this.change_properties(raw, win, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("cancel-property")
                                .small()
                                .ghost()
                                .label("×")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.wiki.form = None;
                                    this.wiki.prop_error = false;
                                    cx.notify()
                                })),
                        ),
                );
            }
            if self.wiki.prop_error {
                rows = rows.child(text(
                    "Проверьте имя и значение свойства. Для флажка укажите true или false.",
                    13.,
                    pal::MUTED,
                ))
            }
        }
        let fields_for_drag = fs.iter().map(|f| f.key.clone()).collect::<Vec<_>>();
        for (i, f) in fs.into_iter().enumerate() {
            let mut row =
                h_flex()
                    .gap(px(8.))
                    .child(div().w(px(165.)).child(text(&f.key, 14., pal::MUTED)));
            let val = if f.kind == 3 {
                if f.value == "true" { "☑" } else { "☐" }
            } else if f.value.is_empty() {
                "—"
            } else {
                &f.value
            };
            if edit {
                let key = f.key.clone();
                row = row
                    .child(
                        Button::new(eid(format!("field-{i}")))
                            .small()
                            .ghost()
                            .label(s(val))
                            .tooltip(KINDS[f.kind])
                            .on_click(cx.listener(move |this, _, win, cx| {
                                if f.kind == 3
                                    && let Some(e) = &this.wiki.editor
                                {
                                    let raw = patch(
                                        &e.body.read(cx).value(),
                                        &f.key,
                                        Some(if f.value == "true" { "false" } else { "true" }),
                                        Some(&f.key),
                                    );
                                    this.change_properties(raw, win, cx)
                                } else {
                                    this.property_form(Some(&f), win, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new(eid(format!("del-field-{i}")))
                            .small()
                            .ghost()
                            .label("×")
                            .tooltip("Удалить свойство")
                            .on_click(cx.listener(move |this, _, win, cx| {
                                if let Some(e) = &this.wiki.editor {
                                    let raw =
                                        patch(&e.body.read(cx).value(), &key, None, Some(&key));
                                    this.change_properties(raw, win, cx)
                                }
                            })),
                    )
            } else {
                row = row.child(text(val, 14., pal::TEXT))
            }
            if edit {
                let id = p.id.clone();
                let key = fields_for_drag[i].clone();
                let drag = PropertyDrag {
                    page: id.clone(),
                    key: key.clone(),
                };
                let grip = div()
                    .id(eid(format!("grip-{i}")))
                    .cursor_pointer()
                    .child(text("⠿", 16., pal::FAINT))
                    .on_drag(drag, |drag, _, _, cx| cx.new(|_| Preview(drag.key.clone())));
                rows = rows.child(
                    h_flex()
                        .id(eid(format!("prop-{i}")))
                        .gap(px(5.))
                        .child(grip)
                        .child(row)
                        .when(i > 0, |r| {
                            r.child(
                                Button::new(eid(format!("up-prop-{i}")))
                                    .small()
                                    .ghost()
                                    .label("↑")
                                    .tooltip("Переместить выше")
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        if let Some(e) = &this.wiki.editor
                                            && let Some(raw) =
                                                reorder(&e.body.read(cx).value(), &key, i - 1)
                                        {
                                            this.change_properties(Some(raw), win, cx)
                                        }
                                    })),
                            )
                        })
                        .on_drop(cx.listener(move |this, drag: &PropertyDrag, win, cx| {
                            if let Some(e) = &this.wiki.editor
                                && e.page.id == id
                                && drag.page == id
                                && let Some(raw) = reorder(&e.body.read(cx).value(), &drag.key, i)
                            {
                                this.change_properties(Some(raw), win, cx)
                            }
                        })),
                );
            } else {
                rows = rows.child(row)
            }
        }
        rows.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_template, encode, end, fields, patch};
    #[test]
    fn metadata_roundtrip() {
        let s = "---\ncreated: 2026-12-29\ntags:\n  - проект\n  - встречи/план\nготово: false # сохранить\nоценка: 0\nописание:\n  новое: 1\n---\n## Повестка\n- [ ] Сверить сроки";
        let f = fields(s).unwrap();
        assert_eq!(f.len(), 4);
        let moved = super::reorder(s, "tags", 3).unwrap();
        assert_eq!(super::reorder(&moved, "tags", 1).unwrap(), s[..end(s)]);
        assert_eq!(f[1].kind, 6);
        assert_eq!(f[3].value, "0");
        let raw = patch(s, "готово", Some("true"), Some("готово")).unwrap();
        assert_eq!(
            raw,
            s[..end(s)].replace("готово: false", "\"готово\": true")
        );
        assert_eq!(&s[end(s)..], "## Повестка\n- [ ] Сверить сроки");
        let t = apply_template(s, "Встреча").unwrap();
        assert_eq!(apply_template(&t, "Встреча").unwrap(), t);
        assert!(t.contains("новое: 1"));
        assert!(encode("2026-02-29", 4).is_none());
    }
}

#[derive(Clone)]
struct PropertyDrag {
    page: String,
    key: String,
}
struct Preview(String);
impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(c(pal::CARD))
            .p(px(8.))
            .rounded(px(6.))
            .child(text(&self.0, 14., pal::TEXT))
    }
}
// Переносим исходные байты, включая кавычки и многострочные значения.
fn reorder(body: &str, key: &str, target: usize) -> Option<String> {
    let f = fields(body)?;
    let from = f.iter().position(|v| v.key == key)?;
    if from == target {
        return None;
    }
    let src = f[from].range.clone();
    let dst = f.get(target)?.range.clone();
    let mut raw = body[..end(body)].to_owned();
    if target < from {
        raw.replace_range(
            dst.start..src.end,
            &format!("{}{}", &body[src.clone()], &body[dst.start..src.start]),
        )
    } else {
        raw.replace_range(
            src.start..dst.end,
            &format!("{}{}", &body[src.end..dst.end], &body[src.clone()]),
        )
    }
    Some(raw)
}

// GPUI группирует видимые строки только при наличии InputHighlighter.
// Без него скрытые байты YAML сдвигают стили оставшегося текста.
use gpui_kit::component::input::{
    FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope,
};
pub(super) struct WikiLines;
impl InputHighlighter for WikiLines {
    fn language(&self) -> SharedString {
        "sema-wiki".into()
    }
    fn update(
        &mut self,
        _: Option<InputEdit>,
        _: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
    }
    fn styles(
        &self,
        r: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        vec![(r.clone(), HighlightStyle::default())]
    }
    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        let body = text.to_string();
        wiki_folds(&body)
    }
}

pub(super) fn document_tags(body: &str) -> Vec<String> {
    use regex::Regex;
    use std::sync::LazyLock;
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[\s(,;>])#([\p{L}\p{N}_/-]+)").unwrap());
    static CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"`+[^`]*`+|\[\[[^\]]*\]\]|\]\([^)]*\)").unwrap());
    let mut seen = std::collections::HashSet::new();
    let mut tags = vec![];
    let mut add = |raw: &str| {
        let name = raw.trim().trim_start_matches('#');
        if !name.is_empty() && seen.insert(name.to_lowercase()) {
            tags.push(name.to_string())
        }
    };
    if let Some(f) = fields(body)
        .unwrap_or_default()
        .into_iter()
        .find(|f| f.key == "tags")
    {
        for tag in f.value.split(',') {
            add(tag)
        }
    }
    let mut fence = "";
    for line in body[end(body)..].lines() {
        let trim = line.trim_start();
        if !fence.is_empty() {
            if trim.starts_with(fence) {
                fence = ""
            }
            continue;
        }
        if trim.starts_with("```") || trim.starts_with("~~~") {
            fence = &trim[..3];
            continue;
        }
        if !line.contains('#') || line.starts_with("    ") || line.starts_with('\t') {
            continue;
        }
        for m in TAG.captures_iter(&CODE.replace_all(line, " ")) {
            add(&m[1])
        }
    }
    tags
}

pub(super) fn meeting_header(body: &str) -> Option<String> {
    if !document_tags(body)
        .iter()
        .any(|t| t.to_lowercase() == "встреча")
    {
        return None;
    }
    let fs = fields(body)?;
    let mut raw = body[..end(body)].to_owned();
    for (key, value) in [
        ("Дата", "\"\""),
        ("Участники", "[]"),
        ("Проект", "\"\""),
        ("Решения", "[]"),
    ] {
        if !fs.iter().any(|f| {
            f.key.to_lowercase() == key.to_lowercase()
                || (key == "Дата" && f.key.to_lowercase() == "дата встречи")
        }) {
            raw = patch(&raw, key, Some(value), None)?
        }
    }
    (raw != body[..end(body)]).then_some(raw)
}

#[cfg(test)]
mod tag_tests {
    use super::{document_tags, fields, meeting_header};
    #[test]
    fn inline_and_property_tags() {
        let body = "---\ntags: [Встреча, проект/а]\nпроект: Сёма\n---\n# Заголовок #встреча #Проект/А (#дела)\n`#код` [[Заметка#раздел]] https://x/#url\n~~~\n#код\n~~~\n#итог";
        assert_eq!(document_tags(body), ["Встреча", "проект/а", "дела", "итог"]);
        let raw = meeting_header(body).unwrap();
        assert!(raw.contains("проект: Сёма"));
        assert_eq!(fields(&raw).unwrap().len(), 5);
        assert!(meeting_header(&raw).is_none());
        assert!(meeting_header("#встреча/план").is_none());
        assert!(meeting_header("#встреча").is_some());
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::{linked_tasks, tasks_caption};
    use crate::dsl;
    #[test]
    fn only_openable_task_rows_contribute_to_the_summary() {
        let row: dsl::Component = serde_json::from_str(r#"{"type":"row","subtitle":"Проверить","actions":[{"action":"$goto","target":"tasks:personal~edit:T1"}]}"#).unwrap();
        let mut page = row.clone();
        page.actions[0].target = "tasks:personal~wiki:view:P1".into();
        let mut create = row.clone();
        create.actions[0].target = "tasks:personal~new:page:P1".into();
        assert_eq!(
            linked_tasks(&[create, page, row.clone(), row]),
            vec![("Проверить", "tasks:personal~edit:T1")]
        );
        assert!(linked_tasks(&[]).is_empty());
    }
    #[test]
    fn russian_task_counts() {
        for (n, expected) in [
            (1, "1 задача"),
            (2, "2 задачи"),
            (11, "11 задач"),
            (21, "21 задача"),
            (114, "114 задач"),
        ] {
            assert_eq!(tasks_caption(n), expected);
        }
    }
}

#[cfg(test)]
mod canvas_folds {
    #[test]
    fn image_fold_only_hides_the_data_line() {
        let image = "![Пример](data:image/jpeg;base64,/9j/4AAQ)";
        let body = format!("---\ntags: a\n---\nДо\n\n{image}\nПосле\n\n```text\n\n{image}\n```");
        let ranges = super::wiki_folds(&body);
        assert_eq!(
            ranges
                .iter()
                .map(|r| (r.start_line, r.end_line))
                .collect::<Vec<_>>(),
            vec![(0, 3), (4, 6)]
        );
        assert!(super::wiki_folds(&format!("Текст\n{image}")).is_empty());
    }

    #[test]
    fn only_visual_blocks_collapse_and_preserve_next_paragraph() {
        let body = "---\ntags: a\n---\nРусский\n```bpmn\n<definitions/>\n```\nЗдесь\n~~~excalidraw\n{}\n~~~\nТекст\n```mermaid\ngraph LR\n```";
        assert_eq!(
            super::wiki_folds(body)
                .into_iter()
                .map(|r| (r.start_line, r.end_line))
                .collect::<Vec<_>>(),
            vec![(0, 3), (4, 7), (8, 11)]
        );
    }
}
