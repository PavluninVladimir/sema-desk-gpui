//! Annual view derived from the filtered calendar snapshot, with no network lookups.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use std::collections::BTreeMap;
const HEAT: [u32; 5] = [pal::CARD, 0xF0F3FE, 0xDCE5FC, 0xBACCF9, 0x8EAAF6];
fn intensity(n: i32) -> usize {
    match n {
        0 => 0,
        1..=60 => 1,
        61..=180 => 2,
        181..=300 => 3,
        _ => 4,
    }
}
fn duration(m: i32) -> String {
    match (m / 60, m % 60) {
        (h, 0) => format!("{h} ч"),
        (0, m) => format!("{m} мин"),
        (h, m) => format!("{h} ч {m} мин"),
    }
}
fn occupied(items: &[dsl::Component]) -> i32 {
    let mut ranges = items
        .iter()
        .filter_map(|e| {
            let (a, b) = e.text.split_once('–')?;
            let (a, b) = (calendar::minutes(a)?, calendar::minutes(b)?);
            (a < b).then_some((a, b))
        })
        .collect::<Vec<_>>();
    ranges.sort_unstable();
    let (mut stop, mut total) = (0, 0);
    for (a, b) in ranges {
        total += (b - a.max(stop)).max(0);
        stop = stop.max(b)
    }
    total
}
fn item_color(e: &dsl::Component) -> u32 {
    planner::color_sample(&e.badge).unwrap_or_else(|| planner::colors(&e.role).2)
}
struct Span<'a> {
    first: &'a str,
    last: &'a str,
    event: &'a dsl::Component,
    count: usize,
}
#[derive(Default)]
struct Day<'a> {
    items: &'a [dsl::Component],
    minutes: i32,
    marks: Vec<u32>,
}
struct Summary<'a> {
    dates: HashMap<&'a str, Day<'a>>,
    spans: Vec<Span<'a>>,
    months: [i32; 12],
    workdays: i32,
    work_minutes: i32,
}
impl<'a> Summary<'a> {
    fn new(grid: &'a dsl::Component, agenda: &'a dsl::Component) -> Self {
        let mut dates = HashMap::new();
        let mut by_id = BTreeMap::new();
        for d in &agenda.children {
            let minutes = occupied(&d.children);
            dates.insert(
                d.id.as_str(),
                Day {
                    items: &d.children,
                    minutes,
                    marks: vec![],
                },
            );
            for e in &d.children {
                let Some(action) = e.actions.first().filter(|a| !a.target.is_empty()) else {
                    continue;
                };
                let entry = by_id.entry((&e.role, &action.target)).or_insert(Span {
                    first: &d.id,
                    last: &d.id,
                    event: e,
                    count: 0,
                });
                entry.count += 1;
                entry.last = &d.id;
            }
        }
        let mut spans = by_id
            .values()
            .filter(|s| s.count > 1)
            .map(|s| Span {
                first: s.first,
                last: s.last,
                event: s.event,
                count: s.count,
            })
            .collect::<Vec<_>>();
        spans.sort_by_key(|s| s.first);
        for day in dates.values_mut() {
            for e in day.items {
                if let Some(a) = e.actions.first()
                    && by_id
                        .get(&(&e.role, &a.target))
                        .is_some_and(|s| s.count > 1)
                {
                    let color = item_color(e);
                    if !day.marks.contains(&color) {
                        day.marks.push(color)
                    }
                }
            }
        }
        let (mut months, mut workdays, mut work_minutes) = ([0; 12], 0, 0);
        for (n, m) in grid.children.iter().take(12).enumerate() {
            for (i, d) in m
                .children
                .iter()
                .enumerate()
                .filter(|(_, d)| !d.id.is_empty())
            {
                let minutes = dates.get(d.id.as_str()).map_or(0, |day| day.minutes);
                months[n] += minutes;
                if d.level == "workday" || i % 7 < 5 && d.level != "holiday" {
                    workdays += 1;
                    work_minutes += minutes
                }
            }
        }
        Self {
            dates,
            spans,
            months,
            workdays,
            work_minutes,
        }
    }
}
fn legend(summary: &Summary, nav: &dsl::Component, has_holidays: bool) -> Div {
    let mut line = h_flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .pb(px(10.))
        .child(text("Занято за день", 12., pal::TEXT).font_weight(FontWeight::SEMIBOLD));
    for (color, label) in
        HEAT.into_iter()
            .zip(["свободно", "до 1 ч", "1–3 ч", "3–5 ч", "больше 5 ч"])
    {
        line = line.child(
            h_flex()
                .gap(px(4.))
                .items_center()
                .child(
                    div()
                        .size(px(12.))
                        .rounded(px(3.))
                        .bg(c(color))
                        .border_1()
                        .border_color(c(pal::BORDER)),
                )
                .child(text(label, 11., pal::MUTED)),
        );
    }
    let mut seen = HashSet::new();
    for span in &summary.spans {
        let color = item_color(span.event);
        if !seen.insert(color) {
            continue;
        }
        let label = nav
            .props
            .iter()
            .find(|p| p.label == span.event.badge && !p.value.is_empty())
            .map_or("многодневное", |p| p.value.as_str());
        line = line.child(
            h_flex()
                .gap(px(4.))
                .items_center()
                .child(div().h(px(3.)).w(px(16.)).rounded_full().bg(c(color)))
                .child(text(label, 11., pal::MUTED).max_w(px(125.)).truncate()),
        )
    }
    line.when(has_holidays, |d| {
        d.child(text("Выходной по календарю", 11., pal::ALERT))
    })
    .child(
        text("Сегодня", 11., pal::CARD)
            .px(px(5.))
            .rounded(px(4.))
            .bg(appearance::solid(pal::ACCENT)),
    )
}
fn cols(w: f32) -> usize {
    if w >= 929. {
        4
    } else if w >= 695. {
        3
    } else if w >= 459. {
        2
    } else {
        1
    }
}
impl Desk {
    pub(super) fn year_content(
        &self,
        grid: &dsl::Component,
        agenda: &dsl::Component,
        nav: &dsl::Component,
        width: Pixels,
        side: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stats = Summary::new(grid, agenda);
        let focus = self
            .schedule_state
            .year_day
            .as_deref()
            .filter(|v| v.get(..4) == nav.id.get(..4))
            .unwrap_or(&nav.id);
        let count = cols(f32::from(width));
        let mut rows =
            v_flex()
                .w_full()
                .gap(px(12.))
                .child(legend(&stats, nav, !grid.caption.is_empty()));
        for (r, chunk) in grid.children.chunks(count).enumerate() {
            let mut row = h_flex().items_stretch().gap(px(12.)).w_full();
            for (i, month) in chunk.iter().enumerate() {
                let n = r * count + i;
                let selected = month.children.iter().any(|d| d.id == focus);
                let mut title = h_flex()
                    .id(eid(format!("ym{n}")))
                    .items_center()
                    .justify_between()
                    .pb(px(4.))
                    .child(
                        text(
                            &month.title,
                            14.,
                            if selected { pal::ACCENT } else { pal::TEXT },
                        )
                        .font_weight(FontWeight::BOLD),
                    )
                    .child(text(&duration(stats.months[n]), 11., pal::MUTED));
                if let Some(a) = month.actions.first() {
                    let to = a.target.clone();
                    title = title
                        .cursor_pointer()
                        .on_click(cx.listener(move |d, _, _, cx| d.navigate(to.clone(), cx)));
                }
                let mut card = v_flex()
                    .min_w(px(0.))
                    .flex_1()
                    .p(px(9.))
                    .border_1()
                    .border_color(c(if selected { 0x9CB4FF } else { pal::BORDER }))
                    .rounded(px(10.))
                    .child(title);
                let mut days = h_flex().w_full().pb(px(3.));
                for label in &month.columns {
                    days = days.child(
                        text(label, 11., pal::MUTED)
                            .min_w(px(0.))
                            .flex_1()
                            .text_center(),
                    )
                }
                card = card.child(days);
                for week in month.children.chunks(7) {
                    let mut line = h_flex().w_full().h(px(26.));
                    for col in 0..7 {
                        let mut cell = v_flex().min_w(px(0.)).flex_1();
                        if let Some(d) = week.get(col).filter(|v| !v.id.is_empty()) {
                            let info = stats.dates.get(d.id.as_str());
                            let minutes = info.map_or(0, |v| v.minutes);
                            let today = d.style == "today";
                            let color = if today {
                                pal::CARD
                            } else if d.level == "holiday" {
                                pal::ALERT
                            } else if col >= 5 && d.level != "workday" {
                                pal::MUTED
                            } else {
                                pal::TEXT
                            };
                            let id = d.id.clone();
                            let hint = format!(
                                "{} · {} занято · событий {}",
                                d.title,
                                duration(minutes),
                                info.map_or(0, |v| v.items.len())
                            );
                            let number = h_flex()
                                .id(eid(format!("annual-{id}")))
                                .items_center()
                                .justify_center()
                                .mx(px(2.))
                                .h(px(21.))
                                .rounded(px(5.))
                                .bg(c(if today {
                                    pal::ACCENT
                                } else {
                                    HEAT[intensity(minutes)]
                                }))
                                .when(d.id == focus, |x| x.border_2().border_color(c(pal::ACCENT)))
                                .cursor_pointer()
                                .hover(|x| x.border_1().border_color(c(pal::ACCENT)))
                                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                                .child(text(&d.text, 12., color).font_weight(FontWeight::SEMIBOLD))
                                .on_click(cx.listener(move |desk, ev: &ClickEvent, _, cx| {
                                    if ev.click_count() > 1 {
                                        desk.navigate(format!("calendar:day~{id}"), cx);
                                        return;
                                    }
                                    desk.schedule_state.clear_choice();
                                    desk.schedule_state.year_day = Some(id.clone());
                                    cx.notify();
                                }));
                            cell = cell.child(number);
                            if let Some(day) = info {
                                for &color in day.marks.iter().take(2) {
                                    cell = cell.child(div().w_full().h(px(2.)).bg(c(color)))
                                }
                            }
                        }
                        line = line.child(cell);
                    }
                    card = card.child(line)
                }
                row = row.child(card)
            }
            rows = rows.child(row)
        }
        let right = self.year_side(&stats, grid, focus, cx);
        if side {
            h_flex()
                .items_stretch()
                .size_full()
                .child(
                    div()
                        .id("annual-scroll")
                        .h_full()
                        .min_w(px(0.))
                        .flex_1()
                        .overflow_y_scroll()
                        .p(px(14.))
                        .child(rows),
                )
                .child(
                    div()
                        .id(eid(format!("annual-side-{focus}")))
                        .h_full()
                        .flex_none()
                        .w(px(280.))
                        .border_l_1()
                        .border_color(c(pal::BORDER))
                        .bg(c(pal::BG))
                        .overflow_y_scroll()
                        .child(right),
                )
                .into_any_element()
        } else {
            div()
                .id("annual-compact")
                .size_full()
                .overflow_y_scroll()
                .p(px(12.))
                .when(!self.schedule_state.has_details(), |d| d.child(right))
                .child(rows)
                .into_any_element()
        }
    }
    fn year_side(
        &self,
        stats: &Summary,
        grid: &dsl::Component,
        focus: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let current = stats.dates.get(focus);
        let items = current.map_or(&[][..], |v| v.items);
        let mut col = v_flex()
            .p(px(14.))
            .gap(px(9.))
            .child(
                text(&calendar_sync::when(focus), 17., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
            )
            .child(text(
                &format!(
                    "{} занято · событий {}",
                    duration(current.map_or(0, |v| v.minutes)),
                    items.len()
                ),
                12.,
                pal::MUTED,
            ));
        for (n, e) in items.iter().enumerate() {
            let event = e.clone();
            let day = focus.to_string();
            col = col.child(
                h_flex()
                    .id(eid(format!("annual-event-{n}")))
                    .items_start()
                    .gap(px(6.))
                    .py(px(4.))
                    .cursor_pointer()
                    .hover(|d| d.bg(c(pal::SURFACE)))
                    .child(text(&e.text, 11., pal::MUTED).w(px(71.)).flex_none())
                    .child(
                        div()
                            .mt(px(4.))
                            .size(px(7.))
                            .flex_none()
                            .rounded(px(2.))
                            .bg(c(item_color(e))),
                    )
                    .child(text(&e.title, 12., pal::TEXT).flex_1().min_w(px(0.)))
                    .on_click(cx.listener(move |d, _, _, cx| {
                        d.select_meeting(event.clone(), day.clone(), cx)
                    })),
            );
        }
        let mut links = h_flex().gap(px(5.)).flex_wrap();
        for (view, name) in [("seven", "Неделя с этим днём"), ("month", "Месяц")]
        {
            let screen = format!("calendar:{view}~{focus}");
            links = links.child(
                Button::new(view)
                    .small()
                    .label(name)
                    .on_click(cx.listener(move |d, _, _, cx| d.navigate(screen.clone(), cx))),
            );
        }
        col = col.child(links);
        if !stats.spans.is_empty() {
            col = col.child(text("МНОГОДНЕВНОЕ", 11., pal::MUTED).pt(px(8.)));
        }
        for (n, span) in stats.spans.iter().enumerate() {
            let e = span.event.clone();
            let day = span.first.to_string();
            let label = format!(
                "{} — {} · {} дн.",
                calendar_sync::when(span.first),
                calendar_sync::when(span.last),
                span.count
            );
            col =
                col.child(
                    h_flex()
                        .id(eid(format!("span-{n}")))
                        .items_center()
                        .py(px(5.))
                        .gap(px(8.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c(pal::SURFACE)))
                        .border_t_1()
                        .border_color(c(pal::BORDER))
                        .child(
                            div()
                                .w(px(16.))
                                .h(px(3.))
                                .rounded_full()
                                .bg(c(item_color(&e))),
                        )
                        .child(
                            v_flex()
                                .min_w(px(0.))
                                .flex_1()
                                .child(text(&e.title, 13., pal::TEXT))
                                .child(text(&label, 11., pal::MUTED)),
                        )
                        .on_click(cx.listener(move |d, _, _, cx| {
                            d.select_meeting(e.clone(), day.clone(), cx)
                        })),
                );
        }
        if !grid.caption.is_empty() {
            col = col
                .child(text("ВЫХОДНЫЕ ПО КАЛЕНДАРЮ", 11., pal::MUTED).pt(px(8.)))
                .child(text(&grid.caption, 12., pal::ALERT))
                .child(text("Производственный календарь России", 11., pal::MUTED))
        }
        let total = stats.months.iter().sum::<i32>();
        let mut report = format!(
            "За год занято {}. В среднем за рабочий день — {}.",
            duration(total),
            duration((stats.work_minutes + stats.workdays / 2) / stats.workdays.max(1))
        );
        if total > 0
            && let Some((n, m)) = stats.months.iter().enumerate().max_by_key(|(_, m)| *m)
        {
            report.push_str(&format!(
                " Самый загруженный месяц — {} ({}).",
                grid.children[n].title.to_lowercase(),
                duration(*m)
            ));
        }
        col.child(
            v_flex()
                .mt(px(6.))
                .gap(px(5.))
                .p(px(12.))
                .rounded(px(9.))
                .bg(c(pal::SHELF))
                .border_1()
                .border_color(c(pal::SHELF_LINE))
                .child(text("СЁМА О ГОДЕ", 11., pal::WARN))
                .child(text(&report, 13., pal::TEXT)),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Summary, cols, dsl, intensity, occupied};
    #[test]
    fn separate_all_day_and_unify_intervals() {
        let rows = [
            "Весь день",
            "11:30–12:30",
            "11:00–12:00",
            "23:55–24:00",
            "11:00–11:45",
        ]
        .map(|v| dsl::Component {
            text: v.into(),
            ..Default::default()
        });
        assert_eq!(occupied(&rows), 95);
        assert_eq!(
            [0, 60, 61, 180, 181, 300, 301].map(intensity),
            [0, 1, 2, 2, 3, 3, 4]
        );
        assert_eq!([320., 530., 720., 1040.].map(cols), [1, 2, 3, 4]);
    }
    #[test]
    fn multiday_across_months_uses_identity() {
        let mut agenda = dsl::Component::default();
        for day in ["2026-01-31", "2026-02-01"] {
            agenda.children.push(dsl::Component {
                id: day.into(),
                children: vec![dsl::Component {
                    title: "Задача".into(),
                    actions: vec![dsl::Action {
                        target: "calendar:event~one".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        let grid = dsl::Component::default();
        assert_eq!(Summary::new(&grid, &agenda).spans[0].count, 2);
        agenda.children[1].children[0].actions[0].target = "calendar:event~different".into();
        assert!(Summary::new(&grid, &agenda).spans.is_empty());
    }
}
