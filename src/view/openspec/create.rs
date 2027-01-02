use super::*;

pub(super) struct Draft {
    title: Entity<InputState>,
    goal: Entity<TextareaState>,
    criteria: Entity<TextareaState>,
    tasks: Entity<TextareaState>,
    decision: Entity<TextareaState>,
    files: Entity<TextareaState>,
    executor: Executor,
    source: Option<usize>,
    error: Option<String>,
    saving: bool,
}

#[derive(Serialize)]
struct Create<'a> {
    operation: &'static str,
    repo: &'a str,
    project: &'a str,
    profile: &'a str,
    title: &'a str,
    goal: &'a str,
    criteria: Vec<&'a str>,
    tasks: Vec<&'a str>,
    decision: &'a str,
    files: Vec<&'a str>,
    executor: &'static str,
}

fn lines(value: &str) -> Vec<&str> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Executor {
    #[default]
    Any,
    Codex,
    Claude,
    Pi,
}

impl Executor {
    const OPTIONS: [(Self, &'static str, &'static str); 4] = [
        (Self::Any, "Любой", ""),
        (Self::Codex, "Codex", "codex"),
        (Self::Claude, "Claude", "claude"),
        (Self::Pi, "Pi", "pi"),
    ];

    fn code(self) -> &'static str {
        Self::OPTIONS
            .iter()
            .find(|(option, _, _)| *option == self)
            .map_or("", |(_, _, code)| *code)
    }
}

const TEMPLATES: [(&str, &str, &str); 2] = [
    (
        "Новая возможность",
        "Описанный сценарий доступен через обычный вход в функцию.\nРезультат подтверждён целевой проверкой.",
        "Уточнить сценарий и затронутые части.\nРеализовать изменение.\nПроверить сценарий и приложить результат.",
    ),
    (
        "Исправление ошибки",
        "Исходная ошибка больше не воспроизводится.\nПроверка покрывает случай, в котором возникал сбой.",
        "Зафиксировать условия возникновения ошибки.\nУстранить причину.\nПовторить исходный сценарий и связанные проверки.",
    ),
];

fn check_fields(
    title: &str,
    goal: &str,
    criteria: &str,
    tasks: &str,
    files: &str,
) -> Result<(), String> {
    let mut missing = Vec::new();
    for (name, value) in [
        ("название", title),
        ("цель", goal),
        ("критерии приёмки", criteria),
        ("задачи", tasks),
    ] {
        if value.trim().is_empty() {
            missing.push(name);
        }
    }
    if !missing.is_empty() {
        return Err(format!("Заполните {}.", missing.join(", ")));
    }
    for path in lines(files) {
        if path.contains(['\\', ':']) || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(format!(
                "Укажите путь от папки плана без переходов в другие папки: {path}"
            ));
        }
    }
    Ok(())
}

impl Desk {
    pub(super) fn start_zamysel_form(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.openspec.draft = Some(Draft {
            title: cx.new(|cx| InputState::new(win, cx)),
            goal: cx.new(|cx| TextareaState::new(win, cx).auto_grow(2, 6)),
            criteria: cx.new(|cx| TextareaState::new(win, cx).auto_grow(2, 8)),
            tasks: cx.new(|cx| TextareaState::new(win, cx).auto_grow(2, 6)),
            decision: cx.new(|cx| TextareaState::new(win, cx).auto_grow(1, 4)),
            files: cx.new(|cx| TextareaState::new(win, cx).auto_grow(1, 4)),
            executor: Executor::Any,
            source: (self.openspec.available.len() == 1).then_some(0),
            error: None,
            saving: false,
        });
        cx.notify();
    }

