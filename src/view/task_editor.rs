//! Task editor uses the server's actual fields, revision, return path and permissions.
use super::*;
mod description;
mod resize;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

const FORM: &str = "personal-task";
const TRIGGER: &str = "personal-task/trigger";
const EXPANDED: &str = "personal-task/reminders-expanded";
const GROUPS: &[&[&str]] = &[
    &["title"],
    &["project", "status"],
    &["due", "priority", "assignee"],
    &["details"],
    &["checks"],
    &["reminder"],
    &["signal_date", "signal_time"],
    &["signal_event", "signal_minutes"],
    &["signal_mode"],
    &["comment"],
];

// Keep the server action (including version and confirmation) intact.
fn card_menu_group(ch: &dsl::Component) -> bool {
    ch.kind == "button" && ch.actions.iter().any(|a| a.action == "knowledge_working")
}

fn property_label(name: &str, label: &str) -> Div {
    let path = match name {
        "project" => Some("icons/folder.svg"),
        "status" => Some("icons/activity.svg"),
        "due" => Some("icons/calendar.svg"),
        "priority" => Some("icons/flag.svg"),
        "assignee" => Some("icons/user.svg"),
        "comment" => Some("icons/message-square.svg"),
        _ => None,
    };
    h_flex()
        .gap(px(5.))
        .items_center()
        .when_some(path, |line, path| {
            line.child(
                Icon::default()
                    .path(path)
                    .size(px(14.))
                    .text_color(c(pal::MUTED)),
            )
        })
        .child(if name == "details" {
            title(label)
        } else {
            text(label, 13., pal::MUTED)
        })
}

pub(super) fn prepare_text_fields(doc: &mut dsl::Document) {
    if doc.screen.starts_with("tasks:personal~")
        && doc.toolbar_actions.is_empty()
        && doc.tabs.is_empty()
        && let [crumb, form, ..] = doc.components.as_mut_slice()
        && crumb.kind == "crumb"
        && crumb.actions.len() == 1
        && supported(form)
    {
        for field in &mut form.fields {
            if matches!(field.name.as_str(), "title" | "comment") && field.kind == "text" {
                field.kind = "textarea".into();
            }
        }
    }
}

fn supported(form: &dsl::Component) -> bool {
    form.kind == "form"
        && form.id == FORM
        && form.actions.is_empty()
        && form
            .submit
            .as_ref()
            .is_some_and(|s| s.action == "personal_save")
        && form.fields.iter().any(|f| f.name == "title")
        && form
            .fields
            .iter()
            .all(|f| GROUPS.iter().any(|g| g.contains(&f.name.as_str())))
}

fn initial_trigger(fields: &[dsl::Field]) -> &'static str {
    let set = |name: &str| fields.iter().any(|f| f.name == name && !f.value.is_empty());
    if set("signal_event") || set("signal_minutes") {
        "meeting"
    } else if set("signal_date") || set("signal_time") {
        "clock"
    } else {
        "off"
    }
}

// Retain both drafts on screen, submit only the selected branch. The 09:00
// reminder belongs to the task and is independent of additional signals.
fn select_trigger(params: &mut HashMap<String, String>, trigger: &str) -> Result<(), &'static str> {
    let set = |key: &str| params.get(key).is_some_and(|v| !v.trim().is_empty());
    if trigger != "off" && params.get("status").is_some_and(|v| v == "done") {
        return Err("Для завершённой задачи выберите «Не добавлять» в разделе сигналов.");
    }
    match trigger {
        "clock" if !set("signal_time") => {
            return Err("Укажите время сигнала или выберите «Не добавлять».");
        }
        "clock" if !set("signal_date") && !set("due") => {
            return Err("Укажите дату сигнала или срок задачи.");
        }
        "meeting" if !set("signal_event") => return Err("Выберите встречу для сигнала."),
        "clock" | "meeting" | "off" => {}
        _ => return Err("Выберите условие для нового сигнала."),
    }
    params.retain(|name, _| match name.as_str() {
        "signal_mode" => trigger != "off",
        "signal_event" | "signal_minutes" => trigger == "meeting",
        "signal_date" | "signal_time" => trigger == "clock",
        _ => true,
    });
    Ok(())
}

