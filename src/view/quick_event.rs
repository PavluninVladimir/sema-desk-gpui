//! Quick entry only prepares a local draft. Saving always goes through calendar-event.
use super::*;
use jiff::{ToSpan, civil::Date};

pub(super) struct Entry {
    pub(super) target: String,
    title: String,
}
fn parse(input: &str, chosen: Date, today: Date) -> Option<Entry> {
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
    })
}

impl Desk {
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
                            .as_ref()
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
    if let Some(title) = doc
        .components
        .iter_mut()
        .find(|c| c.id == "calendar-event")
        .and_then(|c| {
            c.fields
                .iter_mut()
                .find(|f| f.name == "title" && f.value.is_empty())
        })
        && let Some(entry) = pending.take()
    {
        title.value = entry.title;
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
