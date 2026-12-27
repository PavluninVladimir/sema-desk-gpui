use super::*;
use serde_json::{Value, json};

fn date() -> Date {
    "2026-12-27".parse().unwrap()
}

fn space(name: &str) -> Space {
    Space {
        id: name.into(),
        name: name.into(),
        color: Default::default(),
    }
}

fn reply(visibility: &str, tasks: bool, partial: bool, items: Value) -> Option<AgendaDay> {
    Some(serde_json::from_value(json!({
        "settings": { "mode": "normal", "visibility": visibility, "tasks": tasks, "routes": [] },
        "items": items, "partial": partial, "revision": "test"
    })).unwrap())
}

#[test]
fn incomplete_day_shows_only_authorized_records_and_no_free_time() {
    let bounds = Interval::day(date(), &TimeZone::UTC);
    let day = Day::collect(
        bounds,
        vec![
            (
                space("Личное"),
                reply(
                    "details",
                    true,
                    false,
                    json!([
                        {"kind": "task", "title": "Срок без времени"},
                        {"kind": "event", "title": "Встреча", "start": "2026-12-27T10:00:00Z", "end": "2026-12-27T11:00:00Z", "busy": true}
                    ]),
                ),
            ),
            (
                space("Команда"),
                reply(
                    "busy",
                    false,
                    false,
                    json!([
                        {"kind": "event", "title": "Скрытая тема", "start": "2026-12-27T06:00:00Z", "end": "2026-12-27T07:00:00Z", "busy": true},
                        {"kind": "event", "title": "Не занимает время"},
                        {"kind": "task", "title": "Отключённые задачи"}
                    ]),
                ),
            ),
            (space("Загородный дом"), None),
            (
                space("Ремонт"),
                reply(
                    "hidden",
                    true,
                    false,
                    json!([
                        {"kind": "event", "title": "Скрытое событие"},
                        {"kind": "task", "title": "Оплатить счёт"}
                    ]),
                ),
            ),
        ],
    );
    assert_eq!((day.full, day.total), (2, 4));
    assert_eq!(day.missing, ["Загородный дом", "Ремонт"]);
    assert!(day.free.is_none());
    assert_eq!(
        day.rows
            .iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["Срок без времени", "Оплатить счёт", "Занято", "Встреча"]
    );
}

#[test]
fn availability_unions_busy_spans_in_view_zone_and_ignores_task_deadlines() {
    let samara = TimeZone::get("Europe/Samara").unwrap();
    let bounds = Interval::day(date(), &samara);
    let day = Day::collect(
        bounds,
        vec![
            (
                space("Личное"),
                reply(
                    "details",
                    true,
                    false,
                    json!([
                        {"kind": "task", "title": "Срок без времени", "busy": true},
                        {"kind": "event", "title": "Со вчера", "start": "2026-12-26T19:00:00Z", "end": "2026-12-26T22:00:00Z", "busy": true},
                        {"kind": "event", "title": "Встреча", "start": "2026-12-27T06:00:00Z", "end": "2026-12-27T10:00:00Z", "busy": true}
                    ]),
                ),
            ),
            (
                space("Команда"),
                reply(
                    "details",
                    true,
                    false,
                    json!([
                        {"kind": "event", "title": "Встреча команды", "start": "2026-12-27T07:00:00Z", "end": "2026-12-27T12:00:00Z", "busy": true},
                        {"kind": "event", "title": "Событие без занятости", "allDay": true, "busy": false}
                    ]),
                ),
            ),
        ],
    );
    let local_hours = day
        .free
        .unwrap()
        .into_iter()
        .map(|span| {
            (
                span.start.to_zoned_datetime(samara.clone()).hour(),
                span.end.to_zoned_datetime(samara.clone()).hour(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(local_hours, [(2, 10), (16, 0)]);
}

#[test]
fn all_day_busy_blocks_everything_and_invalid_busy_marks_coverage_partial() {
    let bounds = Interval::day(date(), &TimeZone::UTC);
    let full = Day::collect(
        bounds,
        vec![(
            space("A"),
            reply(
                "busy",
                false,
                false,
                json!([
                    {"kind": "event", "title": "", "allDay": true, "busy": true}
                ]),
            ),
        )],
    );
    assert_eq!(full.free, Some(Vec::new()));
    let incomplete = Day::collect(
        bounds,
        vec![(
            space("A"),
            reply(
                "busy",
                false,
                false,
                json!([
                    {"kind": "event", "title": "", "start": "недоступно", "busy": true}
                ]),
            ),
        )],
    );
    assert_eq!(incomplete.missing, ["A"]);
    assert!(incomplete.free.is_none());
    let server_partial = Day::collect(
        bounds,
        vec![(space("A"), reply("details", false, true, json!([])))],
    );
    assert!(server_partial.free.is_none());
}

#[test]
fn coincident_reserve_keeps_its_own_space_without_linking_to_the_event() {
    let bounds = Interval::day(date(), &TimeZone::UTC);
    let day = Day::collect(
        bounds,
        vec![
            (
                space("A"),
                reply(
                    "details",
                    false,
                    false,
                    json!([
                        {"kind": "event", "title": "Встреча", "start": "2026-12-27T08:00:00Z", "end": "2026-12-27T09:00:00Z", "busy": true}
                    ]),
                ),
            ),
            (
                space("B"),
                reply(
                    "details",
                    false,
                    false,
                    json!([
                        {"kind": "event", "title": "Занято · ABCD", "start": "2026-12-27T08:00:00Z", "end": "2026-12-27T09:00:00Z", "busy": true, "technical": true},
                        {"kind": "event", "title": "Занято · DEAB", "start": "2026-12-27T10:00:00Z", "end": "2026-12-27T11:00:00Z", "busy": true, "technical": true}
                    ]),
                ),
            ),
        ],
    );
    let rows = day
        .rows
        .iter()
        .map(|row| (row.space.name.as_str(), row.title.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("A", "Встреча"),
            ("B", "Резерв времени"),
            ("B", "Резерв времени")
        ]
    );
    assert_eq!(day.free.unwrap().len(), 3);
}

#[test]
fn midnight_bounds_follow_daylight_saving_changes() {
    let zone = TimeZone::get("America/New_York").unwrap();
    let spring = Interval::day("2026-03-08".parse().unwrap(), &zone).unwrap();
    let fall = Interval::day("2026-11-01".parse().unwrap(), &zone).unwrap();
    assert_eq!(spring.start.duration_until(spring.end).as_secs(), 23 * 3600);
    assert_eq!(fall.start.duration_until(fall.end).as_secs(), 25 * 3600);
}
