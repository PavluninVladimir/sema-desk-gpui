//! Read-only suggestions. Results belong to one window and one request.
use super::*;
mod people;
pub(super) use people::{Comparison, Guest};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
struct Item {
    #[serde(skip_serializing)]
    slots: String,
    title: String,
    detail: String,
    target: String,
    email: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    status: String,
    text: String,
    sources: Vec<Item>,
    accounts: Vec<String>,
}
#[derive(Default, Serialize)]
struct Question {
    op: String,
    screen: String,
    account: String,
    query: String,
    thread: Vec<String>,
    day: String,
    fields: HashMap<String, String>,
    events: Vec<Item>,
    files: bool,
}
#[derive(Default)]
pub(super) struct Assistance {
    directory: people::Directory,
    pub(super) comparison: Option<Comparison>,
    pub(super) open: bool,
    serial: u64,
    busy: bool,
    op: String,
    answer: Answer,
    account: String,
    boxes: Vec<String>,
    input: Option<Entity<InputState>>,
    checked: HashMap<String, String>,
}
impl Assistance {
    pub(super) fn clear(&mut self) {
        let serial = self.serial.wrapping_add(1);
        *self = Self {
            serial,
            ..Default::default()
        };
    }
    pub(super) fn init(&mut self, mail: Option<String>, win: &mut Window, cx: &mut Context<Desk>) {
        if self.open && self.input.is_none() {
            self.input = Some(cx.new(|cx| {
                if let Some(value) = mail {
                    InputState::new(win, cx)
                        .placeholder("Что найти в почте?")
                        .default_value(value)
                } else {
                    InputState::new(win, cx).placeholder("Фамилия или адрес")
                }
            }));
        }
    }
}
fn append_address(current: &str, address: &str) -> String {
    if current.split([',', ';']).any(|s| {
        s.trim().eq_ignore_ascii_case(address)
            || s.trim()
                .to_lowercase()
                .ends_with(&format!("<{}>", address.to_lowercase()))
    }) {
        return current.to_owned();
    }
    let current = current.trim_end_matches([',', ';', ' ']);
    if current.is_empty() {
        address.to_string()
    } else {
        format!("{current}, {address}")
    }
}
fn linked(doc: &dsl::Document, screen: &str) -> Vec<String> {
    let Some(row) = doc
        .panel
        .iter()
        .find(|r| r.id == screen && !r.group.is_empty())
    else {
        return vec![];
    };
    doc.panel
        .iter()
        .filter(|r| r.id != screen && r.group == row.group && r.kind == "letter")
        .take(12)
        .map(|r| r.id.clone())
        .collect()
}
impl Desk {
    fn assist_fields(&self, form: &str, cx: &App) -> HashMap<String, String> {
        let Some(comp) = self
            .doc
            .as_ref()
            .and_then(|d| d.components.iter().find(|c| c.id == form))
        else {
            return HashMap::new();
        };
        let mut fields = self.collect(form, &comp.fields, cx);
        fields.retain(|k, _| {
            matches!(
                k.as_str(),
                "start_date"
                    | "start_time"
                    | "end_date"
                    | "end_time"
                    | "zone"
                    | "all_day"
                    | "attendees"
                    | "subject"
                    | "body"
                    | "to"
            )
        });
        fields
    }
    fn ask_desk(&mut self, op: &str, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(doc) = self.doc.as_ref() else { return };
        let mut req = Question {
            op: op.into(),
            account: self.assist.account.clone(),
            screen: self.screen.clone(),
            ..Default::default()
        };
        match op {
            "people" => {
                req.query = self
                    .assist
                    .input
                    .as_ref()
                    .map(|e| e.read(cx).value().to_string())
                    .unwrap_or_default()
            }
            "search" => {
                req.query = self
                    .assist
                    .input
                    .as_ref()
                    .map(|e| e.read(cx).value().to_string())
                    .unwrap_or_default()
            }
            "check" | "draft" => {
                req.fields = self.assist_fields("mail-editor", cx);
                req.files = !self.attachments.is_empty();
            }
            "summary" | "reply" => req.thread = linked(doc, &self.screen),
            "plan" => {
                if let Some(nav) = calendar::navigation(doc) {
                    req.day = nav.id.clone();
                    if let Some(day) = nav
                        .children
                        .get(2)
                        .and_then(|a| a.children.iter().find(|d| d.id == nav.id))
                    {
                        req.events = day
                            .children
                            .iter()
                            .filter(|e| !self.hidden_calendars.contains(&e.role))
                            .take(40)
                            .filter_map(|e| {
                                Some(Item {
                                    title: e.title.clone(),
                                    detail: e.text.clone(),
                                    target: e.actions.first()?.target.clone(),
                                    ..Default::default()
                                })
                            })
                            .collect();
                    }
                }
            }
            "availability" => {
                req.fields = self.assist_fields("calendar-event", cx);
                self.assist.checked = req.fields.clone();
            }
            "exchange" => {
                req.account = self
                    .values
                    .get("mail-editor/account")
                    .cloned()
                    .unwrap_or_default();
            }
            _ => {}
        }
        self.assist.serial += 1;
        let serial = self.assist.serial;
        self.assist.op = op.into();
        self.assist.busy = true;
        self.assist.answer = Answer::default();
        let screen = self.screen.clone();
        let task = cx
            .background_executor()
            .spawn(async move { client.assist::<Answer>(&req) });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |this, cx| {
                let a = &mut this.assist;
                if a.serial != serial || this.screen != screen || !a.open {
                    return;
                }
                a.busy = false;
                match answer {
                    Ok(mut response) => {
                        if matches!(a.op.as_str(), "exchange" | "accounts") {
                            a.boxes = std::mem::take(&mut response.accounts);
                            a.account = a.boxes.first().cloned().unwrap_or_default();
                        }
                        a.answer = response;
                    }
                    Err(_) => a.answer.status = "Сёма не ответил. Повторите запрос.".into(),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn assist_button(&self, mode: &'static str, cx: &mut Context<Self>) -> Button {
        let label = match mode {
            "event" => "Участники",
            "calendar" => "✦ План дня",
            "write" => "Адреса и ИИ",
            _ => "✦ Сёма",
        };
        Button::new("desk-assist")
            .small()
            .ghost()
            .label(label)
            .selected(self.assist.open)
            .tooltip(match mode {
                "event" => "Найти в Exchange и проверить занятость",
                "calendar" => "План по выбранным календарям",
                "write" => "Контакты Exchange и подсказки для черновика",
                _ => "Сводка, варианты ответа и поиск по смыслу",
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let was = this.assist.open;
                this.assist.clear();
                if !was {
                    this.assist.open = true;
                    this.ask_desk(
                        match mode {
                            "event" | "write" => "exchange",
                            "calendar" => "plan",
                            _ => "accounts",
                        },
                        cx,
                    )
                }
                cx.notify()
            }))
    }
    fn ask_button(&self, key: &'static str, label: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(key)
            .small()
            .ghost()
            .label(label)
            .selected(self.assist.op == key)
            .disabled(self.assist.busy)
            .on_click(cx.listener(move |this, _, _, cx| this.ask_desk(key, cx)))
    }
    pub(super) fn assist_panel(&self, mode: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.assist;
        if !a.open {
            return div().into_any_element();
        }
        let mut head = h_flex().flex_wrap().gap(px(5.)).items_center().w_full();
        if a.boxes.len() > 1 {
            let mut accounts = h_flex()
                .id("assist-accounts")
                .w_full()
                .gap(px(4.))
                .overflow_x_scroll();
            for (i, b) in a.boxes.iter().enumerate() {
                let name = b.clone();
                accounts = accounts.child(
                    Button::new(eid(format!("assist-box-{i}")))
                        .small()
                        .ghost()
                        .label(s(b))
                        .selected(*b == a.account)
                        .on_click(cx.listener(move |d, _, _, cx| {
                            d.assist.serial += 1;
                            d.assist.busy = false;
                            d.assist.account = name.clone();
                            d.assist.answer = Answer::default();
                            d.assist.op.clear();
                            cx.notify()
                        })),
                );
            }
            head = head.child(accounts);
        }
        if mode == "mail" {
            if self.doc.as_ref().is_some_and(|doc| {
                doc.components
                    .iter()
                    .any(|c| matches!(c.style.as_str(), "mail-body" | "mail-html"))
            }) {
                head = head
                    .child(self.ask_button("summary", "Суть цепочки", cx))
                    .child(self.ask_button("reply", "Варианты ответа", cx));
            }
            if let Some(input) = &a.input {
                head = head
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(110.))
                            .child(Input::new(input).small())
                            .on_key_down(cx.listener(|d, ev: &KeyDownEvent, _, cx| {
                                if ev.keystroke.key == "enter" {
                                    d.ask_desk("search", cx);
                                    cx.stop_propagation()
                                }
                            })),
                    )
                    .child(self.ask_button("search", "По смыслу", cx));
            }
        }
        if mode == "write" {
            head = head
                .child(self.ask_button("draft", "Набросок", cx))
                .child(self.ask_button("check", "Проверить", cx));
        }
        if mode == "calendar" {
            head = head.child(self.ask_button("plan", "Обновить план", cx));
        }
        if matches!(mode, "event" | "write")
            && !a.account.is_empty()
            && let Some(input) = &a.input
        {
            head = head
                .child(
                    div()
                        .flex_1()
                        .min_w(px(135.))
                        .child(Input::new(input).small())
                        .on_key_down(cx.listener(|d, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "enter" {
                                d.ask_desk("people", cx);
                                cx.stop_propagation()
                            }
                        })),
                )
                .child(self.ask_button("people", "Найти", cx));
            if mode == "event" {
                head = head.child(self.ask_button("availability", "Проверить занятость", cx));
            }
        }
        head = head.child(
            Button::new("assist-hide")
                .ghost()
                .small()
                .icon(Icon::default().path("icons/x.svg"))
                .tooltip("Закрыть")
                .on_click(cx.listener(|d, _, _, cx| {
                    d.assist.clear();
                    cx.notify()
                })),
        );
        let stale = a.op == "availability" && a.checked != self.assist_fields("calendar-event", cx);
        let mut rows = v_flex().gap(px(5.)).w_full().min_w(px(0.));
        if stale {
            rows = rows.child(text(
                "Участники или время изменились. Проверьте занятость ещё раз.",
                12.,
                pal::MUTED,
            ));
        } else if a.busy {
            rows = rows.child(text("Проверяю…", 12., pal::FAINT));
        } else {
            if !a.answer.status.is_empty() {
                rows = rows.child(text(&a.answer.status, 12., pal::MUTED));
            }
            if !a.answer.text.is_empty() {
                let body = a.answer.text.clone();
                rows = rows.child(text(&body, 14., pal::TEXT).line_height(px(20.)));
                let mut tools = h_flex().gap(px(5.));
                if a.op == "draft" {
                    let draft = body.clone();
                    tools = tools.child(
                        Button::new("assist-insert")
                            .small()
                            .outline()
                            .label("Вставить в начало")
                            .on_click(cx.listener(move |d, _, w, cx| {
                                if let Some(l) = &d.letter {
                                    l.prepend(&draft, w, cx);
                                }
                                d.assist.clear();
                                cx.notify();
                            })),
                    );
                }
                tools = tools.child(
                    Button::new("assist-copy")
                        .small()
                        .ghost()
                        .label("Скопировать")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(body.clone()))
                        })),
                );
                rows = rows.child(tools);
            }
            for (i, row) in a.answer.sources.iter().enumerate() {
                let subtitle = if row.email.is_empty() {
                    &row.detail
                } else {
                    &row.email
                };
                let title = if matches!(a.op.as_str(), "plan" | "reply" | "summary") {
                    format!("[{}] {}", i + 1, row.title)
                } else {
                    row.title.clone()
                };
                let mut line = h_flex()
                    .items_center()
                    .gap(px(6.))
                    .w_full()
                    .min_w(px(0.))
                    .child(
                        v_flex()
                            .min_w(px(0.))
                            .flex_1()
                            .child(text(&title, 13., pal::TEXT).truncate())
                            .when(!subtitle.is_empty(), |v| {
                                v.child(text(subtitle, 12., pal::MUTED))
                            }),
                    );
                if !row.email.is_empty() {
                    let addr = row.email.clone();
                    let (form, name, label) = if mode == "write" {
                        ("mail-editor", "to", "Кому")
                    } else {
                        ("calendar-event", "attendees", "Добавить")
                    };
                    line = line.child(
                        Button::new(eid(format!("assist-person-{i}")))
                            .small()
                            .outline()
                            .label(label)
                            .on_click(cx.listener(move |d, _, w, cx| {
                                let key = Desk::field_key(form, name);
                                if let Some(input) = d.inputs.get(&key) {
                                    let next =
                                        append_address(input.read(cx).value().as_ref(), &addr);
                                    input.update(cx, |s, cx| s.set_value(next, w, cx));
                                    d.more.insert(form.into());
                                    d.assist.answer.status = format!("Добавлен адрес {addr}");
                                }
                                cx.notify()
                            })),
                    );
                } else if !row.target.is_empty() && row.target != self.screen {
                    let target = row.target.clone();
                    line = line.child(
                        Button::new(eid(format!("assist-open-{i}")))
                            .small()
                            .ghost()
                            .label("Открыть")
                            .on_click(
                                cx.listener(move |d, _, _, cx| d.navigate(target.clone(), cx)),
                            ),
                    );
                }
                rows = rows.child(line);
            }
        }
        v_flex()
            .flex_none()
            .w_full()
            .min_w(px(0.))
            .px(px(14.))
            .py(px(8.))
            .gap(px(5.))
            .bg(c(pal::ACCENT_BG))
            .child(head)
            .child(
                div()
                    .id("assist-scroll")
                    .max_h(px(185.))
                    .overflow_y_scroll()
                    .child(rows),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{append_address, dsl, linked};
    #[test]
    fn no_duplicate_recipients() {
        assert_eq!(
            append_address("A <a@example.org>", "A@example.org"),
            "A <a@example.org>"
        );
        assert_eq!(
            append_address("a@example.org, ", "b@example.org"),
            "a@example.org, b@example.org"
        );
    }
    #[test]
    fn linked_needs_a_group() {
        let mut d = dsl::Document::default();
        for (id, g) in [("a", ""), ("b", ""), ("c", "x"), ("d", "x"), ("e", "y")] {
            d.panel.push(dsl::PanelItem {
                id: id.into(),
                group: g.into(),
                kind: "letter".into(),
                ..Default::default()
            })
        }
        assert!(linked(&d, "a").is_empty());
        assert_eq!(linked(&d, "c"), vec!["d"]);
    }
}
