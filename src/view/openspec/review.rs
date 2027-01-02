use super::*;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step<'a> {
    Requirement,
    Criterion(&'a str),
    Report,
}

fn step(criteria: &[String], index: usize) -> Step<'_> {
    match index {
        0 => Step::Requirement,
        i => criteria
            .get(i - 1)
            .map_or(Step::Report, |value| Step::Criterion(value)),
    }
}

pub(super) fn executor_label(executor: &str) -> &str {
    match executor {
        "" => "Любой доступный",
        "codex" => "Codex",
        "claude" => "Claude",
        "pi" => "Pi",
        "Desk" | "Desktop" | "Деск" | "Sema Desk" | "Сёма Деск" => "Сёма на Mac",
        "житель" | "Житель" => "Устройство",
        other => other,
    }
}

pub(super) fn paragraph(value: &str) -> Div {
    plain_paragraph(&service_wording(value))
}

fn plain_paragraph(value: &str) -> Div {
    text(value, 14., pal::TEXT)
        .w_full()
        .min_w_0()
        .whitespace_normal()
}

pub(super) fn heading(label: &str) -> Div {
    text(label, 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD)
}

fn attached_file(repo: &str, file: &str) -> Option<PathBuf> {
    let relative = Path::new(file);
    if file.is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let repo = Path::new(repo).canonicalize().ok()?;
    let file = repo.join(relative).canonicalize().ok()?;
    (file.starts_with(repo) && file.is_file()).then_some(file)
}

fn reveal_file(repo: &str, file: &str) -> Result<(), &'static str> {
    let path = attached_file(repo, file).ok_or("Файл пока недоступен в привязанной папке")?;
    #[cfg(target_os = "macos")]
    Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&path)
        .spawn()
        .map_err(|_| "Не удалось показать файл в Finder")?;
    #[cfg(not(target_os = "macos"))]
    open_path(
        path.parent()
            .and_then(Path::to_str)
            .ok_or("Папка файла недоступна")?,
    );
    Ok(())
}

impl Desk {
    pub(super) fn openspec_connections(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        let mut group = v_flex().gap(px(5.)).child(heading("Связанные файлы")).when(
            row.locations.len() > 1 && !row.item.files.is_empty(),
            |d| {
                d.child(
                    text(
                        &format!("Папка файлов · {}", row.source.repo),
                        13.,
                        pal::MUTED,
                    )
                    .whitespace_normal(),
                )
            },
        );
        for (i, file) in row.item.files.iter().enumerate() {
            let path = file.clone();
            let repo = row.source.repo.clone();
            let key = row.key();
            group = group.child(
                h_flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .items_center()
                    .min_w_0()
                    .child(plain_paragraph(file).flex_1().min_w(px(155.)))
                    .child(
                        Button::new(eid(format!("openspec-reveal-{i}")))
                            .ghost()
                            .label("Показать в папке")
                            .accessibility_label(s(&format!("Показать файл {file} в папке")))
                            .on_click(cx.listener(move |desk, _, _, cx| {
                                let (repo, path, key) = (repo.clone(), path.clone(), key.clone());
                                desk.openspec.file_error = None;
                                let job = cx
                                    .background_executor()
                                    .spawn(async move { reveal_file(&repo, &path) });
                                cx.spawn(async move |desk, cx| {
                                    let result = job.await;
                                    let _ = desk.update(cx, |desk, cx| {
                                        desk.openspec.file_error =
                                            result.err().map(|message| (key, message));
                                        cx.notify();
                                    });
                                })
                                .detach();
                            })),
                    ),
            );
        }
        if row.item.files.is_empty() {
            group = group.child(text("Файлы не указаны", 13., pal::MUTED));
        }
        if let Some((_, error)) = self
            .openspec
            .file_error
            .as_ref()
            .filter(|(key, _)| row.has_key(key))
        {
            group = group.child(paragraph(error));
        }
        group
    }

