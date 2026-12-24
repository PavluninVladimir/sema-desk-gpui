//! Both layouts render the same selection, never a second request or a second answer.
use super::*;
pub(in crate::view) const PANEL_WIDTH: f32 = 288.;

fn heading(t: &str, size: f32) -> Div {
    text(t, size, pal::TEXT).font_weight(FontWeight::BOLD)
}
fn icon(path: &'static str) -> Icon {
    Icon::default().path(path).size(px(16.))
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|s| s.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}
fn response(t: &str) -> (&'static str, u32) {
    match t {
        "Organizer" => ("организатор", pal::MUTED),
        "Accept" => ("придёт", pal::OK),
        "Tentative" => ("возможно", pal::WARN),
        "Decline" => ("не придёт", pal::ALERT),
        "NoResponseReceived" => ("нет ответа", pal::MUTED),
        _ => ("нет данных", pal::MUTED),
    }
}
fn person(name: &str, status: &str, color: u32) -> Div {
    h_flex()
        .w_full()
        .items_center()
        .gap(px(9.))
        .child(
            h_flex()
                .flex_none()
                .size(px(28.))
                .rounded_full()
                .bg(c(pal::SURFACE))
                .items_center()
                .justify_center()
                .child(heading(&initials(name), 10.)),
        )
        .child(heading(name, 12.).min_w(px(0.)).flex_1().line_clamp(2))
        .child(text(status, 12., color).flex_none())
}
fn link(row: &dsl::Component) -> Option<&str> {
    row.actions
        .first()
        .filter(|a| {
            a.action == "$open"
                && (a.target.starts_with("https://") || a.target.starts_with("http://"))
        })
        .map(|a| a.target.as_str())
}
fn join(row: &dsl::Component) -> bool {
    row.style == "meeting-join"
        || row
            .actions
            .first()
            .is_some_and(|a| a.label == "Подключиться")
}
// HTML conversion can flatten a trailing block of links into the final
// sentence. Keep inline links intact and only fold an exact duplicate list.
fn description<'a>(body: &'a str, rows: &[dsl::Component]) -> &'a str {
    let mut tail = body.trim_end();
    let mut matched = 0;
    for r in rows
        .iter()
        .rev()
        .filter(|r| link(r).is_some() && !r.title.is_empty())
    {
        let Some(before) = tail.strip_suffix(&r.title) else {
            return body;
        };
        if !before.ends_with(char::is_whitespace) {
            return body;
        }
        tail = before.trim_end();
        matched += 1;
    }
    if matched >= 2 && tail.ends_with(['.', '!', '?', '…']) {
        tail
    } else {
        body
    }
}