const EDIT_CHECKS: &str = "personal-task/edit-checks";

fn checklist(raw: &str) -> Vec<(bool, &str)> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("- ").unwrap_or(line);
            let done = line.starts_with("[x]") || line.starts_with("[X]");
            let label = if done || line.starts_with("[ ]") {
                line[3..].trim()
            } else {
                line
            };
            (!label.is_empty()).then_some((done, label))
        })
        .collect()
}

fn reminder_summary(p: &HashMap<String, String>, trigger: &str, count: usize) -> String {
    let get = |key: &str| p.get(key).map(|s| s.trim()).unwrap_or("");
    let mut parts = Vec::new();
    if count > 0 {
        parts.push(format!("Сохранено · {count}"));
    }
    if !get("reminder").is_empty() {
        parts.push(format!("{} в 09:00", get("reminder")));
    }
    match trigger {
        "clock" if get("signal_time").is_empty() => parts.push("Укажите время".into()),
        "clock" => {
            let day = if get("signal_date").is_empty() {
                get("due")
            } else {
                get("signal_date")
            };
            parts.push(if day.is_empty() {
                "Укажите дату".into()
            } else {
                format!("{} в {}", task_list::task_date(day), get("signal_time"))
            });
        }
        "meeting" => parts.push("По встрече".into()),
        _ => {}
    }
    if parts.is_empty() {
        "Нет".into()
    } else {
        parts.join(" · ")
    }
}

fn title(label: &str) -> Div {
    text(label, 15., pal::TEXT).font_weight(FontWeight::SEMIBOLD)
}
fn choice_label(f: &dsl::Field, i: usize) -> &str {
    if f.name == "reminder" && f.options[i].is_empty() {
        return "Не напоминать в 09:00";
    }
    f.option_labels
        .get(i)
        .filter(|v| !v.is_empty())
        .unwrap_or(&f.options[i])
}

