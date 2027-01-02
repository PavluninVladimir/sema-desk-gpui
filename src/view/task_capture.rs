//! Ввод на месте. Черновик и результат разбора действуют только на своём экране.
use super::*;
use crate::api::task_capture::Preview;
use gpui_kit::component::input::InputEvent;

pub(super) struct Capture {
    input: Entity<InputState>,
    original: String,
    revision: u64,
    raw: String,
    preview: Option<Preview>,
    error: Option<String>,
    saving: bool,
}
pub(super) struct Draft(String, Preview, Option<String>);

impl Capture {
    pub(super) fn unsaved_text(&self, cx: &App) -> Option<String> {
        let text = self.input.read(cx).value().to_string();
        (!text.is_empty()).then_some(text)
    }
}
impl Draft {
    pub(super) fn linked(target: String, title: String, project: String, details: String) -> Self {
        Self(
            target,
            Preview {
                title,
                project,
                ..Default::default()
            },
            Some(details),
        )
    }

    pub(super) fn unsaved_title(&self) -> String {
        self.1.title.clone()
    }
}

pub(super) fn available(screen: &str) -> bool {
    let base = screen.split('@').next().unwrap_or_default();
    matches!(
        base,
        "tasks:personal"
            | "tasks:personal~working"
            | "tasks:personal~done"
            | "tasks:personal~today"
            | "tasks:personal~hub:list"
    ) || base.starts_with("tasks:personal~today:")
        || base.starts_with("tasks:personal~hub:list:")
}
pub(super) fn add(a: &dsl::Action) -> bool {
    a.action == "$goto"
        && a.target.starts_with("tasks:personal~new")
        && a.label == "Добавить задачу"
}
pub(super) fn prepare(draft: &mut Option<Draft>, screen: &str, doc: &mut dsl::Document) {
    let Some(Draft(target, preview, details)) = draft.take() else {
        return;
    };
    if screen != target {
        return;
    }
    let Some(form) = doc.components.iter_mut().find(|c| c.id == "personal-task") else {
        return;
    };
    for f in &mut form.fields {
        if details.is_some() && !matches!(f.name.as_str(), "title" | "project" | "details") {
            continue;
        }
        match f.name.as_str() {
            "title" => f.value = preview.title.clone(),
            "details" => {
                f.value = details.clone().unwrap_or_else(|| {
                    preview
                        .tags
                        .iter()
                        .flatten()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
            }
            "due" => f.value = preview.due.clone(),
            "signal_time" => f.value = preview.time.clone(),
            "priority" => f.value = preview.priority.to_string(),
            "project" => f.value = preview.project.clone(),
            _ => {}
        }
    }
}

impl Desk {
    pub(super) fn begin_capture(
        &mut self,
        a: &dsl::Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(q) = &self.capture {
            q.input.update(cx, |field, cx| field.focus(win, cx));
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("Что сделать? Например, согласовать релиз завтра в 15:00")
        });
        cx.subscribe_in(&input, win, |this, field, ev: &InputEvent, _, cx| {
            let Some(q) = this
                .capture
                .as_mut()
                .filter(|q| q.input == *field && !q.saving)
            else {
                return;
            };
            match ev {
                InputEvent::Change => {
                    let value = field.read(cx).value().to_string();
                    if q.raw == value {
                        return;
                    }
                    q.raw = value;
                    q.error = None;
                    q.preview = None;
                    this.request_capture(false, cx);
                }
                InputEvent::PressEnter { .. } => this.request_capture(true, cx),
                _ => {}
            }
        })
        .detach();
        self.capture = Some(Capture {
            input: input.clone(),
            original: a.target.clone(),
            raw: String::new(),
            revision: 0,
            preview: None,
            error: None,
            saving: false,
        });
        input.update(cx, |field, cx| field.focus(win, cx));
        cx.notify();
    }
    fn request_capture(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(q) = self.capture.as_mut().filter(|q| !q.saving) else {
            return;
        };
        q.revision += 1;
        cx.notify();
        if q.raw.trim().is_empty() {
            return;
        }
        let rev = q.revision;
        let id = q.input.entity_id();
        let screen = self.screen.clone();
        let raw = q.raw.clone();
        let cached = q.preview.clone();
        q.saving = commit;
        q.error = None;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            if !commit {
                executor.timer(Duration::from_millis(160)).await;
            }
            let current = this.read_with(cx, |d, _| {
                d.capture
                    .as_ref()
                    .is_some_and(|q| q.input.entity_id() == id && q.revision == rev)
            });
            if !matches!(current, Ok(true)) {
                return;
            }
            let (result, retry) = executor
                .spawn(async move {
                    let p = match cached {
                        Some(p) => p,
                        None => match client.task_capture(&screen, &raw, "") {
                            Ok(p) => p,
                            Err(e) => return (Err(e), None),
                        },
                    };
                    if commit {
                        let result = client.task_capture(&screen, &raw, &p.token);
                        let retry = result
                            .as_ref()
                            .err()
                            .filter(|e| !e.is::<crate::api::task_capture::Rejected>())
                            .map(|_| p);
                        (result, retry)
                    } else {
                        (Ok(p), None)
                    }
                })
                .await;
            let _ = this.update(cx, |desk, cx| {
                let Some(q) = desk
                    .capture
                    .as_mut()
                    .filter(|q| q.input.entity_id() == id && q.revision == rev)
                else {
                    return;
                };
                q.saving = false;
                match result {
                    Ok(p) if p.saved => {
                        desk.capture = None;
                        desk.info = Some(format!("Добавлено · {}", p.title));
                        desk.load(desk.screen.clone(), cx);
                    }
                    Ok(p) => q.preview = Some(p),
                    Err(err) => {
                        q.error = Some(err.to_string());
                        q.preview = retry;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn close_capture(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.capture.as_ref().is_some_and(|q| q.saving) {
            return;
        }
        self.capture = None;
        win.focus(&self.workspace_focus, cx);
        cx.notify();
    }
    pub(super) fn capture_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(q) = &self.capture else {
            return div().into_any_element();
        };
        let mut card = v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .child(
                div()
                    .w_full()
                    .on_key_down(cx.listener(|d, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.key == "escape" {
                            d.close_capture(w, cx);
                            cx.stop_propagation()
                        }
                    }))
                    .child(
                        Input::new(&q.input)
                            .aria_label("Быстрое создание задачи")
                            .disabled(q.saving),
                    ),
            );
        let mut details = h_flex().flex_wrap().gap(px(6.));
        if let Some(p) = &q.preview {
            let chip = |label: &str| {
                text(label, 13., pal::ACCENT)
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(c(pal::ACCENT_BG))
            };
            if p.title != q.raw.trim() {
                card = card.child(
                    text(&p.title, 15., pal::TEXT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                );
            }
            if !p.due.is_empty() {
                details = details.child(chip(&task_list::task_date(&p.due)))
            }
            if !p.time.is_empty() {
                let extra = if p.zone.is_empty() || p.zone == crate::api::local_timezone() {
                    String::new()
                } else {
                    format!(" {}", p.zone)
                };
                details = details.child(chip(&format!("Напомнить в {}{}", p.time, extra)));
            }
            if !p.project_name.is_empty() {
                details = details.child(chip(&p.project_name))
            }
            if p.priority != 2 {
                details = details.child(chip(if p.priority == 3 {
                    "Высокий приоритет"
                } else {
                    "Низкий приоритет"
                }))
            }
            for tag in p.tags.iter().flatten() {
                details = details.child(chip(&format!("#{tag}")))
            }
        }
        if let Some(error) = &q.error {
            details = details.child(text(error, 14., pal::MUTED));
        } else if q.preview.is_none() {
            details = details.child(text(
                if q.raw.trim().is_empty() {
                    "Завтра в 15:00   ·   @проект   ·   #тег   ·   !1 высокий приоритет"
                } else {
                    "Проверяю свойства…"
                },
                13.,
                pal::MUTED,
            ))
        }
        let controls = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                Button::new("capture-open")
                    .small()
                    .ghost()
                    .label("Подробнее")
                    .disabled(
                        q.saving
                            || q.error.is_some()
                            || (!q.raw.trim().is_empty() && q.preview.is_none()),
                    )
                    .on_click(cx.listener(|d, _, _, cx| {
                        let Some(q) = d.capture.take() else { return };
                        if let Some(p) = q.preview {
                            d.capture_draft = Some(Draft(q.original.clone(), p, None))
                        }
                        d.navigate(q.original, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("capture-clear")
                    .small()
                    .ghost()
                    .label("Отмена")
                    .disabled(q.saving)
                    .on_click(cx.listener(|d, _, w, cx| d.close_capture(w, cx))),
            )
            .child(
                Button::new("capture-submit")
                    .small()
                    .primary()
                    .label(if q.saving {
                        "Создаю…"
                    } else {
                        "Создать ↵"
                    })
                    .disabled(q.saving || q.raw.trim().is_empty())
                    .on_click(cx.listener(|d, _, _, cx| d.request_capture(true, cx))),
            );
        card.child(details).child(controls).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, Preview, available, dsl, prepare};
    #[test]
    fn only_task_lists_and_selected_day() {
        for screen in [
            "tasks:personal",
            "tasks:personal@A",
            "tasks:personal~working@B",
            "tasks:personal~today:2026-12-31",
            "tasks:personal~hub:list",
        ] {
            assert!(available(screen));
        }
        for screen in [
            "calendar",
            "tasks:personal~wiki",
            "tasks:personal~new",
            "tasks:personal~edit:X",
            "tasks:personal~todayX",
        ] {
            assert!(!available(screen));
        }
    }
    #[test]
    fn details_receive_only_the_recognized_fields() {
        let target = "tasks:personal~new@P";
        let mut doc = dsl::Document::default();
        doc.components.push(dsl::Component {
            id: "personal-task".into(),
            fields: [
                "title",
                "due",
                "project",
                "priority",
                "signal_time",
                "details",
                "status",
            ]
            .map(|name| dsl::Field {
                name: name.into(),
                value: "todo".into(),
                ..Default::default()
            })
            .to_vec(),
            ..Default::default()
        });
        let mut draft = Some(Draft(
            target.to_owned(),
            Preview {
                title: "Согласовать релиз".into(),
                due: "2026-12-31".into(),
                project: "P".into(),
                priority: 3,
                time: "15:00".into(),
                tags: Some(vec!["релиз".into()]),
                ..Default::default()
            },
            None,
        ));
        prepare(&mut draft, target, &mut doc);
        assert!(draft.is_none());
        assert_eq!(
            doc.components[0]
                .fields
                .iter()
                .map(|f| f.value.as_str())
                .collect::<Vec<_>>(),
            [
                "Согласовать релиз",
                "2026-12-31",
                "P",
                "3",
                "15:00",
                "#релиз",
                "todo"
            ]
        );
    }
}