    pub(super) fn openspec_walkthrough(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        let state = &self.openspec;
        let item = &row.item;
        let key = row.key();
        let current = state
            .walkthrough
            .as_ref()
            .filter(|(key, _)| row.has_key(key))
            .map(|(_, i)| *i);
        let mut block = v_flex().min_w_0().gap(px(8.)).child(
            h_flex().child(
                Button::new("openspec-show-me")
                    .label(if current.is_some() {
                        "Закрыть показ"
                    } else {
                        "Покажи мне"
                    })
                    .selected(current.is_some())
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.openspec.walkthrough = if current.is_some() {
                            None
                        } else {
                            desk.openspec.selected = Some(key.clone());
                            Some((key.clone(), 0))
                        };
                        cx.notify();
                    })),
            ),
        );
        let Some(current) = current else { return block };
        let last = item.criteria.len() + 1;
        let current = current.min(last);
        let mut page = v_flex()
            .gap(px(8.))
            .min_w_0()
            .p(px(12.))
            .rounded(px(8.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .child(text(
                &format!("Шаг {} из {}", current + 1, last + 1),
                12.,
                pal::MUTED,
            ));
        page = match step(&item.criteria, current) {
            Step::Requirement => page
                .child(heading("Требование"))
                .child(paragraph(if item.goal.is_empty() {
                    &item.title
                } else {
                    &item.goal
                }))
                .when(!item.decision.is_empty(), |d| {
                    d.child(heading("Решение")).child(paragraph(&item.decision))
                }),
            Step::Criterion(value) => page
                .child(heading("Критерий проверки"))
                .child(paragraph(value)),
            Step::Report => page
                .child(heading("Результат"))
                .child(paragraph(if item.result.is_empty() {
                    "Результат ещё не представлен."
                } else {
                    &item.result
                }))
                .child(heading("Свидетельства проверок"))
                .child(paragraph(if item.evidence.is_empty() {
                    "Свидетельства проверок не приложены."
                } else {
                    &item.evidence
                })),
        };
        let mut nav = h_flex().flex_wrap().gap(px(6.));
        for (id, label, dest, disabled) in [
            (
                "openspec-stage-back",
                "Назад",
                current.saturating_sub(1),
                current == 0,
            ),
            (
                "openspec-stage-next",
                "Дальше",
                (current + 1).min(last),
                current == last,
            ),
        ] {
            let key = row.key();
            nav = nav.child(
                Button::new(eid(id.to_owned()))
                    .ghost()
                    .label(label)
                    .disabled(disabled)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.openspec.walkthrough = Some((key.clone(), dest));
                        cx.notify();
                    })),
            );
        }
        block = block.child(page.child(nav));
        block
    }

    pub(super) fn openspec_executor(&self, row: &Row) -> Div {
        let executor = executor_label(&row.item.executor);
        let mut details = v_flex()
            .gap(px(5.))
            .child(heading("Исполнитель"))
            .child(paragraph(executor));
        if row.item.status == Status::Queued {
            details = details.child(
                text(
                    &format!("Рабочая папка · {}", row.source.repo),
                    13.,
                    pal::MUTED,
                )
                .whitespace_normal(),
            );
        }
        details
    }

    pub(super) fn openspec_attempts(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        let key = row.key();
        let expanded = self
            .openspec
            .history
            .as_ref()
            .is_some_and(|key| row.has_key(key));
        let mut history = v_flex().gap(px(6.)).child(
            h_flex().child(
                Button::new("openspec-history")
                    .ghost()
                    .label(s(&format!("История · {}", row.item.history.len())))
                    .selected(expanded)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.openspec.history = (!expanded).then(|| key.clone());
                        cx.notify();
                    })),
            ),
        );
        if expanded {
            for event in row.item.history.iter().rev() {
                history = history.child(paragraph(event).p(px(8.)).bg(c(pal::BG)).rounded(px(6.)));
            }
        }
        history
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, attached_file, step};

    #[test]
    fn walkthrough_has_one_step_per_criterion_and_a_separate_report() {
        let items = vec!["Проверить переход".into(), "Проверить сохранение".into()];
        assert_eq!(step(&items, 0), Step::Requirement);
        assert_eq!(step(&items, 1), Step::Criterion("Проверить переход"));
        assert_eq!(step(&items, 2), Step::Criterion("Проверить сохранение"));
        assert_eq!(step(&items, 3), Step::Report);
        assert_eq!(step(&[], 1), Step::Report);
    }

    #[test]
    fn linked_files_stay_inside_the_repository() {
        let repo = env!("CARGO_MANIFEST_DIR");
        assert!(attached_file(repo, "src/view/openspec.rs").is_some());
        assert!(attached_file(repo, "src/view").is_none());
        assert!(attached_file(repo, "/etc/hosts").is_none());
        assert!(attached_file(repo, "../elsewhere").is_none());
    }
}
