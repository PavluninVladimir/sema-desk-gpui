//! Плоские списки личных задач и страниц Вики. Команды, включая версию объекта,
//! берём из ответа целиком. У общего текста и чужих списков свой рендерер.
use super::*;
mod pages;

pub(super) fn screen(id: &str) -> bool {
    tasks(id) || pages::screen(id)
}
fn tasks(id: &str) -> bool {
    matches!(
        id.split('@').next(),
        Some("tasks:personal" | "tasks:personal~working" | "tasks:personal~done")
    )
}

struct Task<'a> {
    edit: &'a dsl::Action,
    toggle: &'a dsl::Action,
    alerts: &'a [dsl::Action],
}
fn task(row: &dsl::Component) -> Option<Task<'_>> {
    let [edit, toggle, alerts @ ..] = row.actions.as_slice() else {
        return None;
    };
    if row.kind != "row"
        || row.name().is_empty()
        || edit.action != "$goto"
        || !edit.target.starts_with("tasks:personal~edit:")
        || !matches!(
            toggle.action.as_str(),
            "personal_finish" | "personal_reopen"
        )
        || toggle.target.is_empty()
        || !alerts.iter().all(|a| {
            matches!(
                a.action.as_str(),
                "personal_signal_stop" | "personal_signal_later"
            )
        })
        || !row.selects.is_empty()
        || !row.menu.is_empty()
        || !row.toggle.is_empty()
        || !row.badge.is_empty()
        || !row.badges.is_empty()
        || !row.facts.is_empty()
        || row.progress.is_some()
        || !row.text.is_empty()
    {
        return None;
    }
    Some(Task {
        edit,
        toggle,
        alerts,
    })
}

pub(super) fn group(id: &str, c: &dsl::Component) -> bool {
    !c.children.is_empty()
        && ((tasks(id) && c.children.iter().all(|r| task(r).is_some()))
            || (pages::screen(id) && c.children.iter().all(|r| pages::open(r).is_some())))
        && c.actions.is_empty()
        && c.lazy.is_empty()
        && !c.collapsed
        && c.caption.is_empty()
        && c.subtitle.is_empty()
        && c.text.is_empty()
        && c.style.is_empty()
}

// Срок задаётся днём. Время сигнала сохраняем вместе с точностью и часовым поясом.
// Неизвестный формат подписи показываем без сокращения.
#[derive(Debug, Default, PartialEq)]
struct Caption<'a> {
    project: &'a str,
    state: &'a str,
    due: &'a str,
    alarm: &'a str,
}
fn caption(value: &str) -> Caption<'_> {
    const SEP: &str = " · ";
    let parts: Vec<_> = value.split(SEP).collect();
    let Some(i) = parts
        .iter()
        .rposition(|p| matches!(*p, "К выполнению" | "В работе" | "Готово" | "Отменено"))
    else {
        return Caption {
            state: value,
            ..Default::default()
        };
    };
    let project = if i > 0 {
        let n = parts[..i]
            .iter()
            .map(|p| p.len() + SEP.len())
            .sum::<usize>();
        &value[..n - SEP.len()]
    } else {
        ""
    };
    let mut result = Caption {
        project,
        state: parts[i],
        ..Default::default()
    };
    let rest = value[project.len()..].trim_start_matches(SEP);
    let rest = rest[parts[i].len()..].trim_start_matches(SEP);
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        (result.due, result.alarm) = rest.split_once(SEP).unwrap_or((rest, ""));
    } else {
        result.alarm = rest;
    }
    result
}

const MONTHS: [&str; 12] = [
    "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
];

pub(super) fn task_date(label: &str) -> String {
    if label.len() == 10
        && let Ok(d) = jiff::civil::Date::strptime("%Y-%m-%d", label)
    {
        format!(
            "{} {} {}",
            d.day(),
            MONTHS[d.month() as usize - 1],
            d.year()
        )
    } else {
        label.to_owned()
    }
}

fn project_color(project: &str, tint: &str, panel: &[dsl::PanelItem]) -> Option<u32> {
    if project.is_empty() || project == "Без проекта" {
        return None;
    }
    planner::color_sample(tint).or_else(|| {
        panel
            .iter()
            .find(|p| p.group == "Проекты" && p.title == project)
            .and_then(|p| planner::color_sample(&p.meta))
    })
}

