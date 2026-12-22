//! Quick entry only prepares a local draft. Saving always goes through calendar-event.
use super::*;
use jiff::{ToSpan, civil::Date};

pub(super) struct Entry {
    pub(super) target: String,
    title: String,
    place: String,
}
fn parse(input: &str, chosen: Date, today: Date) -> Option<Entry> {
    // Treat a quoted suffix as a venue only when it follows an explicit time.
    // Otherwise the quoted text can be part of the title.
    if let Some((head, quoted)) = input.trim().rsplit_once(" в «")
        && let Some(place) = quoted.strip_suffix('»')
        && !place.trim().is_empty()
        && !place.contains(['«', '»'])
        && let Some(mut entry) = parse_when(head, chosen, today)
        && entry.target.contains('T')
    {
        entry.place = place.trim().to_owned();
        return Some(entry);
    }
    parse_when(input, chosen, today)
}
fn parse_when(input: &str, chosen: Date, today: Date) -> Option<Entry> {
    let mut words: Vec<&str> = input.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut day = chosen;
    let mut clock = String::new();
    let last = words.last().copied()?;
    if words.len() > 1
        && (last.contains(':') || (words.len() > 2 && words[words.len() - 2].to_lowercase() == "в"))
    {
        let value = if last.len() <= 2 {
            format!("{last}:00")
        } else {
            last.to_owned()
        };
        if let Some(t) = calendar::minutes(&value).filter(|v| *v < 1440) {
            clock = format!("T{:02}:{:02}", t / 60, t % 60);
            words.pop();
            if words.last().is_some_and(|s| s.to_lowercase() == "в") {
                words.pop();
            }
        }
    }
    if words.len() > 1 {
        let token = words.last()?.trim_end_matches(',').to_lowercase();
        let weekdays = [
            "понедельник",
            "вторник",
            "среду",
            "четверг",
            "пятницу",
            "субботу",
            "воскресенье",
        ];
        let prefix = words[words.len() - 2].to_lowercase();
        let weekday = weekdays.iter().position(|&w| w == token);
        let delta = match token.as_str() {
            "сегодня" => Some(0),
            "завтра" => Some(1),
            "послезавтра" => Some(2),
            _ if words.len() > 2 && matches!(prefix.as_str(), "в" | "во") => {
                weekday.map(|idx| {
                    (idx as i32 + 1 - i32::from(today.weekday().to_monday_one_offset()))
                        .rem_euclid(7)
                })
            }
            _ => None,
        };
        if let Some(delta) = delta {
            day = today.checked_add(delta.days()).ok()?;
            words.pop();
            if weekday.is_some() {
                words.pop();
            }
        }
    }
    let title = words.join(" ").trim_end_matches(',').to_owned();
    if title.is_empty() {
        return None;
    }
    Some(Entry {
        target: format!("calendar:new~{day}{clock}"),
        title,
        place: String::new(),
    })
}

