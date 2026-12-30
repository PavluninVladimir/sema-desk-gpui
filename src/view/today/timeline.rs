use super::*;
const HOUR: f32 = 53.;
fn minutes(row: &dsl::Component) -> Option<(i32, i32)> {
    let (a, b) = row.text.split_once('–')?;
    Some((calendar::minutes(a)?, calendar::minutes(b)?))
}
fn overlaps(a: &dsl::Component, b: &dsl::Component) -> bool {
    matches!((minutes(a),minutes(b)),(Some((aa,ab)),Some((ba,bb))) if aa<bb&&ba<ab)
}
fn clock(t: i32) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}
fn first_conflict(rows: &[dsl::Component]) -> Option<(&dsl::Component, &dsl::Component)> {
    rows.iter().filter(|a| a.role == "work").find_map(|a| {
        rows.iter()
            .find(|b| b.role == "mail" && overlaps(a, b))
            .map(|b| (a, b))
    })
}
fn blend(color: u32) -> Hsla {
    let base = appearance::color(pal::CARD);
    let channel = |n: u32| ((base >> n & 255) * 89 + (color >> n & 255) * 11) / 100;
    rgb((channel(16) << 16) | (channel(8) << 8) | channel(0)).into()
}
impl Desk {
    pub(super) fn day_hint(
        &self,
        agenda: &dsl::Component,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (a, b) = first_conflict(&agenda.children)?;
        let key = format!("{}{}{}{}", a.id, b.id, a.text, b.text);
        if self.today.dismissed == key {
            return None;
        }
        let at = minutes(a)?.0.max(minutes(b)?.0);
        let detail = format!("В {} «{}» совпадает со встречей.", clock(at), a.title);
        let open = a.menu.get(1).or_else(|| a.actions.first())?;
        let suggested = open.action == "desk_calendar_move";
        let button = if suggested {
            let (start, end) = a.subtitle.split_once('–')?;
            let params = HashMap::from([
                ("confirmed".into(), "true".into()),
                ("notify".into(), "false".into()),
                ("version".into(), open.value.clone()),
                ("scope".into(), "single".into()),
                ("start".into(), format!("{}T{start}", agenda.id)),
                ("end".into(), format!("{}T{end}", agenda.id)),
            ]);
            let action = open.clone();
            div()
                .id(eid("day-reschedule"))
                .cursor_pointer()
                .on_click(cx.listener(move |d, _, w, cx| {
                    if !d.busy {
                        d.run(action.clone(), params.clone(), false, w, cx)
                    }
                }))
        } else {
            link("day-reschedule", open, cx)
        };
        Some(
            v_flex()
                .mt(px(8.))
                .rounded(px(13.))
                .border_1()
                .border_color(c(pal::ACCENT_BG))
                .bg(sheet(0xEEF4FF, pal::ACCENT_BG))
                .px(px(15.))
                .py(px(12.))
                .gap(px(5.))
                .child(
                    text("✦   Сёма", 16., pal::ACCENT)
                        .line_height(px(19.))
                        .font_family("Sema Wiki")
                        .font_weight(FontWeight::BOLD),
                )
                .child(
                    text(&detail, 14., pal::TEXT)
                        .line_height(px(18.))
                        .truncate(),
                )
                .when(suggested, |d| {
                    d.child(
                        text(
                            &format!("Перенести на {}? Сроки не изменятся.", a.subtitle),
                            14.,
                            pal::MUTED,
                        )
                        .line_height(px(17.)),
                    )
                })
                .child(
                    h_flex()
                        .gap(px(10.))
                        .child(
                            button
                                .rounded(px(8.))
                                .py(px(5.))
                                .px(px(15.))
                                .bg(c(pal::ACCENT))
                                .child(text(
                                    if suggested {
                                        "Перенести"
                                    } else if a.menu.get(1).is_some() {
                                        "Изменить время"
                                    } else {
                                        "К встрече"
                                    },
                                    14.,
                                    pal::CARD,
                                )),
                        )
                        .child(
                            Button::new("day-dismiss")
                                .ghost()
                                .small()
                                .label("Оставить как есть")
                                .on_click(cx.listener(move |d, _, _, cx| {
                                    d.today.dismissed = key.clone();
                                    cx.notify()
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
    fn small_card(
        &self,
        key: &str,
        e: &dsl::Component,
        height: f32,
        warn: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let col = planner::color_sample(&e.tint).unwrap_or(pal::FAINT);
        let mut card = v_flex()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(7.))
            .border_l_2()
            .border_color(rgb(col))
            .bg(blend(col))
            .px(px(9.))
            .justify_center()
            .gap(px(2.));
        if let Some(a) = e.actions.first() {
            let title = link(format!("event-{key}"), a, cx)
                .flex_1()
                .min_w_0()
                .child(
                    text(&e.title, 13., pal::TEXT)
                        .line_height(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
                .hover(|d| d.underline());
            let mut heading = h_flex()
                .w_full()
                .gap(px(4.))
                .child(title)
                .when(warn, |d| d.child(text("⚠", 13., pal::ALERT)));
            let project = self.project_button(key, e, cx);
            if height >= 36. {
                card = card.child(heading).child(
                    h_flex()
                        .w_full()
                        .gap(px(5.))
                        .child(
                            text(&e.text, 12., pal::MUTED)
                                .line_height(px(14.))
                                .truncate()
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(project),
                );
            } else {
                heading = heading.child(project);
                card = card.child(heading)
            }
        }
        card.into_any_element()
    }
    pub(super) fn today_schedule(
        &self,
        week: &dsl::Component,
        agenda: &dsl::Component,
        q: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut head = h_flex().w_full().gap(px(5.)).child(
            text(&agenda.title, 23., pal::TEXT)
                .font_family("Sema Wiki")
                .font_weight(FontWeight::BOLD)
                .flex_1(),
        );
        for (i, a) in week.actions.iter().enumerate() {
            let path = match i {
                0 => "icons/chevron-left.svg",
                1 => "icons/calendar.svg",
                _ => "icons/chevron-right.svg",
            };
            let action = a.clone();
            head = head.child(
                Button::new(eid(format!("day-week-{i}")))
                    .ghost()
                    .small()
                    .icon(icon(path, 16.))
                    .tooltip(s(match i {
                        0 => "Предыдущая неделя",
                        1 => "Сегодня",
                        _ => "Следующая неделя",
                    }))
                    .on_click(cx.listener(move |d, _, w, cx| {
                        d.run(action.clone(), HashMap::new(), false, w, cx)
                    })),
            );
        }
        let mut week_row = h_flex().w_full();
        for (i, day) in week.children.iter().enumerate() {
            let Some(a) = day.actions.first() else {
                continue;
            };
            let selected = day.id == week.id;
            let color = if selected { pal::CARD } else { pal::TEXT };
            week_row = week_row.child(
                link(format!("day-date-{i}"), a, cx)
                    .flex()
                    .flex_col()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap(px(7.))
                    .rounded(px(9.))
                    .hover(|d| d.bg(c(pal::SUBTLE)))
                    .child(text(
                        &day.title,
                        13.,
                        if day.style == "today" || selected {
                            pal::ACCENT
                        } else {
                            pal::MUTED
                        },
                    ))
                    .child(
                        div()
                            .size(px(35.))
                            .rounded_full()
                            .flex()
                            .justify_center()
                            .items_center()
                            .when(selected, |d| d.bg(c(pal::ACCENT)))
                            .child(text(&day.text, 16., color).font_weight(FontWeight::SEMIBOLD)),
                    ),
            );
        }
        let mut body = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(15.))
            .child(head)
            .child(week_row);
        let hidden = self.today.hidden;
        let mut heads = h_flex().w_full().pl(px(51.)).gap(px(9.));
        for (i, (name, subtitle, path)) in [
            ("Рабочий", "Задачи, Вики, проекты", "icons/list-checks.svg"),
            ("Почтовый", agenda.detail.as_str(), "icons/mail.svg"),
        ]
        .into_iter()
        .enumerate()
        {
            let off = hidden == Some(i);
            heads = heads.child(
                v_flex()
                    .id(eid(format!("day-toggle-{i}")))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .rounded(px(9.))
                    .p(px(8.))
                    .gap(px(4.))
                    .bg(sheet(0xECEFF3, pal::SURFACE))
                    .hover(|d| d.bg(c(pal::ACCENT_BG)))
                    .when(off, |d| d.opacity(0.55))
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(7.))
                            .child(icon(path, 15.))
                            .child(
                                text(name, 15., pal::TEXT)
                                    .truncate()
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(icon(
                                if off {
                                    "icons/eye-off.svg"
                                } else {
                                    "icons/eye.svg"
                                },
                                14.,
                            )),
                    )
                    .child(text(subtitle, 12., pal::MUTED).truncate())
                    .on_click(cx.listener(move |d, _, _, cx| {
                        d.today.hidden = if hidden.is_none() { Some(i) } else { None };
                        cx.notify()
                    })),
            );
        }
        body = body.child(heads);
        if !agenda.subtitle.is_empty() {
            body = body.child(text(
                &agenda.subtitle,
                13.,
                if agenda.level == "error" {
                    pal::ALERT
                } else {
                    pal::MUTED
                },
            ))
        }
        let mut columns: [Vec<dsl::Component>; 2] = Default::default();
        let (mut from, mut to) = calendar::workday(&agenda.meta);
        let mut n = 0;
        for (i, e) in agenda.children.iter().enumerate() {
            // Точные сигналы показаны у задач. Часовая шкала содержит только работу и встречи.
            if e.style == "signal" {
                continue;
            }
            let source = usize::from(e.role == "mail");
            if hidden == Some(source)
                || !(e.title.to_lowercase().contains(q) || e.caption.to_lowercase().contains(q))
            {
                continue;
            }
            n += 1;
            if let Some((a, b)) = minutes(e) {
                from = from.min(a);
                to = to.max(b);
                columns[source].push(e.clone());
            } else if let Some(action) = e.actions.first() {
                body = body.child(
                    h_flex()
                        .gap(px(9.))
                        .child(text(&e.text, 13., pal::MUTED))
                        .child(
                            link(format!("day-pin-{i}"), action, cx)
                                .flex_1()
                                .min_w_0()
                                .child(text(&e.title, 14., pal::TEXT).truncate()),
                        )
                        .child(self.project_button(&format!("pin-{i}"), e, cx)),
                );
            }
        }
        if n == 0 {
            body = body.child(text(
                if q.is_empty() {
                    "На этот день нет событий."
                } else {
                    "Нет подходящих событий."
                },
                14.,
                pal::MUTED,
            ))
        }
        let first = from / 60;
        let last = (to + 59) / 60;
        let height = (last - first) as f32 * HOUR;
        let y = |minute: i32| (minute - first * 60) as f32 * HOUR / 60.;
        let now = calendar::minutes(&agenda.text).filter(|m| *m >= first * 60 && *m < last * 60);
        let mut grid = div()
            .w_full()
            .relative()
            .flex_none()
            .h(px(height + 24.))
            .mt(px(4.));
        for hour in first..=last {
            let top = y(hour * 60);
            grid = grid.child(
                h_flex()
                    .absolute()
                    .top(px(top))
                    .w_full()
                    .child(
                        div()
                            .w(px(51.))
                            .flex_none()
                            .when(!now.is_some_and(|m| (y(m) - top).abs() < 17.), |d| {
                                d.child(text(&clock(hour * 60), 12., pal::MUTED))
                            }),
                    )
                    .h(px(18.))
                    .child(div().h(px(1.)).bg(sheet(0xE2E6EB, pal::BORDER)).flex_1()),
            );
        }
        let mut tracks = h_flex()
            .absolute()
            .top(px(9.))
            .left(px(51.))
            .right_0()
            .h(px(height))
            .gap(px(7.));
        for (source, events) in columns.iter().enumerate() {
            if hidden == Some(source) {
                continue;
            }
            let mut track = div().relative().flex_1().h_full().min_w_0();
            for slot in planner::layout(events) {
                let e = &events[slot.index];
                let h = (y(slot.stop) - y(slot.start) - 3.).max(20.);
                let warn = columns[1 - source].iter().any(|b| overlaps(e, b));
                track = track.child(
                    div()
                        .absolute()
                        .left(relative(slot.lane as f32 / slot.lanes as f32))
                        .top(px(y(slot.start) + 1.))
                        .w(relative(1. / slot.lanes as f32))
                        .h(px(h))
                        .px(px(1.))
                        .child(self.small_card(
                            &format!("{source}-{}", slot.index),
                            e,
                            h,
                            warn,
                            cx,
                        )),
                );
            }
            tracks = tracks.child(track);
        }
        grid = grid.child(tracks);
        if let Some(m) = now {
            grid = grid.child(
                h_flex()
                    .absolute()
                    .top(px(y(m)))
                    .h(px(18.))
                    .w_full()
                    .child(
                        text(&clock(m), 12., pal::ALERT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .w(px(51.)),
                    )
                    .child(div().flex_1().h(px(1.)).bg(c(pal::ALERT))),
            );
        }
        body.child(grid).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{dsl, first_conflict};
    #[test]
    fn conflicts_require_two_sources_and_positive_duration() {
        let row = |r: &str, t: &str| dsl::Component {
            role: r.into(),
            text: t.into(),
            ..Default::default()
        };
        let mut rows = vec![
            row("work", "09:00–09:45"),
            row("work", "09:00–10:00"),
            row("mail", "10:00–11:00"),
            row("work", "10:30:10"),
        ];
        assert!(first_conflict(&rows).is_none());
        rows.push(row("mail", "09:20–09:40"));
        assert!(first_conflict(&rows).is_some());
    }
}
