//! Панель дня не меняет документ письма, поисковую строку или позицию списка.
use super::*;
use jiff::{ToSpan, civil::Date};

pub(super) const WIDTH: f32 = 268.;
const MIN_LIST: f32 = 248.;
const MIN_READER: f32 = 320.;
const WEEKDAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const MONTHS: [&str; 12] = [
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
    "декабря",
];

pub(super) fn compact(w: Pixels) -> bool {
    w < px(rail::RAIL + rail::MENU + MIN_LIST + MIN_READER + WIDTH + 12.)
}

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}
fn shift(date: Date, days: i32) -> Date {
    date.checked_add(days.days()).unwrap_or(date)
}
fn monday(date: Date) -> Date {
    shift(date, 1 - i32::from(date.weekday().to_monday_one_offset()))
}

pub(super) struct Agenda {
    pub(super) open: bool,
    tasks: bool,
    day: Date,
    anchor: Option<Date>,
    generation: u64,
    busy: bool,
    error: bool,
    doc: Option<dsl::Document>,
    etag: Option<String>,
    next_poll: Option<std::time::Instant>,
    pub(super) origin: Option<String>,
}
impl Default for Agenda {
    fn default() -> Self {
        Self {
            open: false,
            tasks: false,
            day: today(),
            anchor: None,
            generation: 0,
            busy: false,
            error: false,
            doc: None,
            etag: None,
            next_poll: None,
            origin: None,
        }
    }
}
impl Agenda {
    pub(super) fn close(&mut self) {
        self.open = false;
        self.generation += 1;
        self.busy = false;
        self.doc = None;
        self.etag = None;
        self.next_poll = None;
    }
    fn snapshot(&self) -> Option<&dsl::Component> {
        self.doc
            .as_ref()?
            .components
            .iter()
            .find(|c| c.style == "calendar-agenda")
    }
    fn covers(&self, day: Date) -> bool {
        let id = day.to_string();
        self.snapshot().is_some_and(|c| c.id <= id && id < c.meta)
    }
    // Return true only if selecting the day needs new data. While the
    // initial snapshot is in flight, coalesce rapid clicks to the last date.
    fn select(&mut self, day: Date, tasks: bool) -> bool {
        if self.open && !tasks && !self.tasks && (self.busy || self.covers(day)) {
            self.day = day;
            return false;
        }
        self.close();
        self.open = true;
        self.tasks = tasks;
        self.day = day;
        self.anchor = Some(day);
        self.error = false;
        true
    }
    fn target(&self) -> String {
        if self.tasks {
            "tasks:personal".into()
        } else {
            format!("calendar:agenda~{}", self.anchor.unwrap_or(self.day))
        }
    }
}