// Формат сервера «вид · [условие ·] дата время зона [· ещё N]».
// Часовой пояс снимаем только при точном совпадении с системным.
fn compact_signal(label: &str, local: &str, year: i16) -> String {
    let mut parts: Vec<String> = label.split(" · ").map(String::from).collect();
    if !matches!(
        parts.first().map(String::as_str),
        Some("Уведомление" | "Будильник" | "Push")
    ) {
        return label.to_owned();
    }
    for i in 1..parts.len() {
        let mut words = parts[i].split_whitespace();
        let (Some(date), Some(clock), Some(zone), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        if date.len() != 10 || clock.len() != 8 || clock.parse::<jiff::civil::Time>().is_err() {
            continue;
        }
        let Ok(d) = jiff::civil::Date::strptime("%d.%m.%Y", date) else {
            continue;
        };
        let mut value = format!("{} {}", d.day(), MONTHS[d.month() as usize - 1]);
        if d.year() != year {
            value.push_str(&format!(" {}", d.year()))
        }
        value.push_str(" · ");
        value.push_str(clock.strip_suffix(":00").unwrap_or(clock));
        if zone != local {
            value.push(' ');
            value.push_str(zone);
        }
        parts[i] = value;
        if parts[0] == "Уведомление" {
            parts.remove(0);
        }
        return parts.join(" · ");
    }
    label.to_owned()
}

impl Desk {
    pub(super) fn task_group(
        &self,
        group: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wiki = pages::screen(&self.screen);
        let title = if wiki {
            pages::heading(&group.title)
        } else {
            &group.title
        };
        let color = if group.title == "Просрочено" {
            pal::ALERT
        } else {
            pal::TEXT
        };
        let header = h_flex()
            .gap(px(12.))
            .items_center()
            .pt(px(10.))
            .pb(px(7.))
            .child(text(title, 19., color).font_weight(FontWeight::BOLD))
            .child(
                text(&group.children.len().to_string(), 15., pal::MUTED)
                    .font_weight(FontWeight::MEDIUM),
            );
        let mut list = v_flex().w_full().min_w_0().flex_none().child(header)
            .id(eid(format!("task-group-{path}")))
            .when(wiki, |list| list.role(accesskit::Role::List).aria_label("Страницы Вики"));
        for (i, row) in group.children.iter().enumerate() {
            list = list.child(self.row(row, format!("{path}.{i}"), cx));
        }
        list.into_any_element()
    }

    pub(super) fn task_item(
        &self,
        row: &dsl::Component,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if row.style == "empty"
            && row.actions.is_empty()
            && row.selects.is_empty()
            && row.toggle.is_empty()
        {
            return Some(
                v_flex()
                    .w_full()
                    .py(px(42.))
                    .px(px(12.))
                    .gap(px(9.))
                    .items_center()
                    .child(
                        Icon::default()
                            .path(if pages::screen(&self.screen) {
                                "icons/book-open.svg"
                            } else {
                                "icons/list-checks.svg"
                            })
                            .size(px(26.))
                            .text_color(c(pal::MUTED)),
                    )
                    .child(
                        text(row.name(), 19., pal::TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center(),
                    )
                    .child(
                        text(&row.caption, 15., pal::MUTED)
                            .text_center()
                            .max_w(px(400.)),
                    )
                    .into_any_element(),
            );
        }
        if pages::screen(&self.screen) {
            return self.page_item(row, path, cx);
        }
        let Task {
            edit,
            toggle,
            alerts,
        } = task(row)?;
        let done = toggle.action == "personal_reopen";
        let info = caption(&row.caption);
        let label = if done {
            "Вернуть в работу"
        } else {
            "Завершить задачу"
        };
        let toggle = toggle.clone();
        let circle = div()
            .flex_none()
            .size(px(18.))
            .rounded_full()
            .border_1()
            .border_color(if done {
                c(pal::ACCENT)
            } else {
                c(pal::FAINT).opacity(0.65)
            })
            .flex()
            .justify_center()
            .items_center()
            .when(done, |d| {
                d.bg(appearance::solid(pal::ACCENT)).child(
                    text("✓", 12., pal::CARD)
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(14.)),
                )
            });
        let check = Button::new(eid(format!("task-check-{path}")))
            .small()
            .ghost()
            .size(px(30.))
            .p_0()
            .accessibility_label(s(&format!("{} · {}", label, row.name())))
            .tooltip(label)
            .toggled(done)
            .disabled(self.busy)
            .child(circle)
            .on_click(cx.listener(move |this, _, win, cx| {
                this.run(toggle.clone(), HashMap::new(), false, win, cx)
            }));

        let title = text(row.name(), 16., if done { pal::MUTED } else { pal::TEXT })
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(22.))
            .flex_1()
            .min_w_0()
            .when(done, |d| d.line_through());
        let heading = h_flex()
            .items_start()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .child(title)
            .when(!info.due.is_empty(), |d| {
                d.child(
                    text(&task_date(info.due), 14., pal::MUTED)
                        .line_height(px(22.))
                        .max_w(relative(0.42))
                        .text_right(),
                )
            });
        let mut meta = h_flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(px(7.))
            .items_center();
        if !info.project.is_empty() {
            let color = project_color(
                info.project,
                &row.tint,
                self.doc
                    .as_ref()
                    .map(|d| d.panel.as_slice())
                    .unwrap_or_default(),
            );
            meta = meta.child(
                h_flex()
                    .min_w_0()
                    .max_w_full()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        div().size(px(7.)).rounded_full().flex_none().bg(color
                            .map(rgb)
                            .map(Hsla::from)
                            .unwrap_or_else(|| c(pal::FAINT))),
                    )
                    .child(
                        text(info.project, 13., pal::MUTED)
                            .line_height(px(18.))
                            .min_w_0(),
                    ),
            );
        }
        if !info.state.is_empty() {
            let color = match info.state {
                "В работе" => pal::ACCENT,
                "Отменено" => pal::WARN,
                _ => pal::MUTED,
            };
            if !info.project.is_empty() {
                meta = meta.child(text("·", 13., pal::MUTED));
            }
            meta = meta.child(
                text(info.state, 13., color)
                    .line_height(px(18.))
                    .min_w_0()
                    .max_w_full(),
            );
        }
        if !info.alarm.is_empty() {
            let color = if alerts.is_empty() {
                pal::MUTED
            } else {
                pal::ALERT
            };
            let now = jiff::ZonedDateTime::now();
            let short = compact_signal(
                info.alarm,
                now.time_zone().iana_name().unwrap_or(""),
                now.year(),
            );
            let full = s(info.alarm);
            meta = meta.child(
                h_flex()
                    .id(eid(format!("task-alarm-{path}")))
                    .tooltip(move |win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(win, cx)
                    })
                    .max_w_full()
                    .min_w_0()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        Icon::default()
                            .path("icons/bell.svg")
                            .size(px(14.))
                            .text_color(c(color))
                            .flex_none(),
                    )
                    .child(text(&short, 13., color).line_height(px(18.)).min_w_0()),
            );
        }
        if !row.meta.is_empty() && !done {
            meta = meta.child(text(&row.meta, 13., pal::WARN).font_weight(FontWeight::MEDIUM));
        }
        let edit = edit.clone();
        let content = v_flex()
            .id(eid(format!("task-edit-{path}")))
            .w_full()
            .min_w_0()
            .gap(px(4.))
            .child(heading)
            .when(!row.caption.is_empty(), |d| d.child(meta))
            .when(!self.busy, |d| {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .role(accesskit::Role::Link)
                    .aria_label(s(&format!(
                        "{} · {} · {}{}",
                        edit.label,
                        row.name(),
                        row.caption,
                        if row.meta.is_empty(){String::new()}else{format!(" · {}",row.meta)}
                    )))
                    .focus_visible(|d| d.bg(c(pal::ACCENT_BG)))
                    .hover(|d| d.underline())
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.run(edit.clone(), HashMap::new(), false, win, cx)
                    }))
            });
        let mut body = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(7.))
            .pt(px(4.))
            .child(content);
        if !alerts.is_empty() {
            body = body.child(
                h_flex().flex_wrap().gap(px(8.)).children(
                    alerts
                        .iter()
                        .enumerate()
                        .map(|(i, a)| self.button(a, format!("{path}.alert{i}"), true, cx)),
                ),
            )
        }
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_none()
                .items_start()
                .gap(px(8.))
                .pt(px(8.))
                .pb(px(12.))
                .border_b_1()
                .border_color(c(pal::BORDER))
                .child(check)
                .child(body)
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Caption, caption, group, task, tasks as screen};
    use crate::dsl::{Action, Component};
    #[test]
    fn unassigned_tasks_have_no_project_tint() {
        assert_eq!(super::project_color("Без проекта", "blue", &[]), None);
        assert_eq!(super::project_color("", "blue", &[]), None);
        assert_eq!(super::task_date("2026-02-29"), "2026-02-29");
        assert_eq!(super::task_date("2028-02-29"), "29 фев 2028");
    }

    #[test]
    fn task_list_compact_signal() {
        let local = |s| super::compact_signal(s, "Europe/Samara", 2026);
        assert_eq!(
            local("Уведомление · 30.12.2026 16:00:00 Europe/Samara"),
            "30 дек · 16:00"
        );
        assert_eq!(
            local("Уведомление · 30.12.2026 16:00:09 Europe/Moscow"),
            "30 дек · 16:00:09 Europe/Moscow"
        );
        assert_eq!(
            local("Будильник · повтор · 01.01.2027 08:04:00 Europe/Samara · ещё 2"),
            "Будильник · повтор · 1 янв 2027 · 08:04 · ещё 2"
        );
        assert_eq!(
            local("Уведомление · за 5 мин до встречи · 01.01.2026 08:00:01 Europe/Samara"),
            "за 5 мин до встречи · 1 янв · 08:00:01"
        );
        assert_eq!(local("Уведомление · нет даты"), "Уведомление · нет даты");
    }
    #[test]
    fn task_list_only() {
        for s in [
            "tasks:personal",
            "tasks:personal@ID",
            "tasks:personal~working@ID",
            "tasks:personal~done",
        ] {
            assert!(screen(s))
        }
        for s in [
            "tasks:personal~wiki",
            "tasks:personal~edit:ABC",
            "tasks:personal~hub:board",
            "tasks:personal~today",
            "tasks",
        ] {
            assert!(!screen(s))
        }
    }
    #[test]
    fn task_list_permissions_and_actions() {
        let mut row = Component {
            kind: "row".into(),
            subtitle: "Проверить".into(),
            actions: vec![Action {
                action: "$goto".into(),
                target: "tasks:personal~edit:ABC".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(task(&row).is_none());
        row.actions.push(Action {
            action: "personal_finish".into(),
            target: "ABC~7".into(),
            ..Default::default()
        });
        assert_eq!(task(&row).unwrap().toggle.target, "ABC~7");
        row.actions[1].action = "personal_reopen".into();
        for action in ["personal_signal_stop", "personal_signal_later"] {
            row.actions.push(Action {
                action: action.into(),
                target: "91".into(),
                ..Default::default()
            })
        }
        assert_eq!(task(&row).unwrap().alerts.len(), 2);
        let mut section = Component {
            kind: "section".into(),
            children: vec![row],
            ..Default::default()
        };
        assert!(group("tasks:personal", &section));
        section.children[0].actions.push(Action::default());
        assert!(!group("tasks:personal", &section));
    }
    #[test]
    fn task_list_keeps_signal_timezone_and_project() {
        assert_eq!(
            caption(
                "Сёма · Команда · В работе · 31 декабря · Будильник · повтор · 31.12.2026 10:00:20 UTC · ещё 1"
            ),
            Caption {
                project: "Сёма · Команда",
                state: "В работе",
                due: "31 декабря",
                alarm: "Будильник · повтор · 31.12.2026 10:00:20 UTC · ещё 1"
            }
        );
        assert_eq!(
            caption("К выполнению · Уведомление · 12:00:00 UTC").alarm,
            "Уведомление · 12:00:00 UTC"
        );
        assert_eq!(caption("Готово").state, "Готово");
        assert_eq!(caption("В работе · Отменено").project, "В работе");
        assert_eq!(caption("Другой статус").state, "Другой статус");
    }
}