fn host(row: &dsl::Component) -> &str {
    link(row)
        .and_then(|url| url.split_once("://"))
        .and_then(|(_, part)| part.split(['/', '?', '#']).next())
        .unwrap_or("")
}
impl Desk {
    fn card_copy(&self, i: usize, url: &str, cx: &mut Context<Self>) -> Button {
        let url = url.to_owned();
        Button::new(eid(format!("copy-url-{i}")))
            .outline()
            .icon(icon("icons/copy.svg"))
            .tooltip("Скопировать адрес ссылки")
            .accessibility_label("Скопировать адрес ссылки")
            .on_click(cx.listener(move |d, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                d.info = Some("Ссылка скопирована".into());
                cx.notify()
            }))
    }

    fn card_materials(
        &self,
        choice: &Choice,
        rows: &[dsl::Component],
        primary: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut col = v_flex().w_full().min_w(px(0.)).gap(px(11.));
        if choice.loading {
            col = col.child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(Spinner::new().small())
                    .child(text("Загружаем описание и ссылки…", 12., pal::MUTED)),
            );
            for fraction in [0.92, 0.68] {
                col = col.child(
                    div()
                        .h(px(9.))
                        .w(relative(fraction))
                        .rounded(px(5.))
                        .bg(c(pal::SURFACE)),
                );
            }
        }
        let mut failed = choice.failed;
        for r in rows {
            if r.style == "empty" || r.style == "meeting-error" {
                failed = true;
            }
            if r.kind == "row" && !r.text.is_empty() && link(r).is_none() {
                if r.title == "Описание" {
                    col = col.child(heading("О чём встреча", 14.));
                }
                let body = description(&r.text, rows);
                let body = body
                    .lines()
                    .map(str::trim_end)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                col = col.child(text(&body, 13., pal::TEXT));
            }
        }
        for r in rows {
            if r.style == "mail-parts" {
                col = col.child(self.mail_parts(r, cx));
            }
            if r.kind == "row"
                && r.title.is_empty()
                && !r.caption.is_empty()
                && r.style != "meeting-time"
                && r.style != "meeting-loading"
                && r.style != "meeting-error"
                && r.style != "meeting-proposal-unavailable"
                && link(r).is_none()
                && r.caption != choice.item.text
            {
                col = col.child(text(
                    &format!("{} {}", r.subtitle, r.caption),
                    12.,
                    pal::MUTED,
                ));
            }
        }
        let extra = rows
            .iter()
            .filter(|r| r.style == "meeting-extra" && link(r).is_some())
            .count();
        let mut titled = false;
        let mut materials = false;
        let expanded = self.more.contains("meeting-extras");
        for (i, r) in rows.iter().enumerate() {
            let Some(url) = link(r) else { continue };
            if Some(i) == primary {
                continue;
            }
            if r.style == "meeting-extra" {
                if !titled {
                    col = col.child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .pt(px(9.))
                            .border_t_1()
                            .border_color(c(pal::BORDER))
                            .child(text(
                                &format!("Из подписи письма: {extra}"),
                                12.,
                                pal::MUTED,
                            ))
                            .child(
                                Button::new("extras-links")
                                    .ghost()
                                    .small()
                                    .label(if expanded {
                                        "Скрыть"
                                    } else {
                                        "Показать"
                                    })
                                    .on_click(cx.listener(|d, _, _, cx| {
                                        if !d.more.remove("meeting-extras") {
                                            d.more.insert("meeting-extras".into());
                                        }
                                        cx.notify()
                                    })),
                            ),
                    );
                    titled = true;
                }
                if !expanded {
                    continue;
                }
            } else if !materials {
                materials = true;
                col = col.child(heading("Ссылки", 14.).mt(px(6.)));
            }
            let title = if r.title.is_empty() {
                if r.subtitle.is_empty() {
                    url
                } else {
                    &r.subtitle
                }
            } else {
                &r.title
            };
            let open = url.to_owned();
            col = col.child(
                h_flex()
                    .w_full()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        h_flex()
                            .id(eid(format!("material-{i}")))
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(9.))
                            .items_center()
                            .cursor_pointer()
                            .child(
                                h_flex()
                                    .size(px(30.))
                                    .flex_none()
                                    .rounded(px(8.))
                                    .justify_center()
                                    .items_center()
                                    .bg(c(pal::SURFACE))
                                    .child(icon("icons/globe.svg")),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .child(heading(title, 12.).line_clamp(3))
                                    .child(text(host(r), 12., pal::MUTED).truncate()),
                            )
                            .on_click(cx.listener(move |_, _, _, _| open_path(&open))),
                    )
                    .child(self.card_copy(i, url, cx).ghost().small()),
            );
        }
        if failed {
            let item = choice.item.clone();
            let day = choice.day.clone();
            let full = choice.full;
            col = col
                .child(text(
                    "Не удалось получить все сведения о встрече.",
                    12.,
                    pal::ALERT,
                ))
                .child(
                    Button::new("retry-meeting")
                        .small()
                        .outline()
                        .label("Повторить")
                        .on_click(cx.listener(move |d, _, _, cx| {
                            d.select_meeting(item.clone(), day.clone(), cx);
                            if let Some(ch) = d.schedule_state.choice.as_mut() {
                                ch.full = full;
                            }
                        })),
                );
        }
        col
    }

    fn card_response(&self, choice: &Choice, cx: &mut Context<Self>) -> Div {
        let full = choice.full;
        let e = &choice.item;
        let mut out = v_flex().w_full().gap(px(9.));
        let Some(agenda) = self.doc.as_deref().and_then(snapshot) else {
            return out;
        };
        let Some(day) = agenda.children.iter().find(|d| d.id == choice.day) else {
            return out;
        };
        let hit = invitations::conflict(day, e);
        let id = target(e).strip_prefix("calendar:event~").unwrap_or("");
        if e.style != "invitation" || id.is_empty() {
            if let Some(other) = hit {
                out = out.child(text(&format!("Пересекается с «{other}»"), 12., pal::ALERT));
            }
            return out;
        }
        if let Some(sent) = self.replies.delivery_status(e) {
            return out.child(heading(sent, 14.));
        }
        if !day
            .children
            .iter()
            .any(|r| r.id == e.id && target(r) == target(e) && r.style == "invitation")
        {
            return out.child(text(
                "Встреча изменилась. Выберите её заново.",
                12.,
                pal::WARN,
            ));
        }
        if full {
            out = out
                .p(px(16.))
                .rounded(px(13.))
                .border_1()
                .border_color(c(pal::BORDER))
                .bg(c(pal::CARD))
                .shadow_sm();
        }
        if !full && let Some(other) = hit {
            out = out
                .child(text(&format!("Пересекается с «{other}»"), 12., pal::ALERT).line_clamp(3));
        }
        let status = match e.tint.as_str() {
            "Accept" => "Вы придёте",
            "Tentative" => "Возможно, вы придёте",
            "Decline" => "Вы не придёте",
            _ => "Вы ещё не ответили",
        };
        out = out.child(
            heading(status, if full { 18. } else { 13. }).when(e.tint == "Accept", |d| {
                d.text_color(appearance::ink(pal::OK))
            }),
        );
        if full && !e.detail.is_empty() {
            out = out.child(text(&format!("Приглашает {}", e.detail), 12., pal::MUTED));
        }
        if e.dot == "local" {
            out = out.child(text(
                "Только для вас. Организатор не получит ответ.",
                12.,
                pal::MUTED,
            ));
        }
        let issue = self
            .schedule_state
            .proposal_issue(e)
            .filter(|_| e.dot != "local");
        let time = if full && issue.is_none() {
            self.card_proposal(agenda, day, e, id, cx)
        } else {
            None
        };
        if !time.as_ref().is_some_and(|(_, changed)| *changed) {
            out = out.child(self.reply_controls(day, e, id, true, cx));
        }
        if let Some(message) = issue {
            if full && let Some(other) = hit {
                out = out.child(text(&format!("Пересекается с «{other}»"), 12., pal::ALERT));
            }
            return out.child(text(message, 12., pal::MUTED));
        }
        if let Some((bar, _)) = time {
            out = out.child(
                div()
                    .mt(px(5.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(c(pal::BORDER))
                    .child(bar),
            );
        } else if full && let Some(other) = hit {
            out = out.child(text(&format!("Пересекается с «{other}»"), 12., pal::ALERT));
        } else if !full && e.dot != "local" && e.text.contains('–') && !e.text.ends_with("24:00")
        {
            out = out.child(
                Button::new("expand-proposal")
                    .ghost()
                    .small()
                    .label("Предложить другое время")
                    .on_click(cx.listener(|d, _, _, cx| d.expand_meeting(cx))),
            );
        }
        out
    }

    fn expand_meeting(&mut self, cx: &mut Context<Self>) {
        if let Some(choice) = self.schedule_state.choice.as_mut() {
            choice.full = true;
            cx.notify();
        }
    }

    pub(in crate::view) fn meeting_panel(&self, full: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(choice) = &self.schedule_state.choice else {
            return div().into_any_element();
        };
        let e = &choice.item;
        let rows = choice
            .details
            .as_ref()
            .map_or(&[][..], |doc| doc.components.as_slice());
        let primary = rows.iter().position(|r| join(r) && link(r).is_some());
        let mut top = h_flex().w_full().items_center().justify_between().child(
            Button::new("return-schedule")
                .ghost()
                .small()
                .label(if full {
                    "‹ Календарь"
                } else {
                    "‹ К расписанию"
                })
                .on_click(cx.listener(move |d, _, _, cx| {
                    if full && let Some(choice) = d.schedule_state.choice.as_mut() {
                        choice.full = false;
                    } else {
                        d.schedule_state.clear_choice();
                    }
                    cx.notify()
                })),
        );
        if !full {
            top = top.child(
                Button::new("meeting-more")
                    .ghost()
                    .small()
                    .icon(icon("icons/maximize-2.svg"))
                    .tooltip("Открыть полностью")
                    .accessibility_label("Открыть полностью")
                    .on_click(cx.listener(|d, _, _, cx| d.expand_meeting(cx))),
            );
        }
        let mut col = v_flex()
            .w_full()
            .min_w(px(0.))
            .gap(px(if full { 13. } else { 10. }))
            .px(px(if full { 28. } else { 15. }))
            .py(px(if full { 16. } else { 12. }))
            .child(top)
            .child(heading(&e.title, if full { 26. } else { 17. }));
        let date = if full {
            rows.iter()
                .find(|r| r.style == "meeting-time" && !r.subtitle.is_empty())
                .map(|r| r.subtitle.clone())
                .unwrap_or_else(|| when(&choice.day))
        } else {
            when(&choice.day)
        };
        let mut hero = if full {
            h_flex()
                .items_center()
                .px(px(20.))
                .py(px(15.))
                .mb(px(12.))
                .rounded(px(14.))
                .bg(c(pal::SURFACE))
                .child(
                    v_flex()
                        .flex_1()
                        .gap(px(3.))
                        .child(heading(&e.text, 27.).line_height(px(32.)))
                        .child(text(&date, 14., pal::TEXT)),
                )
        } else {
            v_flex().child(
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(5.))
                    .child(heading(&e.text, 14.))
                    .child(text(&date, 12., pal::MUTED)),
            )
        };
        if let Some(i) = primary {
            let url = link(&rows[i]).unwrap_or("");
            let open = url.to_owned();
            if full {
                hero = hero.child(
                    v_flex()
                        .min_w(px(0.))
                        .flex_1()
                        .child(heading("Видеовстреча", 14.))
                        .child(text(host(&rows[i]), 12., pal::MUTED).truncate()),
                );
            }
            hero = hero.child(
                h_flex()
                    .gap(px(7.))
                    .items_center()
                    .when(!full, |r| r.w_full().mt(px(12.)))
                    .child(
                        Button::new("meeting-join")
                            .primary()
                            .when(!full, |b| b.flex_1())
                            .label("Подключиться")
                            .on_click(cx.listener(move |_, _, _, _| open_path(&open))),
                    )
                    .child(self.card_copy(i, url, cx)),
            );
            if !full {
                hero = hero.child(text(host(&rows[i]), 12., pal::MUTED).mt(px(5.)).truncate());
            }
        }
        col = col.child(hero);
        if !e.caption.is_empty() && !primary.is_some_and(|i| e.caption == host(&rows[i])) {
            col = col.child(text(&e.caption, 13., pal::MUTED));
        }
        let mut details = self.card_materials(choice, rows, primary, cx);
        let mut right = self.card_response(choice, cx);
        let guests = rows
            .iter()
            .find(|r| r.style == "meeting-guests")
            .map_or(&[][..], |r| r.children.as_slice());
        let mut guests = std::borrow::Cow::Borrowed(guests);
        if full
            && let Some(answer) = self.replies.confirmed_answer(e)
            && let Some(me) = guests.to_mut().iter_mut().find(|g| g.role == "self")
        {
            me.tint = answer.to_owned();
        }
        if full && !guests.is_empty() {
            let confirmed = guests
                .iter()
                .filter(|r| matches!(r.tint.as_str(), "Accept" | "Organizer"))
                .count();
            let known = guests.iter().any(|r| {
                matches!(
                    r.tint.as_str(),
                    "Accept" | "Decline" | "Tentative" | "NoResponseReceived"
                )
            });
            right = right.child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .mt(px(12.))
                    .child(heading("Участники", 14.))
                    .child(text(
                        &if known {
                            format!("придут {confirmed} из {}", guests.len())
                        } else {
                            guests.len().to_string()
                        },
                        12.,
                        pal::MUTED,
                    )),
            );
            for me in [true, false] {
                for g in guests.iter().filter(|g| (g.role == "self") == me) {
                    let (status, color) = response(&g.tint);
                    let status = if me {
                        match g.tint.as_str() {
                            "Accept" => "приду",
                            "Decline" => "не приду",
                            _ => status,
                        }
                    } else {
                        status
                    };
                    right = right.child(person(if me { "Вы" } else { &g.title }, status, color));
                }
            }
        } else if let Some(name) = guests
            .iter()
            .find(|g| g.tint == "Organizer")
            .map(|g| g.title.as_str())
            .or_else(|| (!e.detail.is_empty()).then_some(&e.detail))
        {
            right = right.child(person(name, "организатор", pal::MUTED));
        }
        let screen = target(e).to_owned();
        if full {
            if let Some(doc) = &choice.details
                && !doc.subheading.is_empty()
            {
                let note = if e.style == "invitation" && e.dot != "local" {
                    let account = doc
                        .subheading
                        .split(" · ")
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let action = if self.schedule_state.proposal_issue(e).is_none()
                        && e.text.contains('–')
                        && !e.text.ends_with("24:00")
                    {
                        "Вы можете ответить и предложить время."
                    } else {
                        "Вы можете ответить на приглашение."
                    };
                    format!("{account}. Встречу меняет организатор. {action}")
                } else {
                    doc.subheading.clone()
                };
                details = details.child(text(&note, 12., pal::MUTED).mt(px(12.)));
            }
            if !e.role.starts_with("ews:") {
                details = details.child(
                    Button::new("event-actions")
                        .outline()
                        .small()
                        .label("Открыть событие")
                        .on_click(cx.listener(move |d, _, _, cx| d.navigate(screen.clone(), cx))),
                );
            }
            col = col.child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(32.))
                    .child(details.flex_1())
                    .child(right.w(px(374.)).flex_none()),
            );
        } else {
            col = col.child(right).child(details);
        }
        div()
            .id(eid(format!(
                "meeting-{}-{full}",
                self.schedule_state.generation
            )))
            .when(full, |d| d.flex_1().w_full().bg(c(pal::CARD)))
            .when(!full, |d| {
                d.flex_none()
                    .w(px(PANEL_WIDTH))
                    .h_full()
                    .border_l_1()
                    .border_color(c(pal::BORDER))
                    .bg(c(pal::BG))
            })
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(col)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn meeting_link_is_an_explicit_web_action() {
        let mut r = dsl::Component {
            style: "meeting-join".into(),
            actions: vec![dsl::Action {
                action: "$open".into(),
                target: "https://meet.example.org/join?token=private".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(join(&r));
        assert_eq!(host(&r), "meet.example.org");
        r.actions[0].target = "file:///tmp/test".into();
        assert!(link(&r).is_none());
        r.actions[0].target = "https://meet.example.org/".into();
        r.actions[0].action = "run".into();
        assert!(link(&r).is_none());
    }
    #[::core::prelude::v1::test]
    fn only_a_duplicate_link_list_is_folded() {
        let rows = ["Видеовстреча", "План"].map(|name| dsl::Component {
            title: name.into(),
            actions: vec![dsl::Action {
                action: "$open".into(),
                target: "https://meet.example.org".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(
            description("Документы. Видеовстреча План", &rows),
            "Документы."
        );
        for body in [
            "Посмотрите Видеовстреча План",
            "План на завтра.",
            "Сверим. План",
            "Документы. Видеовстреча План на завтра",
        ] {
            assert_eq!(description(body, &rows), body);
        }
    }
    #[::core::prelude::v1::test]
    fn unknown_responses_are_not_declines_or_pending() {
        assert_eq!(initials("Анна Соколова"), "АС");
        assert_ne!(response(""), response("NoResponseReceived"));
        assert_ne!(response("Unknown"), response("Decline"));
    }
    #[::core::prelude::v1::test]
    fn changing_selection_resets_both_views() {
        let mut state = CalendarState::default();
        state.choice = Some(Choice {
            full: true,
            grid_scroll: ScrollHandle::new(),
            viewport: Default::default(),
            item: Default::default(),
            day: String::new(),
            details: None,
            failed: false,
            loading: true,
        });
        let generation = state.generation;
        assert!(state.full_meeting());
        state.clear_choice();
        assert!(!state.has_details());
        assert!(!state.full_meeting());
        assert_ne!(generation, state.generation);
    }
}