    fn save_zamysel(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.openspec.draft else {
            return;
        };
        if draft.saving {
            return;
        }
        let Some(source) = draft
            .source
            .and_then(|i| self.openspec.available.get(i))
            .cloned()
        else {
            draft.error = Some("Выберите привязанную папку.".into());
            cx.notify();
            return;
        };
        let Some(client) = self.client.clone() else {
            draft.error = Some("Подключение к профилю недоступно.".into());
            cx.notify();
            return;
        };
        let title = draft.title.read(cx).value().trim().to_owned();
        let goal = draft.goal.read(cx).value().trim().to_owned();
        let criteria = draft.criteria.read(cx).value().to_string();
        let tasks = draft.tasks.read(cx).value().to_string();
        let decision = draft.decision.read(cx).value().trim().to_owned();
        let files = draft.files.read(cx).value().to_string();
        let executor = draft.executor.code();
        if let Err(error) = check_fields(&title, &goal, &criteria, &tasks, &files) {
            draft.error = Some(error);
            cx.notify();
            return;
        }
        draft.saving = true;
        draft.error = None;
        let ticket = self.openspec.ticket;
        let profile = self.profile.id.clone();
        let job = cx.background_executor().spawn(async move {
            client
                .check_openspec_owner()
                .map_err(|error| error.to_string())?;
            let items = request(&Create {
                operation: "create",
                repo: &source.repo,
                project: &source.project,
                profile: &profile,
                title: &title,
                goal: &goal,
                criteria: lines(&criteria),
                tasks: lines(&tasks),
                decision: &decision,
                files: lines(&files),
                executor,
            })?;
            let first = items
                .into_iter()
                .next()
                .ok_or("Агент не вернул созданный план.")?;
            Ok::<_, String>((source.project, first.root, first.change, first.id))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                if desk.openspec.ticket != ticket {
                    return;
                }
                let Some(draft) = &mut desk.openspec.draft else {
                    return;
                };
                match result {
                    Ok(key) => {
                        desk.openspec.draft = None;
                        desk.openspec.search = None;
                        desk.openspec.selected = Some(key);
                        desk.openspec.offset = 0;
                        desk.openspec.filter = Filter::Decisions;
                        desk.load_openspec(None, cx);
                    }
                    Err(error) => {
                        draft.saving = false;
                        draft.error = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn zamysel_form(&self, draft: &Draft, cx: &mut Context<Self>) -> AnyElement {
        let mut repositories = h_flex().flex_wrap().gap(px(4.));
        for (i, source) in self.openspec.available.iter().enumerate() {
            let label = if source.name == source.label {
                source.label.clone()
            } else {
                format!("{} · {}", source.name, source.label)
            };
            repositories = repositories.child(
                Button::new(eid(format!("zamysel-repo-{i}")))
                    .ghost()
                    .justify_start()
                    .label(label)
                    .tooltip(s(&source.repo))
                    .selected(draft.source == Some(i))
                    .disabled(draft.saving)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if let Some(draft) = &mut desk.openspec.draft {
                            draft.source = Some(i);
                            cx.notify();
                        }
                    })),
            );
        }
        let mut templates =
            h_flex()
                .flex_wrap()
                .gap(px(4.))
                .items_center()
                .child(text("Шаблоны", 13., pal::MUTED));
        for (i, (name, criteria, tasks)) in TEMPLATES.into_iter().enumerate() {
            templates = templates.child(
                Button::new(eid(format!("zamysel-template-{i}")))
                    .ghost()
                    .label(name)
                    .disabled(draft.saving)
                    .on_click(cx.listener(move |desk, _, win, cx| {
                        let Some(draft) = &mut desk.openspec.draft else {
                            return;
                        };
                        for (field, value) in [(&draft.criteria, criteria), (&draft.tasks, tasks)] {
                            if field.read(cx).value().trim().is_empty() {
                                field.update(cx, |field, cx| field.set_value(s(value), win, cx));
                            }
                        }
                        draft.error = None;
                        cx.notify();
                    })),
            );
        }
        let mut executors = h_flex().flex_wrap().gap(px(4.));
        for (executor, name, key) in Executor::OPTIONS {
            executors = executors.child(
                Button::new(eid(format!("zamysel-executor-{key}")))
                    .ghost()
                    .label(name)
                    .selected(draft.executor == executor)
                    .disabled(draft.saving)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if let Some(draft) = &mut desk.openspec.draft {
                            draft.executor = executor;
                            cx.notify();
                        }
                    })),
            );
        }
        let mut form = v_flex()
            .id("zamysel-create")
            .size_full()
            .overflow_y_scroll()
            .p(px(16.))
            .gap(px(7.))
            .child(text("Новый план", 22., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(text("Папка плана", 14., pal::TEXT))
            .child(repositories)
            .child(templates)
            .child(text("Название", 14., pal::TEXT))
            .child(
                Input::new(&draft.title)
                    .aria_label("Название")
                    .disabled(draft.saving),
            );
        for (label, input) in [
            ("Цель", &draft.goal),
            ("Критерии приёмки, по одному на строку", &draft.criteria),
            ("Задачи, по одной на строку", &draft.tasks),
            ("Решение", &draft.decision),
            (
                "Файлы относительно папки плана, по одному на строку",
                &draft.files,
            ),
        ] {
            form = form.child(text(label, 14., pal::TEXT)).child(
                Textarea::new(input)
                    .aria_label(s(label))
                    .disabled(draft.saving),
            );
        }
        form = form
            .child(text("Исполнитель", 14., pal::TEXT))
            .child(executors);
        let mut actions = v_flex()
            .flex_none()
            .min_w_0()
            .gap(px(6.))
            .p(px(12.))
            .border_t_1()
            .border_color(c(pal::BORDER));
        if let Some(error) = &draft.error {
            actions = actions.child(text(error, 14., pal::TEXT).whitespace_normal());
        }
        actions = actions.child(
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("zamysel-save")
                        .label(if draft.saving {
                            "Сохраняю…"
                        } else {
                            "Создать план"
                        })
                        .disabled(draft.saving)
                        .on_click(cx.listener(|desk, _, _, cx| desk.save_zamysel(cx))),
                )
                .child(
                    Button::new("zamysel-cancel")
                        .ghost()
                        .label("Отмена")
                        .disabled(draft.saving)
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.openspec.draft = None;
                            cx.notify();
                        })),
                ),
        );
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(form),
            )
            .child(actions)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Create, Executor, check_fields, lines};

    #[test]
    fn create_request_keeps_tasks_and_criteria_separate() {
        let json = serde_json::to_value(Create {
            operation: "create",
            repo: "/work",
            project: "tasks:personal@id",
            profile: "here",
            title: "Новый план",
            goal: "Обновить экран",
            criteria: lines(" Сохранение работает\r\n\r\n Ход назад работает "),
            tasks: lines(" Добавить форму\n Проверить сохранение"),
            decision: "Использовать существующий экран",
            files: lines(" src/view.rs\n tests/flow.rs "),
            executor: Executor::Codex.code(),
        })
        .unwrap();
        assert_eq!(
            json["criteria"],
            serde_json::json!(["Сохранение работает", "Ход назад работает"])
        );
        assert_eq!(
            json["tasks"],
            serde_json::json!(["Добавить форму", "Проверить сохранение"])
        );
        assert_eq!(json["project"], "tasks:personal@id");
        assert_eq!(json["decision"], "Использовать существующий экран");
        assert_eq!(
            json["files"],
            serde_json::json!(["src/view.rs", "tests/flow.rs"])
        );
        assert_eq!(json["executor"], "codex");
    }
    #[test]
    fn validation_reports_missing_fields_and_rejects_nonlocal_paths() {
        let missing = check_fields("", "цель", "  ", "", "").unwrap_err();
        assert_eq!(missing, "Заполните название, критерии приёмки, задачи.");
        for path in [
            "/tmp/config",
            "C:/code",
            "src/../file",
            "src//file",
            "src\\file",
        ] {
            assert!(check_fields("план", "цель", "проверка", "задача", path).is_err());
        }
        assert!(check_fields("план", "цель", "проверка", "задача", "src/file.md").is_ok());
    }
}
