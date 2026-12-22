//! Поля дат и времени. Снаружи остаются обычные значения UI-DSL.
use super::*;
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use jiff::civil::{Date, Weekday};

fn slots(can_end_at_midnight: bool, current: &str) -> Vec<String> {
    let mut list = (0..(96 + usize::from(can_end_at_midnight)))
        .map(|i| format!("{:02}:{:02}", i / 4, i % 4 * 15))
        .collect::<Vec<_>>();
    if current.len() == 5 && current.parse::<jiff::civil::Time>().is_ok() {
        if let Err(i) = list.binary_search_by(|t| t.as_str().cmp(current)) {
            list.insert(i, current.to_owned())
        }
    }
    list
}

impl Desk {
    pub(super) fn init_date(
        &mut self,
        key: String,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dates.contains_key(&key) {
            return;
        }
        let date = cx.new(|cx| {
            let mut field = DatePickerState::new(window, cx)
                .first_day_of_week(Weekday::Monday)
                .date_format("%d.%m.%Y");
            if let Ok(day) = value.parse::<Date>() {
                field.set_date(day, window, cx);
            }
            field
        });
        if key == "calendar-event/start_date" {
            self.values.insert(key.clone(), value.to_string());
            cx.subscribe_in(
                &date,
                window,
                |this, _, event: &DatePickerEvent, win, cx| {
                    let DatePickerEvent::Change(dt) = event;
                    let Some(day) = dt.start().map(|d| d.date()) else {
                        return;
                    };
                    let old = this
                        .values
                        .insert("calendar-event/start_date".into(), day.to_string());
                    if let Some(end) = this.dates.get("calendar-event/end_date") {
                        let last = end.read(cx).date().start();
                        if last.map(|d| d.to_string()) == old || last.is_none_or(|d| d < day) {
                            end.update(cx, |field, cx| field.set_date(day, win, cx));
                        }
                    }
                },
            )
            .detach();
        }
        self.dates.insert(key, date);
    }

    pub(super) fn date_control(&self, key: &str) -> AnyElement {
        let picker = DatePicker::new(&self.dates[key])
            .cleanable(!key.starts_with("calendar-event/"))
            .placeholder("Выберите дату");
        div().w(px(186.)).child(picker).into_any_element()
    }

    pub(super) fn time_control(
        &self,
        key: &str,
        label: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(input) = self.inputs.get(key).cloned() else {
            return div().into_any_element();
        };
        let current = input.read(cx).value().to_string();
        let incl_midnight = key.ends_with("_to");
        let text_input = div().w(px(82.)).child(Input::new(&input));
        let button = Button::new(eid(format!("time-{key}")))
            .outline()
            .icon(Icon::default().path("icons/clock.svg"))
            .tooltip(s(label))
            .accessibility_label(s(label))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.scrollable(true).max_h(px(252.));
                for time in slots(incl_midnight, &current) {
                    let target = input.clone();
                    menu = menu.item(
                        PopupMenuItem::new(s(&time))
                            .checked(time == current)
                            .on_click(move |_, win, cx| {
                                target
                                    .update(cx, |field, cx| field.set_value(time.clone(), win, cx))
                            }),
                    );
                }
                menu
            });
        h_flex()
            .gap(px(4.))
            .items_center()
            .child(text_input)
            .child(button)
            .into_any_element()
    }

    pub(super) fn event_row(
        &self,
        form: &str,
        f: &dsl::Field,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (caption, time, tip) = match f.name.as_str() {
            "start_date" => ("Начало", "start_time", "Выбрать время начала"),
            "end_date" => ("Окончание", "end_time", "Выбрать время окончания"),
            _ => return None,
        };
        let all_day = self
            .values
            .get(&Self::field_key(form, "all_day"))
            .is_some_and(|s| s == "true");
        let row = h_flex()
            .items_center()
            .gap(px(10.))
            .flex_wrap()
            .child(self.control(form, f, cx))
            .when(!all_day, |r| {
                r.child(self.time_control(&Self::field_key(form, time), tip, cx))
            });
        Some(
            h_flex()
                .items_center()
                .gap(px(16.))
                .pb(px(10.))
                .border_b_1()
                .border_color(c(pal::SUBTLE))
                .child(text(caption, 13., pal::MUTED).w(px(138.)).flex_none())
                .child(row.flex_1().min_w(px(0.)))
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn exact_minutes_are_selectable_and_24_only_ends_workday() {
        let list = super::slots(false, "08:37");
        assert_eq!(&list[34..37], ["08:30", "08:37", "08:45"]);
        assert_eq!(list.last().unwrap(), "23:45");
        assert_eq!(super::slots(true, "09:00").len(), 97);
        assert_eq!(super::slots(true, "").last().unwrap(), "24:00");
    }
}