impl Desk {
    fn show_day(&mut self, day: Date, tasks: bool, cx: &mut Context<Self>) {
        if self.agenda.select(day, tasks) {
            self.refresh_day(cx);
        }
        cx.notify();
    }
    pub(super) fn refresh_day(&mut self, cx: &mut Context<Self>) {
        if self.agenda.busy
            || self
                .agenda
                .next_poll
                .is_some_and(|t| std::time::Instant::now() < t)
            || !self.agenda.open
            || !self.doc.as_ref().is_some_and(|d| d.panel_kind == "mail")
        {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let requested = self.agenda.anchor.unwrap_or(self.agenda.day);
        let screen = self.agenda.target();
        let tag = self.agenda.etag.clone();
        let token = self.agenda.generation;
        self.agenda.busy = true;
        let result = cx
            .background_executor()
            .spawn(async move { client.screen(&screen, "", tag.as_deref()) });
        cx.spawn(async move |this, cx| {
            let res = result.await;
            let _ = this.update(cx, |this, cx| {
                let a = &mut this.agenda;
                if token != a.generation {
                    return;
                }
                a.busy = false;
                let failed = a.error;
                a.error = res.is_err();
                let unchanged = matches!(&res, Ok(Fetched::Same));
                match res {
                    Ok(Fetched::Changed(d, tag)) => {
                        a.doc = Some(d);
                        a.etag = tag;
                    }
                    Ok(Fetched::Same) if !failed && a.tasks => return,
                    _ => {}
                }
                if !a.tasks && !a.error {
                    if !a.covers(a.day) {
                        let day = a.day;
                        a.close();
                        if day != requested {
                            this.show_day(day, false, cx);
                            return;
                        }
                        a.open = true;
                        a.error = true;
                    } else if a
                        .doc
                        .as_ref()
                        .is_some_and(|d| !d.subheading.contains("Обновляем встречи"))
                    {
                        a.next_poll = Some(std::time::Instant::now() + Duration::from_secs(30));
                    }
                }
                if !unchanged || failed {
                    cx.notify()
                }
            });
        })
        .detach();
    }

    pub(super) fn agenda_button(&self, cx: &mut Context<Self>) -> Button {
        let hint = if self.agenda.open {
            "Скрыть календарь и задачи"
        } else {
            "Календарь и задачи"
        };
        Button::new("day-panel")
            .ghost()
            .icon(Icon::default().path("icons/panel-right.svg"))
            .tooltip(hint)
            .accessibility_label(hint)
            .selected(self.agenda.open)
            .on_click(cx.listener(|this, _, _, cx| {
                if this.agenda.open {
                    this.agenda.close();
                    cx.notify()
                } else {
                    this.show_day(this.agenda.day, this.agenda.tasks, cx)
                }
            }))
    }

    fn from_day(&mut self, target: String, cx: &mut Context<Self>) {
        self.agenda.origin = Some(self.screen.clone());
        self.load(target, cx);
    }
    pub(super) fn agenda_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let ag = &self.agenda;
        let date = ag.day;
        let tasks = ag.tasks;
        let mut tabs = h_flex().gap(px(4.)).items_center();
        for (i, label) in ["Календарь", "Задачи"].into_iter().enumerate() {
            let mode = i == 1;
            tabs = tabs.child(
                Button::new(eid(format!("day-tab-{i}")))
                    .small()
                    .ghost()
                    .selected(mode == tasks)
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_day(date, mode, cx))),
            );
        }
        let hint = if tasks {
            "Добавить задачу"
        } else {
            "Создать событие"
        };
        let target = if tasks {
            "tasks:personal~new".into()
        } else {
            format!("calendar:new~{date}")
        };
        tabs = tabs.child(div().flex_1()).child(
            Button::new("agenda-add")
                .small()
                .ghost()
                .icon(Icon::default().path("icons/plus.svg"))
                .tooltip(hint)
                .accessibility_label(hint)
                .on_click(cx.listener(move |this, _, _, cx| this.from_day(target.clone(), cx))),
        );
        let mut panel = v_flex()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .bg(c(pal::CARD))
            .border_l_1()
            .border_color(c(pal::BORDER))
            .child(div().p(px(12.)).child(tabs));
        if !tasks {
            let label = format!(
                "{} {} {}",
                date.day(),
                MONTHS[date.month() as usize - 1],
                date.year()
            );
            let mut month = h_flex().items_center().gap(px(2.)).px(px(10.)).child(
                text(&label, 13., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1(),
            );
            for (delta, icon, hint) in [
                (-7, "icons/chevron-left.svg", "Предыдущая неделя"),
                (0, "icons/calendar-days.svg", "Сегодня"),
                (7, "icons/chevron-right.svg", "Следующая неделя"),
            ] {
                month = month.child(
                    Button::new(eid(format!("week-{delta}")))
                        .ghost()
                        .small()
                        .icon(Icon::default().path(icon))
                        .tooltip(hint)
                        .accessibility_label(hint)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_day(
                                if delta == 0 {
                                    today()
                                } else {
                                    shift(date, delta)
                                },
                                false,
                                cx,
                            )
                        })),
                );
            }
            panel = panel.child(month);
            let mut week = h_flex().px(px(8.)).py(px(12.)).w_full();
            let start = monday(date);
            for (i, name) in WEEKDAYS.iter().enumerate() {
                let d = shift(start, i as i32);
                let label = format!("{} {}", name, d);
                let cell = Button::new(eid(format!("agenda-{d}")))
                    .small()
                    .ghost()
                    .label(s(&d.day().to_string()))
                    .selected(d == date)
                    .accessibility_label(s(&label))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_day(d, false, cx)));
                week = week.child(
                    v_flex()
                        .flex_1()
                        .items_center()
                        .gap(px(4.))
                        .child(text(
                            name,
                            11.,
                            if d == today() {
                                pal::ACCENT
                            } else {
                                pal::MUTED
                            },
                        ))
                        .child(cell),
                );
            }
            panel = panel.child(week);
        }
        let mut body = v_flex().px(px(12.)).py(px(10.)).gap(px(8.));
        if ag.error {
            body = body
                .child(text("Не удалось обновить данные.", 12., pal::ALERT))
                .child(
                    Button::new("agenda-retry")
                        .label("Повторить")
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.agenda.next_poll = None;
                            this.refresh_day(cx)
                        })),
                );
        }
        if let Some(doc) = ag.doc.as_ref().filter(|_| tasks || ag.covers(date)) {
            let date_id = date.to_string();
            let mut count = 0;
            let mut partial = false;
            if !tasks && let Some((_, status)) = doc.subheading.split_once(" · ") {
                partial = status.split(" · ").any(|s| !s.starts_with("Обновлено в "));
                body = body.child(text(status, 11., pal::MUTED));
            }
            for block in &doc.components {
                if tasks && block.kind != "section" || !tasks && block.style != "calendar-agenda" {
                    continue;
                }
                let rows = if tasks {
                    body = body
                        .child(text(&block.title, 12., pal::MUTED).font_weight(FontWeight::MEDIUM));
                    block.children.iter().collect::<Vec<_>>()
                } else {
                    block
                        .children
                        .iter()
                        .find(|day| day.id == date_id)
                        .into_iter()
                        .flat_map(|day| &day.children)
                        .collect()
                };
                for row in rows {
                    let title = if tasks { &row.subtitle } else { &row.title };
                    let meta = if tasks { &row.caption } else { &row.text };
                    let mut line = v_flex()
                        .id(eid(format!("agenda-row-{count}")))
                        .w_full()
                        .gap(px(4.))
                        .border_l_2()
                        .border_color(c(pal::ACCENT))
                        .bg(c(pal::ACCENT_BG))
                        .rounded(px(6.))
                        .p(px(9.))
                        .child(text(meta, 11., pal::MUTED))
                        .child(text(title, 13., pal::TEXT).font_weight(FontWeight::MEDIUM));
                    if let Some(a) = row.actions.iter().find(|a| a.action == "$goto") {
                        let target = a.target.clone();
                        line =
                            line.cursor_pointer()
                                .hover(|d| d.bg(c(pal::SURFACE)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.from_day(target.clone(), cx)
                                }));
                    }
                    body = body.child(line);
                    count += 1;
                }
            }
            if count == 0 && !partial && !ag.error {
                body = body.child(text(
                    if tasks {
                        "Нет открытых задач"
                    } else {
                        "На этот день встреч нет"
                    },
                    13.,
                    pal::MUTED,
                ));
            }
        } else if !ag.error {
            body = body.child(text("Загрузка…", 13., pal::MUTED));
        }
        panel
            .child(
                div()
                    .id(eid(format!("agenda-scroll-{tasks}-{date}")))
                    .flex_1()
                    .min_h(px(0.))
                    .border_t_1()
                    .border_color(c(pal::BORDER))
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Agenda, compact, monday, shift};
    use gpui_kit::px;
    #[test]
    fn changing_dates_uses_one_snapshot_even_across_months() {
        let mut a = Agenda::default();
        let d = "2026-12-24".parse().unwrap();
        assert!(a.select(d, false));
        a.busy = true;
        assert!(!a.select(shift(d, 4), false));
        a.busy = false;
        a.doc = Some(super::dsl::Document {
            components: vec![super::dsl::Component {
                style: "calendar-agenda".into(),
                id: "2026-06-01".into(),
                meta: "2027-06-01".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        a.etag = Some("same".into());
        let target = a.target();
        for day in [d, shift(d, 1), shift(d, 20), shift(d, -60), d] {
            assert!(!a.select(day, false));
            assert_eq!(a.target(), target);
            assert_eq!(a.etag.as_deref(), Some("same"));
            assert_eq!(a.day, day);
        }
        assert!(a.select("2027-06-01".parse().unwrap(), false));
        assert!(a.etag.is_none() && a.doc.is_none());
    }
    #[test]
    fn week_crosses_new_year() {
        let day = "2027-01-03".parse().unwrap();
        assert_eq!(monday(day).to_string(), "2026-12-28");
        assert_eq!(shift(day, 7).to_string(), "2027-01-10");
        assert!(compact(px(900.)));
        assert!(!compact(px(1280.)));
    }
    #[test]
    fn personal_only_and_invalidate_previous_response() {
        let mut ag = Agenda {
            tasks: true,
            open: true,
            ..Default::default()
        };
        assert_eq!(ag.target(), "tasks:personal");
        let token = ag.generation;
        ag.close();
        assert_ne!(token, ag.generation);
        assert!(!ag.open);
    }
}
