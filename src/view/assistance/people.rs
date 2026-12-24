//! Suggestions are scoped to one address fragment and one Exchange account.
use super::*;
use gpui_kit::component::input::InputEvent;
use std::ops::Range;

const ATTENDEES: &str = "calendar-event/attendees";
const COMPARE: &str = "proposal/compare";
#[derive(Default)]
pub(super) struct Directory {
    active: Option<Lookup>,
    answer: Answer,
    loading: bool,
    choice: String,
    serial: u64,
}

#[derive(Clone, PartialEq, Debug)]
struct Lookup {
    key: String,
    account: String,
    value: String,
    part: Range<usize>,
}
impl Lookup {
    fn fragment(&self) -> &str {
        self.value[self.part.clone()].trim()
    }
    fn replace(&self, email: &str) -> String {
        let prefix = &self.value[..self.part.start];
        let suffix = &self.value[self.part.end..];
        let remaining = format!("{prefix}{}", suffix.trim_start_matches([',', ';']));
        if append_address(&remaining, email) == remaining {
            return remaining.trim_matches([',', ';', ' ']).to_owned();
        }
        format!(
            "{}{}{}{}",
            prefix,
            if prefix.is_empty() { "" } else { " " },
            email,
            suffix
        )
    }
}

// Commas inside quoted display names and addresses are not separators.
fn fragment(value: &str, at: usize) -> Range<usize> {
    let mut start = 0;
    let (mut quote, mut angle, mut escaped) = (false, false, false);
    for (i, ch) in value.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quote => escaped = true,
            '"' => quote = !quote,
            '<' if !quote => angle = true,
            '>' if !quote => angle = false,
            ',' | ';' if !quote && !angle => {
                if i >= at {
                    return start..i;
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    start..value.len()
}

#[derive(Clone, Default)]
pub(in crate::view) struct Guest {
    pub(in crate::view) name: String,
    pub(in crate::view) email: String,
    pub(in crate::view) slots: String,
}

pub(in crate::view) struct Comparison {
    pub(in crate::view) version: String,
    pub(in crate::view) day: String,
    pub(in crate::view) guests: Vec<Guest>,
    pub(in crate::view) extras: Vec<Guest>,
    pub(in crate::view) scroll: ListState,
    fetching: bool,
    pub(in crate::view) status: String,
    pub(in crate::view) loading: bool,
    account: String,
    event: String,
    serial: u64,
}

impl Desk {
    pub(in crate::view) fn cancel_people(&mut self) {
        let dir = &mut self.assist.directory;
        dir.active = None;
        dir.answer = Answer::default();
        dir.serial = dir.serial.wrapping_add(1);
    }
    fn directory_account(&self, key: &str) -> String {
        match key {
            COMPARE => self
                .assist
                .comparison
                .as_ref()
                .map(|p| p.account.clone())
                .unwrap_or_default(),
            ATTENDEES => self.assist.directory.choice.clone(),
            _ => self
                .values
                .get("mail-editor/account")
                .cloned()
                .unwrap_or_default(),
        }
    }
    pub(in crate::view) fn watch_people(
        &self,
        key: &str,
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            key,
            "mail-editor/to" | "mail-editor/cc" | "mail-editor/bcc" | ATTENDEES | COMPARE
        ) {
            return;
        }
        let key = key.to_owned();
        cx.subscribe(input, move |d, field, ev: &InputEvent, cx| {
            if d.inputs.get(&key) != Some(&field) {
                return;
            }
            match ev {
                InputEvent::Change => d.lookup(&key, cx),
                InputEvent::Focus
                    if d.assist
                        .directory
                        .active
                        .as_ref()
                        .is_some_and(|q| q.key != key) =>
                {
                    d.cancel_people();
                    cx.notify()
                }
                _ => {}
            }
        })
        .detach()
    }
    fn lookup(&mut self, key: &str, cx: &mut Context<Self>) {
        self.cancel_people();
        cx.notify();
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(field) = self.inputs.get(key).cloned() else {
            return;
        };
        let value = field.read(cx).value().to_string();
        let part = fragment(&value, field.read(cx).cursor());
        let search = Lookup {
            key: key.into(),
            account: self.directory_account(key),
            value,
            part,
        };
        let query = search.fragment();
        if query.chars().count() < 2
            || query.len() > 320
            || query.contains(['<', '>', '\n', '\r'])
            || (key != ATTENDEES && search.account.is_empty())
        {
            return;
        }
        let req = Question {
            op: "people".into(),
            account: search.account.clone(),
            screen: if key == ATTENDEES {
                "calendar-event".into()
            } else {
                String::new()
            },
            query: query.into(),
            ..Default::default()
        };
        let d = &mut self.assist.directory;
        d.active = Some(search.clone());
        d.loading = true;
        let serial = d.serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(270))
                .await;
            let current = |d: &Desk, cx: &App| {
                let state = &d.assist.directory;
                state.serial == serial
                    && state.active.as_ref() == Some(&search)
                    && d.directory_account(&search.key) == search.account
                    && d.inputs.get(&search.key) == Some(&field)
                    && field.read(cx).value().as_ref() == search.value
            };
            if !this.update(cx, |d, cx| current(d, cx)).unwrap_or(false) {
                return;
            }
            let answer = cx
                .background_executor()
                .spawn(async move { client.assist::<Answer>(&req) })
                .await;
            let _ = this.update(cx, |d, cx| {
                if !current(d, cx) {
                    return;
                }
                let state = &mut d.assist.directory;
                state.loading = false;
                state.answer = answer.unwrap_or_else(|_| Answer {
                    status: "Справочник Exchange недоступен".into(),
                    ..Default::default()
                });
                cx.notify()
            });
        })
        .detach();
    }

    pub(in crate::view) fn people_menu(
        &self,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dir = &self.assist.directory;
        let q = dir.active.as_ref()?;
        if q.key != key
            || self.directory_account(key) != q.account
            || self.inputs.get(key)?.read(cx).value().as_ref() != q.value
        {
            return None;
        }
        let mut menu = v_flex()
            .w_full()
            .min_w(px(0.))
            .rounded(px(7.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .overflow_hidden();
        let msg = if dir.loading {
            "Поиск в Exchange…"
        } else {
            &dir.answer.status
        };
        let title = if msg.is_empty() {
            if q.account.is_empty() {
                "Справочник Exchange"
            } else {
                &q.account
            }
        } else {
            msg
        };
        menu = menu.child(
            h_flex()
                .items_center()
                .pl(px(8.))
                .gap(px(4.))
                .child(
                    text(title, 11., pal::MUTED)
                        .flex_1()
                        .min_w(px(0.))
                        .line_clamp(2),
                )
                .when(key == ATTENDEES && !q.account.is_empty(), |r| {
                    r.child(
                        Button::new("other-directory")
                            .ghost()
                            .small()
                            .label("Сменить")
                            .accessibility_label("Сменить справочник Exchange")
                            .on_click(cx.listener(|d, _, _, cx| {
                                d.assist.directory.choice.clear();
                                d.lookup(ATTENDEES, cx)
                            })),
                    )
                })
                .child(
                    Button::new(eid(format!("close-{key}")))
                        .ghost()
                        .small()
                        .label("×")
                        .accessibility_label("Закрыть подсказки")
                        .on_click(cx.listener(|d, _, _, cx| {
                            d.cancel_people();
                            cx.notify()
                        })),
                ),
        );
        let mut rows = v_flex()
            .id(eid(format!("contacts-{key}")))
            .max_h(px(164.))
            .overflow_y_scroll();
        if dir.answer.accounts.len() > 1 {
            for (i, name) in dir.answer.accounts.iter().enumerate() {
                let name = name.clone();
                rows = rows.child(
                    Button::new(eid(format!("pick-box-{i}")))
                        .ghost()
                        .small()
                        .label(s(&name))
                        .on_click(cx.listener(move |d, _, _, cx| {
                            d.assist.directory.choice = name.clone();
                            d.lookup(ATTENDEES, cx)
                        })),
                );
            }
        }
        for (i, item) in dir.answer.sources.iter().enumerate() {
            let email = item.email.clone();
            let name = if item.title.is_empty() {
                &item.email
            } else {
                &item.title
            };
            let sel = q.clone();
            let person = name.clone();
            rows = rows.child(
                v_flex()
                    .id(eid(format!("contact-{key}-{i}")))
                    .flex_none()
                    .px(px(9.))
                    .py(px(4.))
                    .cursor_pointer()
                    .hover(|row| row.bg(c(pal::SURFACE)))
                    .child(text(name, 13., pal::TEXT).truncate())
                    .child(text(&item.email, 11., pal::MUTED).truncate())
                    .on_click(cx.listener(move |d, _, w, cx| {
                        if d.assist.directory.active.as_ref() != Some(&sel)
                            || d.directory_account(&sel.key) != sel.account
                        {
                            return;
                        }
                        let Some(field) = d.inputs.get(&sel.key).cloned() else {
                            return;
                        };
                        if field.read(cx).value().as_ref() != sel.value {
                            return;
                        }
                        d.cancel_people();
                        let next = if sel.key == COMPARE {
                            d.compare_extra(&email, Some(&person), cx);
                            String::new()
                        } else {
                            sel.replace(&email)
                        };
                        field.update(cx, |f, cx| {
                            f.set_value(next, w, cx);
                            f.focus(w, cx)
                        });
                        cx.notify()
                    })),
            );
        }
        Some(menu.child(rows).into_any_element())
    }
    pub(in crate::view) fn toggle_comparison(
        &mut self,
        version: &str,
        event: &str,
        account: &str,
        day: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_people();
        self.inputs.remove(COMPARE);
        if self
            .assist
            .comparison
            .take()
            .is_some_and(|p| p.version == version && p.day == day)
        {
            cx.notify();
            return;
        }
        let input =
            cx.new(|cx| InputState::new(w, cx).placeholder("Добавить коллегу для сравнения"));
        self.watch_people(COMPARE, &input, cx);
        self.inputs.insert(COMPARE.into(), input);
        let scroll = ListState::new(0, ListAlignment::Top, px(44.));
        let owner = cx.weak_entity();
        scroll.set_scroll_handler(move |_, _, cx| {
            let _ = owner.update(cx, |_, cx| cx.notify());
        });
        self.assist.comparison = Some(Comparison {
            version: version.into(),
            event: event.into(),
            day: day.into(),
            account: account.into(),
            guests: Vec::new(),
            extras: Vec::new(),
            scroll,
            fetching: false,
            loading: false,
            status: String::new(),
            serial: 0,
        });
        self.refresh_comparison(cx)
    }
    pub(in crate::view) fn compare_extra(
        &mut self,
        email: &str,
        name: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.assist.comparison else {
            return;
        };
        if let Some(name) = name {
            if let Some(i) = p
                .guests
                .iter()
                .position(|e| e.email.eq_ignore_ascii_case(email))
            {
                p.scroll.scroll_to_reveal_item(i);
                cx.notify();
                return;
            }
            if p.extras.iter().any(|e| e.email.eq_ignore_ascii_case(email)) {
                return;
            }
            if p.guests.len() >= 100 || p.extras.len() >= 100 {
                p.status = "Можно сравнить до 100 календарей.".into();
                cx.notify();
                return;
            }
            let guest = Guest {
                name: name.to_string(),
                email: email.to_string(),
                slots: String::new(),
            };
            p.extras.push(guest.clone());
            if !p.loading && !p.guests.is_empty() && p.status.is_empty() {
                self.fetch_schedule(Some(guest), cx);
                return;
            }
        } else {
            p.extras.retain(|e| !e.email.eq_ignore_ascii_case(email));
            p.guests.retain(|e| !e.email.eq_ignore_ascii_case(email));
            p.scroll.reset_with_uniform_height(p.guests.len(), px(44.));
            if !p.loading {
                cx.notify();
                return;
            }
        }
        self.refresh_comparison(cx)
    }
    pub(in crate::view) fn compare_day(
        &mut self,
        version: &str,
        day: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(p) = &mut self.assist.comparison
            && p.version == version
            && p.day != day
        {
            p.day = day.into();
            self.refresh_comparison(cx)
        }
    }
    pub(in crate::view) fn refresh_comparison(&mut self, cx: &mut Context<Self>) {
        self.fetch_schedule(None, cx)
    }
    // One active fetch per open comparison. While Exchange is responding,
    // collapse further navigation into a single request for the final day.
    fn fetch_schedule(&mut self, extra: Option<Guest>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(field) = self.inputs.get(COMPARE).cloned() else {
            return;
        };
        let Some(p) = &mut self.assist.comparison else {
            return;
        };
        p.loading = true;
        if extra.is_none() {
            p.guests.clear()
        }
        p.status.clear();
        p.serial += 1;
        let serial = p.serial;
        cx.notify();
        if p.fetching {
            return;
        }
        p.fetching = true;
        let only = extra.is_some();
        let people = extra
            .as_ref()
            .map(std::slice::from_ref)
            .unwrap_or(p.extras.as_slice());
        let req = Question {
            op: "schedule".into(),
            account: p.account.clone(),
            day: p.day.clone(),
            fields: HashMap::from([
                ("version".into(), p.version.clone()),
                ("event".into(), p.event.clone()),
                ("extra_only".into(), only.to_string()),
            ]),
            events: people
                .iter()
                .map(|g| Item {
                    title: g.name.clone(),
                    email: g.email.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let current = this
                .update(cx, |d, cx| {
                    if d.inputs.get(COMPARE) != Some(&field) {
                        return false;
                    }
                    let Some(p) = &mut d.assist.comparison else {
                        return false;
                    };
                    if p.serial != serial {
                        p.fetching = false;
                        d.refresh_comparison(cx);
                        return false;
                    }
                    true
                })
                .unwrap_or(false);
            if !current {
                return;
            }
            let answer = cx
                .background_executor()
                .spawn(async move { client.assist::<Answer>(&req) })
                .await;
            let _ = this.update(cx, |d, cx| {
                if d.inputs.get(COMPARE) != Some(&field) {
                    return;
                }
                let Some(p) = &mut d.assist.comparison else {
                    return;
                };
                p.fetching = false;
                if p.serial != serial {
                    d.refresh_comparison(cx);
                    return;
                }
                p.loading = false;
                match answer {
                    Ok(a) => {
                        p.status = a.status;
                        p.guests.extend(a.sources.into_iter().map(|item| Guest {
                            name: item.title,
                            email: item.email,
                            slots: item.slots,
                        }));
                    }
                    Err(_) => p.status = "Нет данных о занятости. Повторите запрос.".into(),
                }
                let mut top = p.scroll.logical_scroll_top();
                p.scroll.reset_with_uniform_height(p.guests.len(), px(44.));
                let last = p.guests.len().saturating_sub(4);
                top.item_ix = if only { last } else { top.item_ix.min(last) };
                top.offset_in_item = px(0.);
                p.scroll.scroll_to(top);
                cx.notify()
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::{Lookup, fragment};
    fn choose(value: &str, at: usize) -> String {
        let q = Lookup {
            value: value.into(),
            part: fragment(value, at),
            account: "work".into(),
            key: "mail-editor/to".into(),
        };
        q.replace("ivan@example.com")
    }
    #[test]
    fn addresses_keep_neighbours_and_remove_duplicates() {
        assert_eq!(choose("iva", 3), "ivan@example.com");
        let s = "\"Иванов, Илья\" <a@example.org>, ив; end@example.org";
        assert_eq!(
            choose(s, s.find("ив;").unwrap() + 2),
            "\"Иванов, Илья\" <a@example.org>, ivan@example.com; end@example.org"
        );
        assert_eq!(choose("IVAN@example.com, iv", 20), "IVAN@example.com");
        assert_eq!(
            choose("iv, Ivan <ivan@example.com>", 2),
            "Ivan <ivan@example.com>"
        );
    }
}