impl Desk {
    fn task_choice(&self, form: &str, f: &dsl::Field, cx: &mut Context<Self>) -> AnyElement {
        let key = Self::field_key(form, &f.name);
        let selected = self.values.get(&key).unwrap_or(&f.value).clone();
        let label = f
            .options
            .iter()
            .position(|v| *v == selected)
            .map(|i| choice_label(f, i))
            .unwrap_or(&selected);
        let desk = cx.weak_entity();
        let screen = self.screen.clone();
        let field = f.clone();
        Button::new(eid(format!("task-choice-{key}")))
            .outline()
            .w_full()
            .min_w(px(0.))
            .justify_between()
            .child(text(label, 14., pal::TEXT).min_w(px(0.)).truncate())
            .child(
                Icon::default()
                    .path("icons/chevron-down.svg")
                    .size(px(14.))
                    .flex_none(),
            )
            .tooltip(s(label))
            .accessibility_label(s(&format!("{} · {label}", f.label)))
            .disabled(self.busy || f.options.is_empty())
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                menu = menu.max_w(px(460.)).max_h(px(300.)).scrollable(true);
                for (i, option) in field.options.iter().enumerate() {
                    let (desk, screen, key, value) =
                        (desk.clone(), screen.clone(), key.clone(), option.clone());
                    menu = menu.item(
                        PopupMenuItem::new(s(choice_label(&field, i)))
                            .checked(option == &selected)
                            .disabled(field.disabled.contains(option))
                            .on_click(move |_, _, cx| {
                                let _ = desk.update(cx, |this, cx| {
                                    if this.screen == screen && !this.busy {
                                        this.values.insert(key.clone(), value.clone());
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn task_field_group(
        &self,
        fields: &[dsl::Field],
        names: &[&str],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = h_flex()
            .items_start()
            .gap(px(14.))
            .flex_wrap()
            .w_full()
            .flex_none();
        for f in names
            .iter()
            .filter_map(|name| fields.iter().find(|f| f.name == *name))
        {
            if f.name == "title"
                && let Some(input) = self.areas.get("personal-task/title")
            {
                return resize::field(
                    "title",
                    input,
                    Textarea::new(input)
                        .aria_label("Название задачи")
                        .appearance(false)
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(34.))
                        .px_0()
                        .disabled(self.busy),
                    cx,
                );
            }
            let label = match f.name.as_str() {
                "reminder" => "По сроку в 09:00",
                "signal_mode" => "Способ оповещения",
                "due" => "Срок",
                _ => &f.label,
            };
            let hint = match f.name.as_str() {
                "signal_time" => "Например, 14:30 или 14:30:05",
                "due" if f.hint == "Необязательно" => "",
                _ => &f.hint,
            };
            let key = Self::field_key(FORM, &f.name);
            let control = if f.kind == "text"
                && let Some(input) = self.inputs.get(&key)
            {
                Input::new(input)
                    .aria_label(s(label))
                    .disabled(self.busy)
                    .into_any_element()
            } else if f.kind == "textarea"
                && let Some(input) = self.areas.get(&key)
            {
                Textarea::new(input).aria_label(s(label)).into_any_element()
            } else if f.kind == "picker" {
                self.task_choice(FORM, f, cx)
            } else {
                self.control(FORM, f, cx)
            };
            let min = match f.name.as_str() {
                "status" => 300.,
                "due" | "signal_date" => 186.,
                "priority" => 126.,
                _ => 164.,
            };
            row = row.child(
                v_flex()
                    .flex_1()
                    .min_w(px(min))
                    .gap(px(5.))
                    .child(property_label(&f.name, label))
                    .child(control)
                    .when(!hint.is_empty(), |d| d.child(text(hint, 12., pal::MUTED))),
            );
        }
        row.into_any_element()
    }

    fn task_header(
        &self,
        doc: &dsl::Document,
        back: &dsl::Action,
        form: &dsl::Component,
        cx: &mut Context<Self>,
    ) -> Div {
        let back = back.clone();
        let submit = form.submit.as_ref().unwrap();
        let mut head = h_flex()
            .w_full()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .py(px(14.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(
                Button::new("task-return")
                    .ghost()
                    .label(format!("‹  {}", back.label))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.task_action(back.clone(), HashMap::new(), win, cx)
                    })),
            )
            .child(
                text(
                    if doc.screen.starts_with("tasks:personal~new") {
                        "Новая задача"
                    } else {
                        doc.heading
                            .split_once(" · ")
                            .filter(|(id, _)| id.starts_with('№'))
                            .map_or("Задача", |(id, _)| id)
                    },
                    14.,
                    pal::MUTED,
                )
                .flex_1()
                .min_w_0()
                .truncate(),
            );
        if let Some(task) = doc.screen.strip_prefix("tasks:personal~edit:").and_then(|path| path.split(['@', '~']).next())
            .filter(|id| id.starts_with("openspec-"))
        {
            let task = task.to_owned();
            head = head.child(Button::new("task-linked-openspec").ghost().label("Замысел")
                .on_click(cx.listener(move |desk, _, _, cx| {
                    desk.open_openspec_for_task(task.clone(), cx);
                })));
        }
        let mut items: Vec<_> = doc
            .components
            .iter()
            .filter(|ch| card_menu_group(ch))
            .flat_map(|ch| ch.actions.iter().cloned())
            .collect();
        items.extend(doc.toolbar_menu.iter().cloned());
        if !items.is_empty() {
            let desk = cx.weak_entity();
            let screen = self.screen.clone();
            head = head.child(
                Button::new("task-more-actions")
                    .ghost()
                    .label("•••")
                    .tooltip("Действия с задачей")
                    .accessibility_label("Действия с задачей")
                    .disabled(self.busy)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                        for a in &items {
                            let (desk, screen, a) = (desk.clone(), screen.clone(), a.clone());
                            menu = menu.item(PopupMenuItem::new(s(&a.label)).on_click(
                                move |_, win, cx| {
                                    let _ = desk.update(cx, |this, cx| {
                                        if this.screen == screen && !this.busy {
                                            this.task_action(a.clone(), HashMap::new(), win, cx)
                                        }
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            );
        }
        head.child(
            Button::new("task-save")
                .primary()
                .disabled(self.busy)
                .label(s(if submit.label == "Добавить" {
                    "Создать задачу"
                } else {
                    &submit.label
                }))
                .tooltip(if cfg!(target_os = "macos") {
                    "Сохранить · ⌘ Enter"
                } else {
                    "Сохранить · Ctrl Enter"
                })
                .on_click(cx.listener(|this, _, win, cx| {
                    this.save_task_card(false, win, cx);
                })),
        )
    }

    fn save_task_card(&mut self, stay: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() {
            return;
        }
        let Some(form) = self
            .doc
            .as_ref()
            .and_then(|d| d.components.get(1))
            .filter(|f| supported(f))
        else {
            return;
        };
        let mut params = self.collect(FORM, &form.fields, cx);
        if let Some(value) = params.get_mut("title") {
            *value = value
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
        }
        if params.get("title").is_none_or(|t| t.trim().is_empty()) {
            self.error = Some("Введите название задачи.".to_owned());
            if let Some(input) = self.areas.get("personal-task/title") {
                input.update(cx, |field, cx| field.focus(win, cx));
            }
            cx.notify();
            return;
        }
        let trigger = self
            .values
            .get(TRIGGER)
            .map(String::as_str)
            .unwrap_or_else(|| initial_trigger(&form.fields));
        if let Err(message) = select_trigger(&mut params, trigger) {
            self.values.insert(EXPANDED.into(), "yes".into());
            self.error = Some(message.to_owned());
            cx.notify();
            return;
        }
        if stay {
            if params.get("comment").is_none_or(|v| v.trim().is_empty()) {
                return;
            }
            params.insert("stay_on_task".into(), "1".into());
        }
        self.run(form.submit.clone().unwrap(), params, false, win, cx);
    }

    // Context commands operate on the saved revision and may replace the editor.
    fn task_action(
        &mut self,
        mut a: dsl::Action,
        params: HashMap<String, String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self
            .doc
            .as_ref()
            .and_then(|d| d.components.get(1))
            .filter(|f| supported(f))
        {
            let current = self.collect(FORM, &form.fields, cx);
            if form
                .fields
                .iter()
                .any(|f| current.get(&f.name).is_some_and(|v| v != &f.value))
            {
                a.confirm = if a.confirm.is_empty() {
                    format!(
                        "{}? Несохранённые изменения задачи будут потеряны.",
                        a.label
                    )
                } else {
                    format!(
                        "{} Несохранённые изменения задачи будут потеряны.",
                        a.confirm
                    )
                };
                if a.confirm_ok.is_empty() {
                    a.confirm_ok = "Продолжить".to_owned();
                }
            }
        }
        self.run(a, params, false, win, cx);
    }

    fn task_checks(
        &self,
        fields: &[dsl::Field],
        saved: &[&dsl::Component],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(area) = self.areas.get("personal-task/checks") else {
            return self.task_field_group(fields, &["checks"], cx);
        };
        let raw = area.read(cx).value().to_string();
        let rows = checklist(&raw);
        let editing = self
            .values
            .get(EDIT_CHECKS)
            .map(|s| s == "yes")
            .unwrap_or(saved.is_empty());
        let done = rows.iter().filter(|(on, _)| *on).count();
        let mut group = v_flex().flex_none().w_full().gap(px(6.)).child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(title("Чек-лист"))
                .when(!editing, |line| {
                    line.child(text(
                        &format!("{} из {}", done, rows.len()),
                        13.,
                        pal::MUTED,
                    ))
                })
                .child(div().flex_1())
                .child(
                    Button::new("edit-checks")
                        .small()
                        .ghost()
                        .label(if editing {
                            "К списку"
                        } else if rows.is_empty() {
                            "+ Добавить пункт"
                        } else {
                            "Изменить пункты"
                        })
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.values.insert(
                                EDIT_CHECKS.into(),
                                if editing { "no" } else { "yes" }.into(),
                            );
                            cx.notify();
                        })),
                ),
        );
        if editing {
            return group
                .child(resize::field(
                    "checks",
                    area,
                    Textarea::new(area).aria_label("Чек-лист"),
                    cx,
                ))
                .child(text("Каждый пункт с новой строки", 12., pal::MUTED))
                .into_any_element();
        }
        let same = rows.len() == saved.len()
            && rows
                .iter()
                .zip(saved)
                .all(|((_, label), ch)| *label == ch.name());
        for (index, (checked, label)) in rows.into_iter().enumerate() {
            let mut line = h_flex().w_full().gap(px(8.)).items_center().child(
                div().flex_1().min_w_0().child(
                    Checkbox::new(eid(format!("check-{index}")))
                        .checked(checked)
                        .label(s(label))
                        .disabled(self.busy)
                        .on_change(cx.listener(move |desk, on: &bool, win, cx| {
                            if let Some(area) = desk.areas.get("personal-task/checks") {
                                let raw = area.read(cx).value().to_string();
                                let next = checklist(&raw)
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, (done, label))| {
                                        let checked = if i == index { *on } else { done };
                                        format!("{} {}", if checked { "[x]" } else { "[ ]" }, label)
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                area.update(cx, |field, cx| field.set_value(next, win, cx));
                                cx.notify();
                            }
                        })),
                ),
            );
            if same {
                for (i, a) in saved[index]
                    .actions
                    .iter()
                    .filter(|a| a.action != "knowledge_toggle")
                    .cloned()
                    .enumerate()
                {
                    line = line.child(
                        Button::new(eid(format!("convert-{index}-{i}")))
                            .small()
                            .ghost()
                            .label(s(&a.label))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |desk, _, win, cx| {
                                desk.task_action(a.clone(), HashMap::new(), win, cx)
                            })),
                    );
                }
            }
            group = group.child(line);
        }
        group.into_any_element()
    }

    fn task_extra(&self, ch: &dsl::Component, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let mut col = v_flex().gap(px(6.)).flex_none().w_full();
        match ch.kind.as_str() {
            "row" | "button" => {
                if !ch.name().is_empty() {
                    col = col.child(text(ch.name(), 14., pal::TEXT));
                }
                if !ch.caption.is_empty() {
                    col = col.child(text(&ch.caption, 12., pal::MUTED));
                }
                let mut actions = v_flex().gap(px(5.)).items_start();
                for (i, a) in ch.actions.iter().cloned().enumerate() {
                    actions = actions.child(
                        Button::new(eid(format!("task-action-{index}-{i}")))
                            .small()
                            .ghost()
                            .when(
                                a.label.starts_with("Добавить") || a.label.starts_with("Создать"),
                                |b| b.icon(Icon::default().path("icons/plus.svg").size(px(15.))),
                            )
                            .label(s(&a.label))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.task_action(a.clone(), HashMap::new(), win, cx)
                            })),
                    );
                }
                if ch.actions.iter().any(|a| a.label == "Создать страницу")
                    && !self.values.contains_key("link-page/page")
                {
                    col = col.child(title("Страницы Вики").mt(px(6.)));
                }
                col.child(actions).into_any_element()
            }
            "header" => title(&ch.text)
                .w_full()
                .border_t_1()
                .border_color(c(pal::BORDER))
                .pt(px(16.))
                .into_any_element(),
            "form" if ch.id == "link-page" && ch.fields.len() == 1 && ch.submit.is_some() => {
                let fields = ch.fields.clone();
                let a = ch.submit.clone().unwrap();
                col.child(title("Страница Вики"))
                    .child(self.task_choice("link-page", &fields[0], cx))
                    .child(
                        h_flex().child(
                            Button::new("task-link-page")
                                .small()
                                .outline()
                                .label(s(&a.label))
                                .disabled(
                                    self.busy
                                        || self
                                            .values
                                            .get("link-page/page")
                                            .is_none_or(String::is_empty),
                                )
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    this.task_action(
                                        a.clone(),
                                        this.collect("link-page", &fields, cx),
                                        win,
                                        cx,
                                    );
                                })),
                        ),
                    )
                    .into_any_element()
            }
            _ => self.comp(ch, format!("c.{index}"), cx),
        }
    }

