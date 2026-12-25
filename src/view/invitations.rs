use super::*;
pub(super) mod delivery;
pub(super) mod timeline;

fn visible(agenda: &dsl::Component, answered: bool) -> Vec<(&dsl::Component, &dsl::Component)> {
    let mut ids = HashSet::new();
    agenda
        .children
        .iter()
        .filter(|d| !answered || d.style != "invitation-day")
        .flat_map(|d| d.children.iter().map(move |e| (d, e)))
        .filter(|(_, e)| {
            e.style == "invitation"
                && (e.tint != "NoResponseReceived") == answered
                && delivery::target(e)
                    .is_some_and(|id| !id.is_empty() && ids.insert((e.role.as_str(), id)))
        })
        .collect()
}

pub(super) fn conflict<'a>(day: &'a dsl::Component, row: &dsl::Component) -> Option<&'a str> {
    let span = |e: &dsl::Component| {
        e.text
            .split_once('–')
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
    };
    day.children
        .iter()
        .find(|other| {
            if other.id == row.id || other.tint == "Decline" {
                return false;
            }
            match (span(row), span(other)) {
                (Some((a, b)), Some((c, d))) => a < d && c < b,
                _ => true,
            }
        })
        .map(|e| e.title.as_str())
}

impl Desk {
    fn start_proposal(
        &mut self,
        e: &dsl::Component,
        day: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::{date_picker::DatePickerEvent, input::InputEvent};
        let Some((from, to)) = e.text.split_once('–') else {
            return;
        };
        self.pending = None;
        self.proposed_invitation = Some(e.id.clone());
        self.dates.remove("proposal/date");
        self.init_date("proposal/date".into(), day, w, cx);
        let date = self.dates["proposal/date"].clone();
        cx.subscribe(&date, |_, _, _: &DatePickerEvent, cx| cx.notify())
            .detach();
        for (key, t) in [("proposal/from", from), ("proposal/end", to)] {
            let field = cx.new(|cx| InputState::new(w, cx).default_value(t.to_owned()));
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            self.inputs.insert(key.into(), field);
        }
        self.values
            .entry("proposal/answer".into())
            .or_insert_with(|| "Tentative".into());
        cx.notify();
    }
    fn proposal_form(
        &self,
        agenda: &dsl::Component,
        e: &dsl::Component,
        target: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = self.dates["proposal/date"]
            .read(cx)
            .date()
            .start()
            .map(|d| d.to_string())
            .unwrap_or_default();
        let clock = |k: &str| {
            self.inputs
                .get(k)
                .map(|v| v.read(cx).value().trim().to_owned())
                .unwrap_or_default()
        };
        let (start, end) = (clock("proposal/from"), clock("proposal/end"));
        let span = format!("{start}–{end}");
        let time_ok = |s: &str| s.len() == 5 && s.parse::<jiff::civil::Time>().is_ok();
        let valid = !date.is_empty() && time_ok(&start) && time_ok(&end) && start < end;
        let old = agenda.children.iter().any(|d| {
            d.id == date
                && d.children
                    .iter()
                    .any(|item| item.id == e.id && item.text == span)
        });
        let now = jiff::ZonedDateTime::now();
        let past = valid && format!("{date}T{start}") <= now.strftime("%Y-%m-%dT%H:%M").to_string();
        let mut form = v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                text("Предложить другое время", 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                gpui_kit::component::date_picker::DatePicker::new(&self.dates["proposal/date"])
                    .cleanable(false),
            );
        let mut times = h_flex().w_full().gap(px(8.));
        for (label, k) in [("Начало", "proposal/from"), ("Конец", "proposal/end")] {
            times = times.child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(3.))
                    .child(text(label, 11., pal::MUTED))
                    .child(self.time_control(k, label, cx)),
            );
        }
        form = form.child(times);
        if valid
            && let Some(day) = agenda
                .children
                .iter()
                .find(|d| d.children.iter().any(|r| r.id == e.id))
            && let Some((track, _)) =
                self.timeline(agenda, day, e, target, true, Some((&date, &span)), cx)
        {
            form = form.child(track);
        }
        if !valid || old || past {
            let note = if !valid {
                "Проверьте дату и время"
            } else if old {
                "Выберите другое время"
            } else {
                "Выберите время в будущем"
            };
            form = form.child(text(note, 12., pal::MUTED));
        }
        form.child(self.proposal_actions(
            e,
            target,
            date,
            start,
            end,
            valid && !old && !past,
            true,
            cx,
        ))
        .into_any_element()
    }
    fn proposal_actions(
        &self,
        e: &dsl::Component,
        target: &str,
        date: String,
        start: String,
        end: String,
        valid: bool,
        manual: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let span = format!("{start}–{end}");
        let form = v_flex().w_full().gap(px(5.));
        let decline = self
            .values
            .get("proposal/answer")
            .is_some_and(|s| s == "Decline");
        let mut options = h_flex().gap(px(3.)).w_full();
        for (op, label) in [("Tentative", "Возможно приду"), ("Decline", "Не приду")]
        {
            options = options.child(
                Button::new(op)
                    .small()
                    .outline()
                    .flex_1()
                    .px(px(2.))
                    .selected((op == "Decline") == decline)
                    .child(text(label, 11., pal::TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.values.insert("proposal/answer".into(), op.into());
                        cx.notify()
                    })),
            );
        }
        let params = HashMap::from([
            ("version".to_owned(), e.id.clone()),
            (
                "answer".into(),
                if decline { "Decline" } else { "Tentative" }.into(),
            ),
            ("delivery".into(), "send".into()),
            ("scope".into(), "single".into()),
            ("confirmed".into(), "true".into()),
            ("start".into(), format!("{date}T{start}")),
            ("end".into(), format!("{date}T{end}")),
        ]);
        let action = dsl::Action {
            action: "desk_invitation_reply".into(),
            target: target.into(),
            label: "Предложить".into(),
            confirm: format!(
                "{} «{}» и предложить {} в {}? Организатор получит один ответ.",
                if decline {
                    "Отклонить"
                } else {
                    "Отметить под вопросом"
                },
                e.title,
                calendar_sync::when(&date),
                span
            ),
            style: "primary".into(),
            confirm_ok: "Отправить предложение".into(),
            ..Default::default()
        };
        form.child(text("Если встречу не перенесут", 12., pal::MUTED))
            .child(options)
            .child(
                Button::new("submit-time")
                    .primary()
                    .small()
                    .label(format!("Предложить {span}"))
                    .disabled(self.busy || !valid)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run(action.clone(), params.clone(), false, w, cx)
                    })),
            )
            .when(manual, |d| {
                d.child(
                    Button::new("cancel-time")
                        .small()
                        .ghost()
                        .label("Отмена")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.proposed_invitation = None;
                            this.schedule_state.shift = None;
                            this.values.remove("proposal/answer");
                            cx.notify()
                        })),
                )
            })
            .into_any_element()
    }
    pub(super) fn invitation_switch(
        &self,
        agenda: &dsl::Component,
        notices: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pending = visible(agenda, false)
            .iter()
            .filter(|(_, e)| !self.replies.contains(e))
            .count()
            + notices;
        let mut group = h_flex()
            .gap(px(2.))
            .p(px(3.))
            .rounded_full()
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER));
        for (inbox, label, icon) in [
            (false, "Календарь", "icons/calendar-days.svg"),
            (
                true,
                "Новые приглашения за выбранный период",
                "icons/inbox.svg",
            ),
        ] {
            let on = self.invitation_tab.is_some() == inbox;
            group = group.child(
                Button::new(if inbox {
                    "show-invitations"
                } else {
                    "show-calendars"
                })
                .ghost()
                .rounded_full()
                .h(px(28.))
                .min_w(px(42.))
                .px(px(9.))
                .tooltip(label)
                .accessibility_label(label)
                .when(on, |b| b.bg(c(pal::SURFACE)))
                .child(Icon::default().path(icon).size(px(17.)))
                .when(inbox && pending > 0, |b| {
                    b.child(
                        text(&pending.to_string(), 13., pal::TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.invitation_tab.is_some() != inbox
                        || (inbox && this.invitation_tab == Some(true))
                    {
                        this.invitation_tab = inbox.then_some(false);
                        if inbox {
                            this.focus_invitation(false, cx);
                        } else {
                            this.schedule_state.clear_choice();
                        }
                    }
                    if inbox && let Some(old) = &this.calendar_menu {
                        this.navigate(old.screen.clone(), cx)
                    }
                    cx.notify()
                })),
            );
        }
        h_flex()
            .w_full()
            .justify_end()
            .flex_none()
            .pt(px(10.))
            .px(px(12.))
            .child(group)
            .into_any_element()
    }
    pub(super) fn reply_controls(
        &self,
        day: &dsl::Component,
        e: &dsl::Component,
        id: &str,
        in_card: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let local = e.dot == "local";
        let mut card = v_flex().w_full().gap(px(6.));
        for series in [false, true] {
            if series && (local || e.layout != "occurrence") {
                continue;
            }
            if e.subtitle == "series" {
                card = card.child(text(
                    if series {
                        "Вся серия"
                    } else {
                        "Эта встреча"
                    },
                    11.,
                    pal::MUTED,
                ));
            }
            let mut actions = h_flex().w_full().gap(px(3.));
            for (answer, title, personal) in [
                ("Accept", "Принять", "Пойду"),
                ("Tentative", "Возможно", "Возможно"),
                ("Decline", "Отклонить", "Не пойду"),
            ] {
                if !in_card && answer == e.tint {
                    continue;
                }
                let label = if in_card {
                    match answer {
                        "Accept" => "Приду",
                        "Decline" => "Не приду",
                        _ => "Возможно",
                    }
                } else if local {
                    personal
                } else {
                    title
                };
                let selected = in_card && e.tint == answer;
                let primary = answer == "Accept" && !local && !in_card;
                let mut a = dsl::Action {
                    action: "desk_invitation_reply".into(),
                    target: id.into(),
                    label: label.into(),
                    ..Default::default()
                };
                if !local && (series || answer == "Decline") {
                    a.confirm = format!(
                        "{} «{}»{}? Организатор получит ответ.",
                        title,
                        e.title,
                        if series {
                            " для всей серии".to_owned()
                        } else {
                            format!(" · {} {}", calendar_sync::when(&day.id), e.text)
                        }
                    );
                    a.confirm_ok = "Отправить ответ".into();
                }
                let params = HashMap::from([
                    ("version".to_owned(), e.id.clone()),
                    ("answer".into(), answer.into()),
                    (
                        "delivery".into(),
                        if local { "local" } else { "send" }.into(),
                    ),
                    (
                        "scope".into(),
                        if series { "series" } else { "single" }.into(),
                    ),
                    ("confirmed".into(), "true".into()),
                ]);
                actions = actions.child(
                    h_flex()
                        .id(eid(format!("inv-{in_card}-{}-{answer}-{series}", e.id)))
                        .flex_1()
                        .min_w(px(0.))
                        .justify_center()
                        .items_center()
                        .h(px(31.))
                        .border_1()
                        .border_color(c(pal::BORDER))
                        .rounded(px(6.))
                        .bg(if primary {
                            appearance::solid(pal::ACCENT)
                        } else {
                            c(pal::CARD)
                        })
                        .child(
                            text(label, 11.5, if selected { pal::ACCENT } else { pal::TEXT })
                                .when(primary, |d| d.text_color(rgb(0xffffff)))
                                .whitespace_nowrap(),
                        )
                        .when(selected, |d| {
                            d.bg(c(pal::ACCENT_BG)).border_color(c(pal::ACCENT))
                        })
                        .when(self.busy, |d| d.opacity(0.55))
                        .when(!self.busy && !selected, |d| {
                            d.cursor_pointer().hover(|d| d.opacity(0.82))
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if !this.busy && !selected {
                                this.run(a.clone(), params.clone(), false, w, cx)
                            }
                        })),
                );
            }
            card = card.child(actions);
        }
        card.into_any_element()
    }

    pub(super) fn card_proposal(
        &self,
        agenda: &dsl::Component,
        day: &dsl::Component,
        e: &dsl::Component,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, bool)> {
        if e.dot == "local" {
            return None;
        }
        if self.proposed_invitation.as_ref() == Some(&e.id)
            && self.dates.contains_key("proposal/date")
        {
            return Some((self.proposal_form(agenda, e, id, cx), true));
        }
        let (bar, moved) = self.timeline(agenda, day, e, id, true, None, cx)?;
        let (mut event, mut date) = (e.clone(), day.id.clone());
        if moved && let Some(shift) = &self.schedule_state.shift {
            (date, event.text) = shift.fields();
        }
        Some((
            v_flex()
                .gap(px(5.))
                .child(bar)
                .child(
                    Button::new("card-manual")
                        .small()
                        .ghost()
                        .label("Указать время вручную")
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |d, _, w, cx| d.start_proposal(&event, &date, w, cx)),
                        ),
                )
                .into_any_element(),
            moved,
        ))
    }

    pub(super) fn invitation_inbox(
        &self,
        agenda: &dsl::Component,
        answered: bool,
        notices: &[&dsl::Component],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let receipts = self.replies.confirmations(agenda, &self.hidden_calendars);
        let rows_for = |tab| {
            let mut rows = visible(agenda, tab);
            rows.retain(|(_, e)| !self.replies.contains(e));
            rows
        };
        let new = rows_for(false);
        let done = rows_for(true);
        let counts = [new.len() + notices.len(), done.len() + receipts.len()];
        let mut rows = if answered { done } else { new };
        let receipts = if answered { receipts } else { Vec::new() };
        let mut tabs = h_flex()
            .w_full()
            .p(px(2.))
            .rounded_full()
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::CARD));
        for (tab, label) in [(false, "Новые"), (true, "С ответом")] {
            tabs = tabs.child(
                Button::new(label)
                    .small()
                    .ghost()
                    .flex_1()
                    .rounded_full()
                    .label(format!("{label}  {}", counts[tab as usize]))
                    .when(tab == answered, |b| b.bg(c(pal::SURFACE)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.invitation_tab == Some(tab) {
                            return;
                        }
                        this.invitation_tab = Some(tab);
                        this.focus_invitation(tab, cx);
                        cx.notify()
                    })),
            );
        }
        let active = rows
            .iter()
            .position(|(_, e)| self.schedule_state.selected(e));
        if let Some(i) = active.filter(|i| *i > 0) {
            let selected = rows.remove(i);
            rows.insert(0, selected);
        }
        let mut panel = v_flex()
            .w_full()
            .gap(px(10.))
            .child(text("Приглашения", 17., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(tabs);
        if !answered {
            for event in notices {
                let Some(action) = event.actions.first().cloned() else {
                    continue;
                };
                let version = event.id.clone();
                panel = panel.child(
                    v_flex()
                        .gap(px(5.))
                        .w_full()
                        .pl(px(8.))
                        .border_l_2()
                        .border_color(c(pal::WARN))
                        .child(text("Встреча отменена", 11., pal::WARN))
                        .child(
                            text(&event.title, 13., pal::TEXT)
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_clamp(3),
                        )
                        .child(text(&event.text, 11., pal::TEXT))
                        .when(!event.detail.is_empty(), |d| {
                            d.child(text(&event.detail, 12., pal::MUTED).line_clamp(2))
                        })
                        .child(
                            Button::new(eid(format!("dismiss-{}", event.id)))
                                .small()
                                .outline()
                                .label("Скрыть")
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.run(
                                        action.clone(),
                                        HashMap::from([("version".to_owned(), version.clone())]),
                                        false,
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                );
            }
        }
        if rows.is_empty() && receipts.is_empty() && (answered || notices.is_empty()) {
            panel = panel.child(text(
                if answered {
                    "За этот период ответов нет"
                } else {
                    "Новых приглашений нет"
                },
                12.,
                pal::MUTED,
            ));
        }
        for (index, (day, e)) in rows.into_iter().enumerate() {
            let expanded = index == 0 && (!answered || active.is_some());
            let Some(id) = e
                .actions
                .first()
                .and_then(|a| a.target.strip_prefix("calendar:event~"))
            else {
                continue;
            };
            let local = e.dot == "local";
            let date = day.id.clone();
            let item = e.clone();
            let sender = if e.detail.is_empty() {
                "Организатор не указан"
            } else {
                &e.detail
            };
            let mut card = v_flex()
                .w_full()
                .p(px(12.))
                .gap(px(7.))
                .rounded(px(13.))
                .border_1()
                .border_color(c(pal::BORDER))
                .when(expanded, |d| d.bg(c(pal::CARD)))
                .child(
                    v_flex()
                        .id(eid(format!("invite-{}", e.id)))
                        .cursor_pointer()
                        .child(
                            text(&e.title, if expanded { 16. } else { 13. }, pal::TEXT)
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_clamp(3),
                        )
                        .when(expanded, |d| {
                            d.child(text(sender, 12., pal::MUTED).line_clamp(2))
                        })
                        .when(
                            !expanded
                                || local
                                || self.schedule_state.proposal_issue(e).is_some()
                                || !e.text.contains('–')
                                || e.text.ends_with("24:00"),
                            |d| {
                                d.child(text(
                                    &format!("{} · {}", calendar_sync::when(&date), e.text),
                                    11.,
                                    pal::TEXT,
                                ))
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_meeting(item.clone(), date.clone(), cx)
                        })),
                );
            let issue = self.schedule_state.proposal_issue(e);
            let editable =
                !local && issue.is_none() && e.text.contains('–') && !e.text.ends_with("24:00");
            let mut moved = false;
            if expanded
                && editable
                && self.proposed_invitation.as_ref() != Some(&e.id)
                && let Some((bar, changed)) = self.timeline(agenda, day, e, id, false, None, cx)
            {
                card = card.child(bar);
                moved = changed;
            } else if let Some(other) = conflict(day, e) {
                card = card.child(
                    text(&format!("Пересекается с «{other}»"), 11., pal::ALERT).line_clamp(3),
                );
            } else if !answered {
                card = card.child(text("Время свободно", 11., pal::MUTED));
            }
            if local {
                card = card.child(text(
                    "Только для вас. Организатор не получит ответ.",
                    11.,
                    pal::MUTED,
                ));
            }
            if answered {
                card = card.child(text(
                    match e.tint.as_str() {
                        "Accept" => "Принято",
                        "Tentative" => "Возможно",
                        "Decline" => "Отклонено",
                        _ => "С ответом",
                    },
                    12.,
                    pal::ACCENT,
                ));
            }
            if expanded && answered {
                card = card.child(
                    Button::new("invite-done")
                        .small()
                        .outline()
                        .w_full()
                        .label("Готово")
                        .tooltip("Закрыть без изменения ответа")
                        .on_click(cx.listener(|d, _, _, cx| {
                            d.schedule_state.clear_choice();
                            d.proposed_invitation = None;
                            d.values.remove("proposal/answer");
                            cx.notify()
                        })),
                );
            }
            if expanded
                && !local
                && let Some(message) = issue
            {
                card = card.child(text(message, 12., pal::MUTED));
            }
            if !expanded {
                panel = panel.child(card);
                continue;
            }
            if editable
                && self.proposed_invitation.as_ref() == Some(&e.id)
                && self.dates.contains_key("proposal/date")
            {
                panel = panel.child(card.child(self.proposal_form(agenda, e, id, cx)));
                continue;
            }
            if !moved {
                card = card.child(self.reply_controls(day, e, id, false, cx));
            }
            if editable {
                let (mut event, mut date) = (e.clone(), day.id.clone());
                if moved && let Some(shift) = &self.schedule_state.shift {
                    (date, event.text) = shift.fields();
                }
                card = card.child(
                    Button::new(eid(format!("suggest-{}", e.id)))
                        .small()
                        .ghost()
                        .w_full()
                        .child(text(
                            if moved {
                                "Указать время вручную"
                            } else {
                                "Предложить другое время"
                            },
                            12.,
                            pal::ACCENT,
                        ))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.start_proposal(&event, &date, w, cx)
                        })),
                );
            }
            panel = panel.child(card);
        }
        panel.children(receipts).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{conflict, dsl, visible};
    #[test]
    fn inbox_splits_answers_deduplicates_days_and_checks_boundaries() {
        let mut a:dsl::Component=serde_json::from_str(r#"{"children":[{"children":[{"style":"invitation","tint":"NoResponseReceived","id":"a","actions":[{"target":"calendar:event~a"}],"text":"10:00–11:00"},{"style":"invitation","tint":"Accept","id":"b","actions":[{"target":"calendar:event~b"}],"text":"11:00–12:00","title":"Другой созвон"}]},{"children":[{"style":"invitation","tint":"NoResponseReceived","id":"a","actions":[{"target":"calendar:event~a"}]}]}]}"#).unwrap();
        assert_eq!(visible(&a, false).len(), 1);
        assert_eq!(visible(&a, true).len(), 1);
        let mut invalid = a.children[0].children[0].clone();
        invalid.actions.clear();
        invalid.id = "unavailable".into();
        a.children[1].children.push(invalid);
        a.children[1].children[0].id = "same-meeting".into();
        assert_eq!(visible(&a, false).len(), 1);
        let mut future = a.children[0].clone();
        future.style = "invitation-day".into();
        future.children[0].actions[0].target = "calendar:event~january".into();
        future.children[1].actions[0].target = "calendar:event~busy".into();
        a.children.push(future);
        assert_eq!(visible(&a, false).len(), 2);
        assert_eq!(visible(&a, true).len(), 1);
        let d = &mut a.children[0];
        assert_eq!(conflict(d, &d.children[0]), None);
        d.children[1].text = "10:30–11:00".into();
        assert_eq!(conflict(d, &d.children[0]), Some("Другой созвон"));
    }
}