impl Desk {
    pub(super) fn focus_quick_entry(&self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(input) = &self.quick_input
            && self.doc.as_ref().is_some_and(|doc| {
                doc.components
                    .iter()
                    .any(|c| matches!(c.style.as_str(), "calendar-hours" | "calendar-month"))
                    && calendar::navigation(doc).is_some_and(|nav| nav.children.len() == 3)
            })
        {
            win.focus(&input.read(cx).focus_handle(cx), cx);
            return true;
        }
        false
    }
    pub(super) fn quick_bar(&self, nav: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let Some(input) = &self.quick_input else {
            return div().into_any_element();
        };
        let day = nav.id.clone();
        h_flex()
            .w_full()
            .gap(px(7.))
            .items_center()
            .pt(px(8.))
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .child(Input::new(input).small())
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, win, cx| {
                        if ev.keystroke.key == "enter" {
                            this.quick_open(&day, cx);
                            cx.stop_propagation()
                        } else if ev.keystroke.key == "escape" {
                            this.quick_input = None;
                            win.focus(&this.workspace_focus, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })),
            )
            .child(
                Button::new("quick-entry")
                    .small()
                    .outline()
                    .label("Подробнее")
                    .disabled(self.busy)
                    .tooltip("Проверить поля события")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let Some(day) = this
                            .doc
                            .as_deref()
                            .and_then(calendar::navigation)
                            .map(|nav| nav.id.clone())
                        else {
                            return;
                        };
                        this.quick_open(&day, cx);
                    })),
            )
            .into_any_element()
    }
    fn quick_open(&mut self, day: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Ok(date) = day.parse::<Date>() else {
            return;
        };
        let Some(input) = &self.quick_input else {
            return;
        };
        let value = input.read(cx).value().to_string();
        let Some(entry) = parse(&value, date, jiff::ZonedDateTime::now().date()) else {
            self.navigate(format!("calendar:new~{day}"), cx);
            return;
        };
        let target = entry.target.clone();
        self.quick_pending = Some(entry);
        self.navigate(target, cx);
    }
    pub(super) fn fill_quick_entry(&mut self, screen: &str, doc: &mut dsl::Document) {
        if fill(&mut self.quick_pending, screen, doc) {
            self.quick_input = None;
        }
    }
}
fn fill(pending: &mut Option<Entry>, screen: &str, doc: &mut dsl::Document) -> bool {
    if !pending.as_ref().is_some_and(|e| e.target == screen) {
        return false;
    }
    if let Some(form) = doc.components.iter_mut().find(|c| c.id == "calendar-event")
        && let Some(title) = form
            .fields
            .iter_mut()
            .find(|f| f.name == "title" && f.value.is_empty())
        && let Some(entry) = pending.take()
    {
        title.value = entry.title;
        if !entry.place.is_empty() {
            if let Some(field) = form
                .fields
                .iter_mut()
                .find(|f| f.name == "place" && f.value.is_empty())
            {
                field.value = entry.place;
            } else if let Some(title) = form.fields.iter_mut().find(|f| f.name == "title") {
                title.value.push_str(&format!(" в «{}»", entry.place));
            }
        }
        return true;
    }
    false
}
#[cfg(test)]
mod tests {
    use super::{dsl, fill, parse};
    #[test]
    fn only_a_matching_unsaved_form_receives_the_draft_once() {
        let date = "2026-12-22".parse().unwrap();
        let mut pending = parse("Обед завтра в 13", date, date);
        let mut doc = dsl::Document {
            components: vec![dsl::Component {
                id: "calendar-event".into(),
                fields: vec![dsl::Field {
                    name: "title".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!fill(&mut pending, "calendar:new~2026-12-25", &mut doc));
        assert!(fill(
            &mut pending,
            "calendar:new~2026-12-23T13:00",
            &mut doc
        ));
        assert_eq!(doc.components[0].fields[0].value, "Обед");
        assert!(doc.components[0].submit.is_none());
        assert!(!fill(
            &mut pending,
            "calendar:new~2026-12-23T13:00",
            &mut doc
        ));
    }
    #[test]
    fn venue_from_a_timed_phrase_stays_local_and_never_invites_a_guest() {
        let d = "2026-12-22".parse().unwrap();
        let mut pending = parse("Обед с Ильёй в субботу в 13 в «Пеликане»", d, d);
        let mut doc = dsl::Document {
            components: vec![dsl::Component {
                id: "calendar-event".into(),
                fields: ["title", "place", "guests"]
                    .map(|name| dsl::Field {
                        name: name.into(),
                        ..Default::default()
                    })
                    .to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(fill(
            &mut pending,
            "calendar:new~2026-12-26T13:00",
            &mut doc
        ));
        let fields = &doc.components[0].fields;
        assert_eq!(fields[0].value, "Обед с Ильёй");
        assert_eq!(fields[1].value, "Пеликане");
        assert_eq!(fields[2].value, "");
        let p = parse("Работа в «Проекте»", d, d).unwrap();
        assert_eq!(p.title, "Работа в «Проекте»");
        assert!(p.place.is_empty());
    }
    #[test]
    fn draft_has_a_local_title_and_only_dates_in_the_route() {
        let d = "2026-12-22".parse().unwrap();
        let p = parse("Обед с Ильёй в субботу в 13", d, d).unwrap();
        assert_eq!(p.target, "calendar:new~2026-12-26T13:00");
        assert_eq!(p.title, "Обед с Ильёй");
        let p = parse("Созвон завтра в 09:45", d, d).unwrap();
        assert_eq!(p.target, "calendar:new~2026-12-23T09:45");
        assert_eq!(parse("Контракт 13", d, d).unwrap().title, "Контракт 13");
        assert_eq!(
            parse("Встреча в 25:80", d, d).unwrap().title,
            "Встреча в 25:80"
        );
        assert!(parse("  ", d, d).is_none());
    }
}