    pub(super) fn task_editor(
        &self,
        doc: &dsl::Document,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let [crumb, form, extras @ ..] = doc.components.as_slice() else {
            return None;
        };
        if !doc.screen.starts_with("tasks:personal~")
            || crumb.kind != "crumb"
            || crumb.actions.len() != 1
            || !supported(form)
            || !doc.toolbar_actions.is_empty()
            || !doc.tabs.is_empty()
        {
            return None;
        }
        let visibility = rail::workspace_visibility(self.sidebar_visible, width);
        let show = visibility.unwrap_or(false);
        let mut row = h_flex()
            .size_full()
            .bg(c(pal::CARD))
            .child(self.rail(doc, visibility, false, cx));
        if show {
            row = row.child(self.workspace_navigation(doc, cx));
        }
        let mut main = v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(self.task_header(doc, &crumb.actions[0], form, cx))
            .children(self.bars(cx));
        if let Some(notice) = &doc.notice {
            main = main.child(text(&notice.text, 12., pal::MUTED).px(px(22.)).py(px(6.)));
        }
        let mut editor = v_flex()
            .w_full()
            .max_w(px(830.))
            .flex_none()
            .gap(px(14.))
            .p(px(22.));
        let mut context = v_flex()
            .w_full()
            .flex_none()
            .gap(px(14.))
            .p(px(20.))
            .child(title("Связи"))
            .when(!doc.subheading.is_empty(), |d| {
                let metadata = doc
                    .subheading
                    .rsplit_once(" · Автор")
                    .map(|(_, name)| format!("Автор{name}"))
                    .unwrap_or_else(|| doc.subheading.clone());
                d.child(text(&metadata, 13., pal::MUTED))
            });
        let mut signals = Vec::new();
        let mut has_context = false;
        let mut saved_checks = Vec::new();
        let mut history = None;
        for (i, ch) in extras.iter().enumerate() {
            if ch.kind == "text"
                && i > 0
                && card_menu_group(&extras[i - 1])
                && self.areas.contains_key("personal-task/comment")
            {
                history = Some(ch.text.as_str());
                continue;
            }
            if card_menu_group(ch) {
                continue;
            }
            if self.areas.contains_key("personal-task/checks") {
                if ch.kind == "header" && ch.text.starts_with("Чек-лист ·") {
                    continue;
                }
                if ch.actions.iter().any(|a| a.action == "knowledge_toggle") {
                    saved_checks.push(ch);
                    continue;
                }
            }
            let item = self.task_extra(ch, i + 2, cx);
            if ch
                .actions
                .iter()
                .any(|a| a.action.starts_with("personal_signal_"))
            {
                signals.push(item);
            } else {
                context = context.child(item);
                has_context = true;
            }
        }
        let fields = &form.fields;
        let has = |name: &str| fields.iter().any(|f| f.name == name);
        let trigger = self
            .values
            .get(TRIGGER)
            .map(String::as_str)
            .unwrap_or_else(|| initial_trigger(fields));
        let expanded = self.values.contains_key(EXPANDED);
        for names in GROUPS {
            if names[0] == "details"
                && has("details")
                && let Some(view) = self.task_description(cx)
            {
                editor = editor.child(view);
                continue;
            }
            if names[0] == "comment"
                && has("comment")
                && let Some(view) = self.task_discussion(history, cx)
            {
                editor = editor.child(view);
                continue;
            }
            if names[0] == "checks" && has("checks") {
                editor = editor.child(self.task_checks(fields, &saved_checks, cx));
                continue;
            }
            if names[0] == "reminder" {
                let params = self.collect(FORM, fields, cx);
                let summary = reminder_summary(&params, trigger, signals.len());
                editor = editor
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(10.))
                            .border_t_1()
                            .border_color(c(pal::BORDER))
                            .pt(px(12.))
                            .child(
                                Icon::default()
                                    .path("icons/bell.svg")
                                    .size(px(16.))
                                    .text_color(c(pal::MUTED)),
                            )
                            .child(title("Напоминания"))
                            .child(
                                text(&summary, 13., pal::MUTED)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(
                                Button::new("task-reminders")
                                    .small()
                                    .outline()
                                    .label(if expanded {
                                        "Свернуть"
                                    } else if summary == "Нет" {
                                        "+ Добавить"
                                    } else {
                                        "Настроить"
                                    })
                                    .accessibility_label(if expanded {
                                        "Свернуть напоминания"
                                    } else {
                                        "Настроить напоминания"
                                    })
                                    .on_click(cx.listener(|d, _, _, cx| {
                                        if d.values.remove(EXPANDED).is_none() {
                                            d.values.insert(EXPANDED.into(), "yes".into());
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(signals.drain(..));
            }
            if !expanded && (names[0] == "reminder" || names[0].starts_with("signal_")) {
                continue;
            }
            if names[0] == "signal_date" && has("signal_time") {
                let mut options = h_flex().gap(px(6.)).flex_wrap();
                for (key, label) in [
                    ("off", "Не добавлять"),
                    ("clock", "Дата и время"),
                    ("meeting", "По встрече"),
                ] {
                    if key == "meeting" && !has("signal_event") {
                        continue;
                    }
                    options = options.child(
                        Button::new(eid(format!("trigger-{key}")))
                            .small()
                            .when_else(trigger == key, |b| b.primary(), |b| b.outline())
                            .label(label)
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.values.insert(TRIGGER.to_owned(), key.to_owned());
                                cx.notify();
                            })),
                    );
                }
                editor = editor.child(
                    v_flex()
                        .gap(px(6.))
                        .child(text("Дополнительное напоминание", 13., pal::MUTED))
                        .child(options),
                );
            }
            if names[0] == "signal_date" && trigger != "clock"
                || names[0] == "signal_event" && trigger != "meeting"
                || names[0] == "signal_mode" && trigger == "off"
            {
                continue;
            }
            if names.iter().any(|n| has(n)) {
                editor = editor.child(self.task_field_group(fields, names, cx));
            }
        }
        let split =
            has_context && width - px(rail::RAIL + if show { rail::MENU } else { 0. }) >= px(900.);
        let body = h_flex().flex_1().min_h(px(0.)).items_stretch();
        let mut scroll = v_flex()
            .id(eid(format!("task-fields-{}", doc.screen)))
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .overflow_y_scroll()
            .child(editor);
        let mut side = None;
        if split {
            side = Some(
                v_flex()
                    .id(eid(format!("task-context-{}", doc.screen)))
                    .w(px(330.))
                    .flex_none()
                    .border_l_1()
                    .border_color(c(pal::BORDER))
                    .bg(c(pal::SURFACE))
                    .overflow_y_scroll()
                    .child(context),
            );
        } else if has_context {
            scroll = scroll.child(
                context
                    .max_w(px(830.))
                    .border_t_1()
                    .border_color(c(pal::BORDER)),
            );
        }
        main = main.child(body.child(scroll).children(side));
        Some(
            row.child(
                main.on_key_down(cx.listener(|desk, ev: &KeyDownEvent, win, cx| {
                    let m = &ev.keystroke.modifiers;
                    if ev.keystroke.key == "enter"
                        && (m.platform || m.control)
                        && !m.alt
                        && !m.shift
                    {
                        cx.stop_propagation();
                        desk.save_task_card(false, win, cx);
                    }
                })),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks_and_reminders_show_only_active_values() {
        assert_eq!(
            super::checklist("- [X] Один\n[ ] Два\n\nТри"),
            vec![(true, "Один"), (false, "Два"), (false, "Три")]
        );
        let p = std::collections::HashMap::from([
            ("due".to_string(), "2026-12-31".to_string()),
            ("signal_time".to_string(), "15:00".to_string()),
        ]);
        assert_eq!(super::reminder_summary(&p, "off", 0), "Нет");
        assert!(super::reminder_summary(&p, "clock", 0).ends_with("в 15:00"));
    }
    use super::{FORM, choice_label, initial_trigger, select_trigger, supported};
    use crate::dsl::{Action, Component, Field};
    use std::collections::HashMap;

    fn draft() -> HashMap<String, String> {
        [
            ("status", "working"),
            ("due", "2027-01-02"),
            ("reminder", "За день"),
            ("signal_mode", "push:7"),
            ("signal_time", "12:40:05"),
            ("signal_date", ""),
            ("signal_event", "meeting-1"),
            ("signal_minutes", "15"),
        ]
        .map(|(k, v)| (k.into(), v.into()))
        .into()
    }
    #[test]
    fn exact_time_keeps_seconds_and_falls_back_to_due() {
        let mut p = draft();
        select_trigger(&mut p, "clock").unwrap();
        assert_eq!(p["signal_time"], "12:40:05");
        assert_eq!(p["signal_mode"], "push:7");
        assert_eq!(p["reminder"], "За день");
        assert!(!p.contains_key("signal_event") && !p.contains_key("signal_minutes"));
        p.remove("due");
        assert!(select_trigger(&mut p, "clock").is_err());
        p.insert("signal_date".into(), "2027-01-01".into());
        assert!(select_trigger(&mut p, "clock").is_ok());
        p.remove("signal_time");
        assert!(select_trigger(&mut p, "clock").is_err());
    }
    #[test]
    fn meeting_requires_selection_and_excludes_clock() {
        let mut p = draft();
        select_trigger(&mut p, "meeting").unwrap();
        assert_eq!(p["signal_minutes"], "15");
        assert_eq!(p["signal_event"], "meeting-1");
        assert!(!p.contains_key("signal_time") && !p.contains_key("signal_date"));
        p.remove("signal_event");
        assert!(select_trigger(&mut p, "meeting").is_err());
    }
    #[test]
    fn disabling_new_signal_preserves_due_reminder() {
        let mut p = draft();
        p.insert("status".into(), "done".into());
        assert!(select_trigger(&mut p, "meeting").is_err());
        select_trigger(&mut p, "off").unwrap();
        assert!(!p.keys().any(|k| k.starts_with("signal_")));
        assert_eq!(p["reminder"], "За день");
        let f = Field {
            name: "reminder".into(),
            options: vec!["".into()],
            ..Default::default()
        };
        assert!(choice_label(&f, 0).contains("09:00"));
    }
    #[test]
    fn prefilled_signal_is_visible_and_unrecognized_forms_fall_back() {
        let mut form = Component {
            kind: "form".into(),
            id: FORM.into(),
            submit: Some(Action {
                action: "personal_save".into(),
                ..Default::default()
            }),
            fields: vec![Field {
                name: "title".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(supported(&form));
        assert_eq!(initial_trigger(&form.fields), "off");
        form.fields.push(Field {
            name: "signal_time".into(),
            value: "08:30".into(),
            ..Default::default()
        });
        assert_eq!(initial_trigger(&form.fields), "clock");
        form.fields.push(Field {
            name: "future".into(),
            ..Default::default()
        });
        assert!(!supported(&form));
    }
}
