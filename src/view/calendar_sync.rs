//! A move is projected only while the matching write is pending.
//! Never send a second write on transport errors.
use super::*;
use gpui_kit::component::spinner::Spinner;
use jiff::civil::Date;

#[derive(Default)]
pub(super) struct CalendarState {
    pub(super) shift: Option<invitations::timeline::Draft>,
    pending: Option<Move>,
    choice: Option<Choice>,
    generation: u64,
    pub(super) year_day: Option<String>,
}
struct Choice {
    item: dsl::Component,
    day: String,
    details: Option<dsl::Document>,
    failed: bool,
    loading: bool,
}
struct Move {
    target: String,
    stamp: String,
    item: dsl::Component,
    day: String,
    span: String,
}
fn target(e: &dsl::Component) -> &str {
    e.actions.first().map_or("", |a| a.target.as_str())
}
pub(super) fn snapshot(doc: &dsl::Document) -> Option<&dsl::Component> {
    calendar::navigation(doc)?
        .children
        .iter()
        .find(|c| c.style == "calendar-agenda")
}
pub(super) fn when(day: &str) -> String {
    let Ok(d) = day.parse::<Date>() else {
        return day.to_string();
    };
    format!(
        "{}, {} {}",
        ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"][d.weekday().to_monday_one_offset() as usize - 1],
        d.day(),
        [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря"
        ][d.month() as usize - 1]
    )
}
impl CalendarState {
    pub(super) fn clear_choice(&mut self) {
        self.shift = None;
        self.choice = None;
        self.generation += 1;
    }
    pub(super) fn selected(&self, item: &dsl::Component) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|v| target(&v.item) == target(item))
    }
    pub(super) fn moving(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn has_details(&self) -> bool {
        self.choice.is_some()
    }
    pub(super) fn project(&self, agenda: &mut dsl::Component) {
        let Some(change) = self.pending.as_ref() else {
            return;
        };
        let mut matched = false;
        for day in &mut agenda.children {
            day.children.retain(|e| {
                let found = target(e) == change.target && e.id == change.stamp;
                matched |= found;
                !found
            });
        }
        if !matched || change.day < agenda.id || change.day >= agenda.meta {
            return;
        }
        let idx = agenda
            .children
            .binary_search_by(|d| d.id.cmp(&change.day))
            .unwrap_or_else(|i| {
                agenda.children.insert(
                    i,
                    dsl::Component {
                        id: change.day.clone(),
                        title: when(&change.day),
                        ..Default::default()
                    },
                );
                i
            });
        let mut item = change.item.clone();
        item.text = change.span.clone();
        item.level.clear();
        let events = &mut agenda.children[idx].children;
        let pos = events
            .iter()
            .position(|e| e.text.contains('–') && e.text > item.text)
            .unwrap_or(events.len());
        events.insert(pos, item);
    }
}
impl Desk {
    pub(super) fn save_move(
        &mut self,
        a: dsl::Action,
        params: HashMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self.schedule_state.moving() || self.busy {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(agenda) = self.doc.as_deref().and_then(snapshot) else {
            return;
        };
        let url = format!("calendar:event~{}", a.target);
        let Some(row) = agenda
            .children
            .iter()
            .flat_map(|d| d.children.iter())
            .find(|e| target(e) == url && params.get("version") == Some(&e.id))
        else {
            self.error = Some("Встреча уже изменилась. Выберите её ещё раз.".into());
            cx.notify();
            return;
        };
        let Some((day, start)) = params.get("start").and_then(|s| s.split_once('T')) else {
            return;
        };
        let Some((_, end)) = params.get("end").and_then(|s| s.split_once('T')) else {
            return;
        };
        self.schedule_state.pending = Some(Move {
            target: url,
            stamp: row.id.clone(),
            item: row.clone(),
            day: day.into(),
            span: format!("{start}–{end}"),
        });
        self.schedule_state.clear_choice();
        self.error = None;
        self.info = None;
        self.request_generation += 1;
        let req = ActionRequest {
            action: a.action,
            target: a.target,
            screen: self.screen.clone(),
            filter: self.filter.clone(),
            params,
        };
        let current = self.screen.clone();
        let generation = self.request_generation;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { client.action(&req) });
        cx.spawn(async move |weak, cx| {
            let res = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.schedule_state.pending = None;
                let here =
                    this.screen == current && !this.busy && this.request_generation == generation;
                this.etag = None;
                match res {
                    Ok(doc) if here => {
                        this.request_generation += 1;
                        this.sync_screen(doc, None, current, cx);
                        this.refresh_day(cx);
                    }
                    Ok(_) => {
                        if !this.busy
                            && this.doc.as_deref().and_then(calendar::navigation).is_some()
                        {
                            this.load(this.screen.clone(), cx);
                        }
                    }
                    Err(e) => {
                        this.error = Some(format!(
                            "Не удалось подтвердить перенос. Сверяем календарь. {e:#}"
                        ));
                        if here {
                            this.load(current, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn calendar_status(&self, nav: &dsl::Component) -> AnyElement {
        let text_status = if self.schedule_state.moving() {
            "Сохраняем встречу…"
        } else if self.busy {
            "Обновляем…"
        } else if nav.level == "loading" {
            "Синхронизация…"
        } else {
            ""
        };
        let active = !text_status.is_empty();
        let label = if active { text_status } else { &nav.subtitle };
        let mut block = h_flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .justify_end()
            .gap(px(5.))
            .overflow_hidden();
        if active {
            block = block.child(Spinner::new().small().color(c(pal::ACCENT)));
        }
        if !label.is_empty() {
            let hint = label.to_string();
            block = block.child(
                text(
                    label,
                    12.,
                    if nav.level == "error" && !active {
                        pal::ALERT
                    } else {
                        pal::MUTED
                    },
                )
                .truncate()
                .id("clock-status")
                .tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                }),
            );
        }
        block.into_any_element()
    }
    pub(super) fn select_meeting(
        &mut self,
        row: dsl::Component,
        day: String,
        cx: &mut Context<Self>,
    ) {
        let screen = target(&row).to_owned();
        if !screen.starts_with("calendar:event~") {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        self.more.remove("meeting-extras");
        self.proposed_invitation = None;
        self.values.remove("proposal/answer");
        self.schedule_state.clear_choice();
        let serial = self.schedule_state.generation;
        self.schedule_state.choice = Some(Choice {
            item: row,
            day,
            details: None,
            failed: false,
            loading: true,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            for step in 0..24 {
                if step > 0 {
                    cx.background_executor()
                        .timer(Duration::from_millis(if step < 4 { 400 } else { 1800 }))
                        .await;
                }
                if this
                    .read_with(cx, |d, _| d.schedule_state.generation != serial)
                    .unwrap_or(true)
                {
                    break;
                }
                let c = client.clone();
                let key = screen.clone();
                let res = cx
                    .background_executor()
                    .spawn(async move { c.screen(&key, "", None) })
                    .await;
                let again = this
                    .update(cx, |d, cx| {
                        if d.schedule_state.generation != serial {
                            return false;
                        }
                        let Some(choice) = d.schedule_state.choice.as_mut() else {
                            return false;
                        };
                        let waiting = match res {
                            Ok(Fetched::Changed(doc, _)) if doc.screen == screen => {
                                let more =
                                    doc.components.iter().any(|e| e.style == "meeting-loading");
                                choice.details = Some(doc);
                                more
                            }
                            _ => {
                                choice.failed = true;
                                false
                            }
                        };
                        choice.loading = waiting && step < 23;
                        if waiting && !choice.loading {
                            choice.failed = true
                        }
                        cx.notify();
                        choice.loading
                    })
                    .unwrap_or(false);
                if !again {
                    break;
                }
            }
        })
        .detach();
    }
    pub(super) fn meeting_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(choice) = self.schedule_state.choice.as_ref() else {
            return div().into_any_element();
        };
        let e = &choice.item;
        let mut col = v_flex()
            .w_full()
            .min_w(px(0.))
            .p(px(15.))
            .gap(px(10.))
            .child(
                h_flex().child(
                    Button::new("return-schedule")
                        .ghost()
                        .small()
                        .label("‹ К расписанию")
                        .on_click(cx.listener(|d, _, _, cx| {
                            d.schedule_state.clear_choice();
                            cx.notify()
                        })),
                ),
            )
            .child(text(&when(&choice.day), 13., pal::MUTED))
            .child(text(&e.title, 17., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(
                text(&e.text, 14., planner::colors(&e.role).2).font_weight(FontWeight::SEMIBOLD),
            );
        if let Some(day) = self
            .doc
            .as_deref()
            .and_then(snapshot)
            .and_then(|a| a.children.iter().find(|d| d.id == choice.day))
            && let Some(other) = invitations::conflict(day, e)
        {
            col = col.child(text(&format!("Пересекается с «{other}»"), 12., pal::ALERT));
        }
        if e.style == "invitation" {
            if !e.detail.is_empty() {
                col = col.child(text(&e.detail, 13., pal::MUTED));
            }
            if !self.sidebar_visible || self.invitation_tab != Some(e.tint != "NoResponseReceived")
            {
                col = col.child(
                    Button::new("side-show-reply")
                        .small()
                        .outline()
                        .label(if e.tint == "NoResponseReceived" {
                            "Ответить на приглашение"
                        } else {
                            "Изменить ответ"
                        })
                        .on_click(cx.listener(|d, _, _, cx| {
                            d.sidebar_visible = true;
                            d.invitation_tab = Some(
                                d.schedule_state
                                    .choice
                                    .as_ref()
                                    .is_some_and(|r| r.item.tint != "NoResponseReceived"),
                            );
                            cx.notify()
                        })),
                );
            }
        }
        if !e.caption.is_empty()
            && !e.caption.starts_with("https://")
            && !e.caption.starts_with("http://")
        {
            col = col.child(text(&e.caption, 13., pal::MUTED));
        }
        if choice.loading {
            col = col.child(
                h_flex()
                    .gap(px(6.))
                    .child(Spinner::new().small())
                    .child(text("Загружаем детали…", 12., pal::MUTED)),
            )
        }
        if let Some(doc) = choice.details.as_ref() {
            let mut materials = false;
            let mut extras = 0;
            let expanded = self.more.contains("meeting-extras");
            for (i, cpt) in doc.components.iter().enumerate() {
                if cpt.style == "mail-parts" {
                    col = col.child(self.mail_parts(cpt, cx));
                    continue;
                }
                if cpt.kind != "row" || cpt.style == "meeting-loading" {
                    continue;
                }
                if let Some(a) = cpt.actions.first().filter(|a| {
                    a.action == "$open"
                        && (a.target.starts_with("https://") || a.target.starts_with("http://"))
                }) {
                    let join = cpt.style == "meeting-join" || a.label == "Подключиться";
                    if cpt.style == "meeting-extra" {
                        if extras == 0 {
                            col = col.child(
                                Button::new("extras-links")
                                    .ghost()
                                    .small()
                                    .label(if expanded {
                                        "Скрыть дополнительные ссылки"
                                    } else {
                                        "Дополнительные ссылки"
                                    })
                                    .on_click(cx.listener(|d, _, _, cx| {
                                        if !d.more.remove("meeting-extras") {
                                            d.more.insert("meeting-extras".into());
                                        }
                                        cx.notify()
                                    })),
                            );
                        }
                        extras += 1;
                        if !expanded {
                            continue;
                        }
                    } else if !join && !materials {
                        materials = true;
                        col = col.child(
                            text("Материалы", 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                        );
                    }
                    let link = a.target.clone();
                    let copy = link.clone();
                    let heading = if cpt.title.is_empty() {
                        "Открыть ссылку"
                    } else {
                        &cpt.title
                    };
                    let mut group = v_flex().gap(px(4.)).min_w(px(0.)).w_full();
                    if join {
                        group = group.child(
                            Button::new(eid(format!("join-{i}")))
                                .primary()
                                .w_full()
                                .label("Подключиться")
                                .on_click(cx.listener(move |_, _, _, _| open_path(&link))),
                        );
                    } else {
                        group = group.child(
                            text(heading, 13., pal::ACCENT)
                                .id(eid(format!("material-{i}")))
                                .cursor_pointer()
                                .line_clamp(3)
                                .on_click(cx.listener(move |_, _, _, _| open_path(&link))),
                        );
                    }
                    let host = cpt.subtitle.split('/').next().unwrap_or("");
                    group = group.child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                text(host, 12., pal::MUTED)
                                    .flex_1()
                                    .min_w(px(0.))
                                    .line_clamp(2),
                            )
                            .child(
                                Button::new(eid(format!("copy-url-{i}")))
                                    .small()
                                    .ghost()
                                    .label("Копировать")
                                    .tooltip("Скопировать адрес ссылки")
                                    .on_click(cx.listener(move |d, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                        d.info = Some("Ссылка скопирована".into());
                                        cx.notify()
                                    })),
                            ),
                    );
                    if !join && cpt.title.is_empty() && cpt.subtitle != host {
                        group = group.child(text(&cpt.subtitle, 11., pal::MUTED).line_clamp(2));
                    }
                    col = col.child(group);
                    continue;
                }
                if !cpt.text.is_empty() {
                    if cpt.title == "Описание" {
                        col = col.child(
                            text("Описание", 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                        );
                    }
                    col = col.child(text(&cpt.text, 13., pal::TEXT));
                }
                if !cpt.caption.is_empty()
                    && cpt.title.is_empty()
                    && !(i == 1 && !cpt.subtitle.is_empty())
                {
                    if !cpt.subtitle.is_empty() {
                        col = col.child(text(&cpt.subtitle, 12., pal::TEXT));
                    }
                    col = col.child(text(&cpt.caption, 12., pal::MUTED));
                }
            }
        }
        if choice.failed {
            col = col.child(text("Не удалось получить все сведения.", 12., pal::ALERT));
        }
        let screen = target(e).to_owned();
        col = col.child(
            Button::new("meeting-more")
                .label("Открыть полностью")
                .on_click(cx.listener(move |d, _, _, cx| d.navigate(screen.clone(), cx))),
        );
        div()
            .id(eid(format!(
                "side-event-{}",
                self.schedule_state.generation
            )))
            .flex_none()
            .w(px(280.))
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .border_l_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::BG))
            .child(col)
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn pending_move_changes_visible_snapshot_only_and_ignores_stale_revision() {
        let row = dsl::Component {
            id: "v1".into(),
            text: "12:00–13:00".into(),
            actions: vec![dsl::Action {
                target: "calendar:event~A".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let day = dsl::Component {
            id: "2026-12-22".into(),
            children: vec![row.clone()],
            ..Default::default()
        };
        let original = dsl::Component {
            id: day.id.clone(),
            meta: "2026-12-29".into(),
            children: vec![day],
            ..Default::default()
        };
        let mut state = CalendarState {
            pending: Some(Move {
                target: target(&row).into(),
                stamp: row.id.clone(),
                day: "2026-12-23".into(),
                item: row,
                span: "15:00–16:00".into(),
            }),
            ..Default::default()
        };
        let mut shown = original.clone();
        state.project(&mut shown);
        assert!(shown.children[0].children.is_empty());
        assert_eq!(shown.children[1].children[0].text, "15:00–16:00");
        assert_eq!(original.children[0].children[0].text, "12:00–13:00");
        state.pending.as_mut().unwrap().stamp = "old".into();
        let mut stale = original.clone();
        state.project(&mut stale);
        assert_eq!(stale.children.len(), 1);
        state.pending = None;
        state.project(&mut stale);
        assert_eq!(stale.children[0].children[0].text, "12:00–13:00");
    }
}
