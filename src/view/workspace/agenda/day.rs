use crate::api::{AgendaDay, AgendaKind, Visibility};
use crate::spaces::Space;
use jiff::{Timestamp, civil::Date, tz::TimeZone};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Interval {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl Interval {
    pub fn day(date: Date, zone: &TimeZone) -> Option<Self> {
        let start = date.to_zoned_datetime(zone.clone()).ok()?.timestamp();
        let end = date
            .tomorrow()
            .ok()?
            .to_zoned_datetime(zone.clone())
            .ok()?
            .timestamp();
        (start < end).then_some(Self { start, end })
    }

    fn within(self, day: Self) -> Option<Self> {
        let start = self.start.max(day.start);
        let end = self.end.min(day.end);
        (start < end).then_some(Self { start, end })
    }
}

pub(super) struct Row {
    pub space: Space,
    pub title: String,
    pub kind: AgendaKind,
    pub all_day: bool,
    pub start: Option<Timestamp>,
    pub span: Option<Interval>,
}

pub(super) struct Day {
    pub rows: Vec<Row>,
    pub full: usize,
    pub total: usize,
    pub missing: Vec<String>,
    pub pending: usize,
    pub free: Option<Vec<Interval>>,
}

impl Day {
    pub fn coverage_warning(&self) -> Option<String> {
        (self.full < self.total).then(|| {
            format!(
                "Неполные данные: {}. Общая доступность неизвестна.",
                self.missing.join(", ")
            )
        })
    }

    pub fn collect(day: Option<Interval>, replies: Vec<(Space, Option<AgendaDay>)>) -> Self {
        let mut result = Self {
            rows: Vec::new(),
            full: 0,
            total: replies.len(),
            missing: Vec::new(),
            pending: 0,
            free: None,
        };
        let mut occupied = Vec::new();
        for (space, reply) in replies {
            let Some(reply) = reply else {
                result.missing.push(space.name);
                continue;
            };
            let visibility = reply.settings.visibility;
            let mut partial = reply.partial || visibility == Visibility::Hidden;
            result.pending = result.pending.saturating_add(reply.pending);
            for item in reply.items {
                match item.kind {
                    AgendaKind::Task if !reply.settings.tasks => continue,
                    AgendaKind::Event
                        if visibility == Visibility::Hidden
                            || visibility == Visibility::Busy && !item.busy =>
                    {
                        continue;
                    }
                    _ => {}
                }
                let start: Option<Timestamp> = item.start.as_deref().and_then(|ts| ts.parse().ok());
                let end: Option<Timestamp> = item.end.as_deref().and_then(|ts| ts.parse().ok());
                let span = start
                    .zip(end)
                    .filter(|(start, end)| start < end)
                    .map(|(start, end)| Interval { start, end });
                let clipped = span.zip(day).and_then(|(span, day)| span.within(day));
                if day.is_some()
                    && span.is_some()
                    && clipped.is_none()
                    && !item.all_day
                    && item.kind == AgendaKind::Event
                {
                    continue;
                }
                if item.kind == AgendaKind::Event && item.busy {
                    if let Some(busy) = if item.all_day { day } else { clipped } {
                        occupied.push(busy);
                    } else if span.is_none() {
                        partial = true;
                    }
                }
                let title = match (item.kind, visibility) {
                    // Связь с исходной встречей знает только её ядро.
                    (AgendaKind::Event, _) if item.technical => "Резерв времени".into(),
                    (AgendaKind::Event, Visibility::Busy) => "Занято".into(),
                    (AgendaKind::Event, _) if item.title.is_empty() && item.busy => "Занято".into(),
                    (AgendaKind::Event, _) if item.title.is_empty() => "Событие".into(),
                    (AgendaKind::Task, _) if item.title.is_empty() => "Задача".into(),
                    _ => item.title,
                };
                result.rows.push(Row {
                    space: space.clone(),
                    kind: item.kind,
                    title,
                    all_day: item.all_day,
                    start: clipped.map(|span| span.start).or(start).or(end),
                    span: clipped,
                });
            }
            if partial {
                result.missing.push(space.name);
            } else {
                result.full += 1;
            }
        }
        result.rows.sort_by_key(|row| {
            if row.all_day || row.start.is_none() {
                (u8::from(row.kind != AgendaKind::Task), None)
            } else {
                (2, row.start)
            }
        });
        if result.total > 0 && result.full == result.total {
            result.free = day.map(|day| free_intervals(day, occupied));
        }
        result
    }
}

fn free_intervals(day: Interval, mut occupied: Vec<Interval>) -> Vec<Interval> {
    occupied.sort_unstable_by_key(|span| span.start);
    let mut free = Vec::new();
    let mut cursor = day.start;
    for busy in occupied {
        if cursor < busy.start {
            free.push(Interval {
                start: cursor,
                end: busy.start,
            });
        }
        cursor = cursor.max(busy.end);
    }
    if cursor < day.end {
        free.push(Interval {
            start: cursor,
            end: day.end,
        });
    }
    free
}

#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;
