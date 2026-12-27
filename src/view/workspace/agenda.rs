use super::*;
use crate::api::{AgendaDay, AgendaKind};
use gpui_kit::component::{label::Label, live_region::LiveRegion};
use jiff::{Timestamp, civil::Date, tz::TimeZone};

mod day;
mod settings;

use day::{Day, Interval};
use settings::Draft;

type Source = (Space, Option<WeakEntity<Desk>>);

pub(super) struct Overview {
    current: String,
    sources: Vec<Source>,
    online: Vec<bool>,
    date: Date,
    zone: TimeZone,
    generation: u64,
    loading: bool,
    saving: bool,
    day: Option<Day>,
    settings_open: bool,
    draft: Option<Draft>,
    notice: Option<(String, bool)>,
    pub(super) back_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _poll: Task<()>,
}

impl Overview {
    pub fn new(current: String, sources: Vec<Source>, cx: &mut Context<Self>) -> Self {
        let zone = TimeZone::system();
        let zone = if zone.iana_name().is_some() {
            zone
        } else {
            TimeZone::UTC
        };
        let date = current_date(&zone);
        let subscriptions = sources
            .iter()
            .filter_map(|(_, desk)| desk.as_ref()?.upgrade())
            .map(|desk| cx.observe(&desk, |this, _, cx| this.connection_changed(cx)))
            .collect();
        let timer = cx.background_executor().clone();
        let poll = cx.spawn(async move |this, cx| {
            loop {
                timer.timer(Duration::from_secs(30)).await;
                let result = this.update(cx, |this, cx| {
                    if !this.loading && !this.saving {
                        this.load(false, cx);
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            current,
            sources,
            online: Vec::new(),
            date,
            zone,
            generation: 0,
            loading: false,
            saving: false,
            day: None,
            settings_open: false,
            draft: None,
            notice: None,
            back_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
            _poll: poll,
        };
        this.refresh(cx);
        this
    }

    fn client(desk: &Option<WeakEntity<Desk>>, cx: &App) -> Option<Client> {
        let desk = desk.as_ref()?.upgrade()?;
        let desk = desk.read(cx);
        if matches!(desk.phase, Phase::Ready) {
            desk.client.clone()
        } else {
            None
        }
    }

    fn connection_changed(&mut self, cx: &mut Context<Self>) {
        if !self.saving
            && self
                .sources
                .iter()
                .zip(&self.online)
                .any(|((_, desk), was_online)| Self::client(desk, cx).is_some() != *was_online)
        {
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(true, cx);
    }

    fn load(&mut self, clear: bool, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        let zone = self.zone.iana_name().unwrap_or("UTC").to_owned();
        let date = self.date;
        let mut online = Vec::new();
        let jobs = self
            .sources
            .iter()
            .map(|(space, desk)| {
                let client = Self::client(desk, cx);
                online.push(client.is_some());
                let zone = zone.clone();
                let request = client.map(|client| {
                    cx.background_executor()
                        .spawn(async move { client.agenda_day(date, &zone).ok() })
                });
                (space.clone(), request)
            })
            .collect::<Vec<_>>();
        self.online = online;
        if clear {
            self.day = None;
        }
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let mut replies = Vec::with_capacity(jobs.len());
            for (space, job) in jobs {
                let day = match job {
                    Some(job) => job.await,
                    None => None,
                };
                replies.push((space, day));
            }
            let _ = this.update(cx, |this, cx| this.received(generation, replies, cx));
        })
        .detach();
        cx.notify();
    }

    fn received(
        &mut self,
        generation: u64,
        replies: Vec<(Space, Option<AgendaDay>)>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        let current = replies
            .iter()
            .find(|(space, _)| space.id == self.current)
            .and_then(|(_, response)| response.as_ref());
        match self.draft.as_mut() {
            Some(draft) if draft.dirty() => draft.update(current),
            _ => self.draft = current.map(Draft::new),
        }
        self.day = Some(Day::collect(Interval::day(self.date, &self.zone), replies));
        self.loading = false;
        cx.notify();
    }

    fn select_day(&mut self, date: Option<Date>, cx: &mut Context<Self>) {
        if let Some(date) = date.filter(|date| *date != self.date) {
            self.date = date;
            self.refresh(cx);
        }
    }

    fn navigate(&self, cx: &mut Context<Self>) -> Div {
        let arrow = |id, icon, label| {
            Button::new(id)
                .outline()
                .icon(Icon::default().path(icon).size(px(16.)))
                .tooltip(label)
                .accessibility_label(label)
                .disabled(self.saving)
        };
        h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(4.))
                    .child(
                        arrow("overview-prev", "icons/chevron-left.svg", "Предыдущий день")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.select_day(this.date.yesterday().ok(), cx)
                            })),
                    )
                    .child(
                        Button::new("overview-today")
                            .outline()
                            .label("Сегодня")
                            .disabled(self.saving)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.select_day(Some(current_date(&this.zone)), cx)
                            })),
                    )
                    .child(
                        arrow("overview-next", "icons/chevron-right.svg", "Следующий день")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.select_day(this.date.tomorrow().ok(), cx)
                            })),
                    ),
            )
            .child(
                Button::new("overview-refresh")
                    .outline()
                    .label("Обновить")
                    .accessibility_label("Обновить общую повестку")
                    .disabled(self.loading || self.saving)
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(
                Button::new("overview-settings")
                    .outline()
                    .label("Настройки")
                    .accessibility_label(if self.settings_open {
                        "Скрыть настройки текущего пространства"
                    } else {
                        "Открыть настройки текущего пространства"
                    })
                    .selected(self.settings_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_open = !this.settings_open;
                        cx.notify();
                    })),
            )
    }

    fn rows(&self, narrow: bool) -> Div {
        let mut content = v_flex().min_w_0().flex_1().gap(px(12.));
        let Some(day) = &self.day else {
            return content.child(
                LiveRegion::new(
                    "overview-load",
                    if self.saving {
                        "Сохраняю настройки…"
                    } else {
                        "Проверяю пространства…"
                    },
                )
                .text_size(px(14.))
                .text_color(c(pal::MUTED)),
            );
        };
        if let Some(message) = day.coverage_warning() {
            content = content.child(
                LiveRegion::new("overview-coverage", message)
                    .text_size(px(13.))
                    .p(px(12.))
                    .bg(c(pal::WARN_BG))
                    .rounded(px(8.)),
            );
        }
        if let Some(free) = &day.free {
            let labels = free
                .iter()
                .map(|span| self.range(*span))
                .collect::<Vec<_>>();
            let message = if labels.is_empty() {
                "Свободных интервалов нет".to_owned()
            } else {
                format!("Свободно · {}", labels.join(" · "))
            };
            content = content.child(
                text(&message, 13., pal::TEXT)
                    .p(px(12.))
                    .bg(c(pal::OK_BG))
                    .rounded(px(8.)),
            );
        }
        if day.pending > 0 {
            content = content.child(text(
                &format!("Резервы ожидают обработки: {}", day.pending),
                13.,
                pal::MUTED,
            ));
        }
        if day.rows.is_empty() {
            return content.child(text(
                if day.full == day.total {
                    "На этот день записей нет"
                } else {
                    "Доступных записей на этот день нет"
                },
                14.,
                pal::MUTED,
            ));
        }
        let entries = day.rows.iter().enumerate().fold(
            v_flex()
                .w_full()
                .rounded(px(8.))
                .border_1()
                .border_color(c(pal::BORDER))
                .bg(c(pal::CARD)),
            |entries, (index, row)| {
                let kind = match (row.kind, row.all_day, row.start, row.span) {
                    (AgendaKind::Task, false, Some(at), _) => format!("Срок · {}", self.time(at)),
                    (AgendaKind::Task, _, _, _) => "Срок без времени".into(),
                    (AgendaKind::Event, true, _, _) => "Весь день".into(),
                    (AgendaKind::Event, _, _, Some(span)) => self.range(span),
                    (AgendaKind::Event, _, Some(at), _) => self.time(at),
                    _ => "Время неизвестно".into(),
                };
                let timing = text(&kind, 13., pal::MUTED).when(!narrow, |d| d.w(px(140.)));
                let space = h_flex()
                    .gap(px(6.))
                    .min_w_0()
                    .child(badge(&row.space.name, row.space.color, 22.))
                    .child(text(&row.space.name, 13., pal::TEXT).min_w_0())
                    .when(!narrow, |d| d.w(px(152.)));
                let title = text(&row.title, 14., pal::TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .flex_1()
                    .min_w_0();
                entries.child(
                    div()
                        .id(eid(format!("overview-entry-{index}")))
                        .flex()
                        .when(narrow, |d| d.flex_col())
                        .gap(px(10.))
                        .border_b_1()
                        .border_color(c(pal::SUBTLE))
                        .p(px(12.))
                        .child(timing)
                        .child(space)
                        .child(title),
                )
            },
        );
        content.child(entries)
    }

    fn time(&self, at: Timestamp) -> String {
        let zoned = at.to_zoned_datetime(self.zone.clone());
        if let Some(day) = Interval::day(self.date, &self.zone)
            && self.zone.to_offset(day.start) != self.zone.to_offset(day.end)
        {
            return zoned.strftime("%H:%M %:z").to_string();
        }
        zoned.strftime("%H:%M").to_string()
    }

    fn range(&self, span: Interval) -> String {
        let end = if Interval::day(self.date, &self.zone).is_some_and(|day| day.end == span.end) {
            "24:00".into()
        } else {
            self.time(span.end)
        };
        format!("{} — {end}", self.time(span.start))
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        let side_by_side = width >= px(1160.);
        let back = cx
            .try_global::<WorkspaceHandle>()
            .map(|handle| handle.0.clone());
        let header = h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        Button::new("overview-back")
                            .ghost()
                            .icon(Icon::default().path("icons/chevron-left.svg").size(px(16.)))
                            .tooltip("Вернуться в текущее пространство")
                            .accessibility_label("Вернуться в текущее пространство")
                            .track_focus(&self.back_focus)
                            .on_click(move |_, _, cx| {
                                if let Some(back) = &back {
                                    let _ = back
                                        .update(cx, |workspace, cx| workspace.close_overview(cx));
                                }
                            }),
                    )
                    .child(
                        text("Все пространства", 22., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(self.navigate(cx));
        let summary = self
            .day
            .as_ref()
            .map(|day| format!("Полные данные · {} из {}", day.full, day.total));
        let date = text(&date_label(self.date), 16., pal::TEXT).font_weight(FontWeight::SEMIBOLD);
        let zone = self.zone.iana_name().unwrap_or("UTC");
        let list = self.rows(width < px(680.));
        let columns = div()
            .flex()
            .gap(px(20.))
            .items_start()
            .when(!side_by_side, |d| d.flex_col())
            .child(list.w_full())
            .when(self.settings_open, |d| {
                d.child(
                    self.settings(cx)
                        .when(side_by_side, |panel| panel.w(px(394.))),
                )
            });
        div()
            .id("common-agenda")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(1550.))
                    .mx_auto()
                    .p(px(20.))
                    .gap(px(16.))
                    .child(header)
                    .child(
                        h_flex()
                            .gap(px(12.))
                            .flex_wrap()
                            .child(date)
                            .child(text(zone, 12., pal::MUTED))
                            .when_some(summary, |d, summary| {
                                d.child(text(&summary, 13., pal::MUTED))
                            }),
                    )
                    .when_some(self.notice.as_ref(), |d, (message, failed)| {
                        d.child(
                            LiveRegion::new("overview-save-status", s(message))
                                .text_size(px(13.))
                                .text_color(c(if *failed { pal::ALERT } else { pal::OK })),
                        )
                    })
                    .child(columns),
            )
    }
}

fn current_date(zone: &TimeZone) -> Date {
    Timestamp::now().to_zoned_datetime(zone.clone()).date()
}

fn date_label(date: Date) -> String {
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
    format!(
        "{} {} {}",
        date.day(),
        MONTHS[date.month() as usize - 1],
        date.year()
    )
}

#[track_caller]
fn text(value: &str, size: f32, color: u32) -> Div {
    div().child(
        Label::new(s(value))
            .text_size(px(size))
            .text_color(c(color)),
    )
}
