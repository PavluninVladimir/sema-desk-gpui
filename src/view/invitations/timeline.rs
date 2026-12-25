mod others;
use super::*;
use jiff::civil::Date;
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Span {
    start: i32,
    end: i32,
}
impl Span {
    fn parse(value: &str) -> Option<Self> {
        fn minute(s: &str) -> Option<i32> {
            if s == "24:00" {
                return Some(1440);
            }
            let t = s.parse::<jiff::civil::Time>().ok()?;
            Some(t.hour() as i32 * 60 + t.minute() as i32)
        }
        let (a, b) = value.split_once('–')?;
        let (start, end) = (minute(a)?, minute(b)?);
        (start < end).then_some(Self { start, end })
    }
    fn len(self) -> i32 {
        self.end - self.start
    }
    fn overlaps(self, b: Self) -> bool {
        self.start < b.end && b.start < self.end
    }
    fn at(self, start: i32) -> Self {
        Self {
            start,
            end: start + self.len(),
        }
    }
    fn label(self) -> String {
        format!("{}–{}", clock(self.start), clock(self.end))
    }
    fn axis(self) -> Self {
        Self {
            start: 540.min(self.start / 60 * 60),
            end: 1140.max((self.end + 59) / 60 * 60),
        }
    }
    fn snapped(self, axis: Self, point: f32) -> Self {
        let min = axis.start;
        let max = (axis.end.min(1439) - self.len()) / 15 * 15;
        if max < min {
            return self;
        }
        self.at(((point / 15.).round() as i32 * 15).clamp(min, max))
    }
    fn nearest(self, axis: Self, busy: &[Span], earliest: i32) -> Option<Self> {
        (axis.start..axis.end)
            .step_by(15)
            .map(|s| self.at(s))
            .filter(|s| {
                s.start >= earliest
                    && s.end <= axis.end
                    && s.end < 1440
                    && !busy.iter().any(|b| b.overlaps(*s))
            })
            .min_by_key(|s| ((s.start - self.start).abs(), s.start < self.start))
    }
}
fn clock(t: i32) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}
fn occupied<'a>(day: Option<&'a dsl::Component>, id: &str) -> Vec<(Span, &'a dsl::Component)> {
    day.into_iter()
        .flat_map(|d| &d.children)
        .filter(|e| e.id != id && e.tint != "Decline")
        .map(|e| {
            (
                Span::parse(&e.text).unwrap_or(Span {
                    start: 0,
                    end: 1440,
                }),
                e,
            )
        })
        .collect()
}
#[derive(Clone)]
pub(in crate::view) struct Draft {
    version: String,
    date: String,
    span: Span,
}
impl Draft {
    pub(in crate::view) fn preview(
        &self,
        agenda: &dsl::Component,
        day: &str,
    ) -> Option<dsl::Component> {
        if day != self.date {
            return None;
        }
        let (source, e) = agenda.children.iter().find_map(|d| {
            d.children
                .iter()
                .find(|e| e.id == self.version && e.style == "invitation")
                .map(|e| (d, e))
        })?;
        let label = self.span.label();
        if source.id == self.date && label == e.text {
            return None;
        }
        Some(dsl::Component {
            title: e.title.clone(),
            text: label,
            style: "invitation-preview".into(),
            ..Default::default()
        })
    }
    pub(super) fn fields(&self) -> (String, String) {
        (self.date.clone(), self.span.label())
    }
    fn change(&self, desk: &mut Desk, span: Span, date: String, cx: &mut Context<Desk>) {
        desk.proposed_invitation = None;
        desk.compare_day(&self.version, &date, cx);
        desk.schedule_state.shift = Some(Self {
            version: self.version.clone(),
            date,
            span,
        });
        cx.notify();
    }
}
struct Slide(Cell<f32>);
impl Desk {
    fn day_bar(
        &self,
        axis: Span,
        busy: &[Span],
        original: Option<Span>,
        draft: &Draft,
        hit: bool,
        moved: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let span = draft.span;
        let frac = |t: i32| relative((t - axis.start) as f32 / axis.len() as f32);
        let mut bar = div()
            .w_full()
            .h(px(36.))
            .relative()
            .bg(c(pal::SURFACE))
            .rounded(px(7.))
            .overflow_hidden()
            .cursor_pointer();
        for hour in (axis.start + 60..axis.end).step_by(60) {
            bar = bar.child(
                div()
                    .absolute()
                    .left(frac(hour))
                    .top_0()
                    .h_full()
                    .w(px(1.))
                    .bg(c(pal::BORDER)),
            );
        }
        let block = |s: Span| {
            div()
                .absolute()
                .top(px(4.))
                .h(px(28.))
                .left(frac(s.start.max(axis.start)))
                .w(relative(
                    (s.end.min(axis.end) - s.start.max(axis.start)) as f32 / axis.len() as f32,
                ))
                .rounded(px(5.))
        };
        for &s in busy.iter().filter(|s| s.overlaps(axis)) {
            bar = bar.child(
                block(s)
                    .bg(c(if s.overlaps(span) {
                        pal::ALERT
                    } else {
                        pal::FAINT
                    }))
                    .opacity(0.35),
            );
        }
        if moved && let Some(s) = original {
            bar = bar.child(block(s).border_1().border_color(c(pal::WARN)));
        }
        let (bg, ink) = if hit {
            (pal::ALERT_BG, pal::ALERT)
        } else if moved {
            (pal::ACCENT_BG, pal::ACCENT)
        } else {
            (pal::WARN_BG, pal::WARN)
        };
        bar = bar.child(
            block(span)
                .border_2()
                .border_color(c(ink))
                .bg(c(bg))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(text("Ⅱ", 11., ink)),
        );
        let drag = draft.clone();
        let click = draft.clone();
        let slide = Slide(Cell::new(0.));
        let width = std::rc::Rc::new(Cell::new((px(0.), px(0.))));
        let measure = width.clone();
        let width_drag = width.clone();
        let bar = bar
            .on_children_prepainted(move |children, _, _| {
                if let Some(b) = children.last() {
                    let size = b.size.width * (axis.len() as f32 / span.len() as f32);
                    measure.set((
                        b.origin.x - size * ((span.start - axis.start) as f32 / axis.len() as f32),
                        size,
                    ));
                }
            })
            .id("reply-day-bar")
            .on_click(cx.listener(move |desk, event: &ClickEvent, _, cx| {
                let (left, size) = width.get();
                if size <= px(0.) {
                    return;
                }
                let point =
                    axis.start as f32 + (event.position().x - left) / size * axis.len() as f32;
                if point < span.start as f32 || point > span.end as f32 {
                    click.change(
                        desk,
                        span.snapped(axis, point - span.len() as f32 / 2.),
                        click.date.clone(),
                        cx,
                    );
                }
            }))
            .on_drag(slide, move |data, off, _, cx| {
                let size = f32::from(width_drag.get().1).max(1.);
                let delta =
                    f32::from(off.x) - (span.start - axis.start) as f32 * size / axis.len() as f32;
                let length = span.len() as f32 * size / axis.len() as f32;
                data.0.set(if (0.0..=length).contains(&delta) {
                    delta
                } else {
                    length / 2.
                });
                cx.new(|_| Empty)
            })
            .on_drag_move::<Slide>(cx.listener(move |desk, ev: &DragMoveEvent<Slide>, _, cx| {
                let size = f32::from(ev.bounds.size.width).max(1.);
                let scale = axis.len() as f32 / size;
                let x = f32::from(ev.event.position.x - ev.bounds.origin.x);
                let offset = ev.drag(cx).0.get() * scale;
                drag.change(
                    desk,
                    span.snapped(axis, axis.start as f32 + x * scale - offset),
                    drag.date.clone(),
                    cx,
                )
            }));
        let mut labels = div().w_full().relative().h(px(16.));
        for t in (axis.start..=axis.end).step_by(60) {
            if t == axis.start
                || t == axis.end
                || (t % 180 == 0 && t - axis.start >= 90 && axis.end - t >= 90)
            {
                labels = labels.child(
                    div()
                        .absolute()
                        .when(t == axis.end, |d| d.right_0())
                        .when(t != axis.end, |d| d.left(frac(t)))
                        .child(text(&format!("{}", t / 60), 10., pal::MUTED)),
                );
            }
        }
        v_flex()
            .gap(px(2.))
            .child(bar)
            .child(labels)
            .into_any_element()
    }
    pub(super) fn timeline(
        &self,
        agenda: &dsl::Component,
        day: &dsl::Component,
        e: &dsl::Component,
        id: &str,
        in_card: bool,
        manual: Option<(&str, &str)>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, bool)> {
        let initial = Span::parse(&e.text)?;
        if initial.end >= 1440 {
            return None;
        }
        let mut draft = Draft {
            version: e.id.clone(),
            date: day.id.clone(),
            span: initial,
        };
        if let Some(t) = self
            .schedule_state
            .shift
            .as_ref()
            .filter(|t| t.version == e.id)
        {
            draft = t.clone();
        }
        if let Some((date, label)) = manual {
            draft.date = date.to_owned();
            draft.span = Span::parse(label)?;
        }
        let date = draft.date.parse::<Date>().ok()?;
        let span = draft.span;
        let moved = draft.date != day.id || span != initial;
        let selected_day = agenda.children.iter().find(|d| d.id == draft.date);
        let known = (draft.date >= agenda.id && draft.date < agenda.meta)
            || selected_day.is_some_and(|d| d.style == "invitation-day");
        let events = occupied(selected_day, &e.id);
        let busy: Vec<_> = events.iter().map(|(s, _)| *s).collect();
        let hit = events.iter().find(|(s, _)| s.overlaps(span));
        let now = jiff::ZonedDateTime::now();
        let earliest = match date.cmp(&now.date()) {
            std::cmp::Ordering::Less => 1440,
            std::cmp::Ordering::Equal => now.hour() as i32 * 60 + now.minute() as i32 + 1,
            _ => 0,
        };
        let axis = Span {
            start: initial.start.min(span.start),
            end: initial.end.max(span.end),
        }
        .axis();
        let mut nav = h_flex().items_center().gap(px(4.));
        for (next, label) in [(false, "‹"), (true, "›")] {
            let change = draft.clone();
            let to = if next {
                date.tomorrow()
            } else {
                date.yesterday()
            }
            .ok()?;
            nav = nav.child(
                Button::new(if next { "reply-later" } else { "reply-earlier" })
                    .ghost()
                    .small()
                    .label(label)
                    .accessibility_label(if next {
                        "Следующий день"
                    } else {
                        "Предыдущий день"
                    })
                    .on_click(
                        cx.listener(move |d, _, _, cx| change.change(d, span, to.to_string(), cx)),
                    ),
            );
            if !next {
                nav = nav.child(
                    text(&calendar_sync::when(&draft.date), 12., pal::TEXT)
                        .flex_1()
                        .text_center(),
                );
            }
        }
        let original_day = day.id.clone();
        let reset_version = e.id.clone();
        let mut col = v_flex().w_full().gap(px(5.));
        if manual.is_none() && (!in_card || moved) {
            col = col.child(nav).child(
                text(
                    &span.label(),
                    24.,
                    if moved { pal::ACCENT } else { pal::TEXT },
                )
                .font_weight(FontWeight::SEMIBOLD),
            );
        }
        let track = self.day_bar(
            axis,
            &busy,
            (draft.date == day.id).then_some(initial),
            &draft,
            hit.is_some(),
            moved,
            cx,
        );
        let mut track = Some(track);
        if (!in_card || moved || manual.is_some())
            && let Some(view) = track.take()
        {
            col = col.child(view);
        }

        if moved {
            col = col.child(
                h_flex()
                    .justify_between()
                    .child(text(
                        &format!(
                            "Было {} · {}",
                            calendar_sync::when(&day.id),
                            initial.label()
                        ),
                        11.,
                        pal::MUTED,
                    ))
                    .child(
                        Button::new("reset-slot")
                            .small()
                            .ghost()
                            .label("Вернуть")
                            .on_click(cx.listener(move |d, _, _, cx| {
                                d.compare_day(&reset_version, &original_day, cx);
                                d.schedule_state.shift = None;
                                d.proposed_invitation = None;
                                d.values.remove("proposal/answer");
                                cx.notify()
                            })),
                    ),
            );
        }
        if !known {
            col = col.child(text("Занятость за эту дату не загружена", 12., pal::MUTED));
        } else if let Some((_, other)) = hit {
            col = col.child(
                text(
                    &format!("Пересекается с «{}», {}", other.title, other.text),
                    12.,
                    pal::ALERT,
                )
                .line_clamp(3),
            );
        } else {
            col = col.child(text("У вас свободно", 12., pal::OK));
        }

        let group = self
            .assist
            .comparison
            .as_ref()
            .filter(|p| p.version == e.id && p.day == draft.date);
        let mut blocked = busy;
        let ready = group.is_none_or(|p| !p.loading && !p.guests.is_empty() && p.status.is_empty());
        if let Some(p) = group {
            others::include_busy(&p.guests, axis, &mut blocked)
        }
        if known && ready && blocked.iter().any(|s| s.overlaps(span)) {
            if let Some(slot) = span.nearest(axis, &blocked, earliest) {
                let jump = draft.clone();
                let label = if group.is_some() {
                    "Общее окно в"
                } else {
                    "Сдвинуть на"
                };
                col = col.child(
                    Button::new("free-time")
                        .outline()
                        .small()
                        .w_full()
                        .label(format!("{label} {}", clock(slot.start)))
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            jump.change(desk, slot, jump.date.clone(), cx)
                        })),
                );
            } else {
                col = col.child(text(
                    if group.is_some() {
                        "Общее окно не подтверждено"
                    } else {
                        "На ленте нет подходящего окна"
                    },
                    11.,
                    pal::MUTED,
                ));
            }
        }
        if let Some(view) = track {
            col = col.child(view);
        }
        col = col.child(self.colleagues(e, id, &draft, axis, cx));
        if moved && manual.is_none() {
            if span.start < earliest {
                col = col.child(text("Выберите время в будущем", 12., pal::ALERT));
            }
            col = col.child(self.proposal_actions(
                e,
                id,
                draft.date,
                clock(span.start),
                clock(span.end),
                span.start >= earliest,
                false,
                cx,
            ));
        }
        Some((col.into_any_element(), moved))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn exact_boundaries_ties_rounding_and_duration() {
        let s = Span::parse("10:00–11:00").unwrap();
        let axis = s.axis();
        assert_eq!(s.nearest(axis, &[s], 0), Some(s.at(660)));
        assert_eq!(s.nearest(axis, &[s, s.at(660)], 0), Some(s.at(540)));
        assert_eq!(s.nearest(axis, &[axis], 0), None);
        assert_eq!(s.nearest(axis, &[s], 1081), None);
        assert!(!s.overlaps(s.at(660)));
        assert_eq!(s.snapped(axis, 609.), s.at(615));
        assert_eq!(s.snapped(axis, -1.), s.at(540));
        assert_eq!(s.snapped(axis, 1440.), s.at(1080));
        assert_eq!(s.at(1090).axis().end, 1200);
        assert_eq!(Span::parse("Весь день"), None);
        assert_eq!(Span::parse("23:00–24:00").unwrap().end, 1440);
    }
}
