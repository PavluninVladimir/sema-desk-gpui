use super::*;
use crate::view::assistance::Guest;

// Exchange codes are not an ordered severity scale. In particular a missing
// quarter must never turn a proposed interval into a green one.
fn slot(guest: &Guest, minute: i32) -> u8 {
    if guest.slots.len() != 96 || !(0..1440).contains(&minute) {
        return b'4';
    }
    match guest.slots.as_bytes()[minute as usize / 15] {
        x @ b'0'..=b'3' => x,
        _ => b'4',
    }
}
fn state(guest: &Guest, span: Span) -> u8 {
    (span.start / 15 * 15..span.end)
        .step_by(15)
        .map(|t| slot(guest, t))
        .max()
        .unwrap_or(b'4')
}
fn key(code: u8) -> (&'static str, u32) {
    match code {
        b'0' => ("Свободно", pal::OK),
        b'1' => ("Возможно", pal::ACCENT),
        b'2' => ("Занято", pal::ALERT),
        b'3' => ("Вне офиса", pal::ALERT),
        _ => ("Нет данных", pal::MUTED),
    }
}
fn track(guest: &Guest, axis: Span, span: Span) -> Div {
    let pos = |n: i32| relative(n as f32 / axis.len() as f32);
    let mut lane = div()
        .relative()
        .w_full()
        .h(px(15.))
        .rounded(px(4.))
        .overflow_hidden()
        .bg(c(pal::SURFACE));
    let mut t = axis.start;
    while t < axis.end {
        let start = t;
        let code = slot(guest, t);
        t += 15;
        while t < axis.end && slot(guest, t) == code {
            t += 15
        }
        if code != b'0' {
            lane = lane.child(
                div()
                    .absolute()
                    .left(pos(start - axis.start))
                    .w(pos(t - start))
                    .top_0()
                    .h_full()
                    .bg(c(key(code).1))
                    .opacity(if code == b'4' { 0.25 } else { 0.65 }),
            );
        }
    }
    for hour in (axis.start + 60..axis.end).step_by(60) {
        lane = lane.child(
            div()
                .absolute()
                .left(pos(hour - axis.start))
                .top_0()
                .h_full()
                .w(px(1.))
                .bg(c(pal::BORDER)),
        );
    }
    lane.child(
        div()
            .absolute()
            .left(pos(span.start - axis.start))
            .w(pos(span.len()))
            .top_0()
            .h_full()
            .rounded(px(3.))
            .border_2()
            .border_color(c(pal::ACCENT)),
    )
}

pub(super) fn include_busy(guests: &[Guest], axis: Span, busy: &mut Vec<Span>) {
    for t in (axis.start..axis.end).step_by(15) {
        if guests.iter().any(|g| slot(g, t) != b'0') {
            busy.push(Span {
                start: t,
                end: t + 15,
            });
        }
    }
}

impl Desk {
    pub(super) fn colleagues(
        &self,
        e: &dsl::Component,
        event: &str,
        draft: &Draft,
        axis: Span,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(account) = e.role.strip_prefix("ews:") else {
            return div().into_any_element();
        };
        let group = self
            .assist
            .comparison
            .as_ref()
            .filter(|g| g.version == e.id && g.day == draft.date);
        let (version, id, mailbox, day) = (
            e.id.clone(),
            event.to_owned(),
            account.to_string(),
            draft.date.clone(),
        );
        let mut col = v_flex().w_full().min_w(px(0.)).gap(px(5.));
        let toggle = group
            .map(|p| {
                if p.loading {
                    "Скрыть занятость".to_string()
                } else {
                    format!("Скрыть занятость · {}", p.guests.len())
                }
            })
            .unwrap_or_else(|| "Занятость участников".to_owned());
        let button = Button::new("compare-calendars")
            .small()
            .ghost()
            .flex_1()
            .label(toggle)
            .on_click(cx.listener(move |d, _, win, cx| {
                d.toggle_comparison(&version, &id, &mailbox, &day, win, cx)
            }));
        let Some(p) = group else {
            return button.outline().w_full().into_any_element();
        };
        col = col.child(
            h_flex().gap(px(4.)).items_center().child(button).child(
                Button::new("reload-colleagues")
                    .ghost()
                    .small()
                    .label("↻")
                    .accessibility_label("Обновить занятость")
                    .disabled(p.loading)
                    .on_click(cx.listener(|d, _, _, cx| d.refresh_comparison(cx))),
            ),
        );
        if p.loading {
            let rows = p.scroll.item_count().min(4);
            let height = if rows == 0 {
                24.
            } else {
                rows as f32 * 44. + if rows == 4 { 50. } else { 22. }
            };
            col = col.child(
                v_flex()
                    .h(px(height))
                    .justify_center()
                    .items_center()
                    .child(text("Проверяю календари…", 12., pal::MUTED)),
            );
        } else {
            if !p.status.is_empty() {
                col = col.child(text(&p.status, 11., pal::MUTED))
            }
            if !p.guests.is_empty() {
                let span = draft.span;
                let owner = cx.weak_entity();
                let count = p.guests.len();
                let list = gpui_kit::list(p.scroll.clone(), move |i, _, cx| {
                    owner
                        .update(cx, |d, cx| {
                            let Some(p) = d.assist.comparison.as_ref() else {
                                return div().into_any_element();
                            };
                            let Some(g) = p.guests.get(i) else {
                                return div().into_any_element();
                            };
                            let (label, color) = key(state(g, span));
                            let mut line = h_flex()
                                .items_center()
                                .w_full()
                                .gap(px(5.))
                                .child(
                                    text(&g.name, 12., pal::TEXT)
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate(),
                                )
                                .child(text(label, 11., color).flex_none());
                            if p.extras
                                .iter()
                                .any(|e| e.email.eq_ignore_ascii_case(&g.email))
                            {
                                let address = g.email.clone();
                                line = line.child(
                                    Button::new(eid(format!("remove-guest-{i}")))
                                        .small()
                                        .ghost()
                                        .label("×")
                                        .accessibility_label("Убрать из сравнения")
                                        .on_click(cx.listener(move |d, _, _, cx| {
                                            d.compare_extra(&address, None, cx)
                                        })),
                                );
                            }
                            let email = g.email.clone();
                            v_flex()
                                .h(px(44.))
                                .w_full()
                                .id(eid(format!("schedule-{i}")))
                                .gap(px(2.))
                                .flex_none()
                                .tooltip(move |w, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(email.clone())
                                        .build(w, cx)
                                })
                                .child(line)
                                .child(track(g, axis, span))
                                .into_any_element()
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .w_full()
                .h(px(count.min(4) as f32 * 44.))
                .flex_none();
                col = col.child(
                    div()
                        .w_full()
                        .child(list)
                        .when(count > 4, |r| r.on_scroll(|_, _, cx| cx.stop_propagation())),
                );
                if count > 4 {
                    let start = p.scroll.logical_scroll_top().item_ix.min(count - 4);
                    let mut pages = h_flex().items_center().justify_between();
                    for forward in [false, true] {
                        let scroll = p.scroll.clone();
                        pages = pages.child(
                            Button::new(if forward {
                                "next-guests"
                            } else {
                                "prior-guests"
                            })
                            .small()
                            .ghost()
                            .accessibility_label(if forward {
                                "Следующие участники"
                            } else {
                                "Предыдущие участники"
                            })
                            .label(if forward { "›" } else { "‹" })
                            .disabled(if forward {
                                start + 4 >= count
                            } else {
                                start == 0
                            })
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    let mut top = scroll.logical_scroll_top();
                                    top.item_ix = if forward {
                                        (top.item_ix + 4).min(count - 4)
                                    } else {
                                        top.item_ix.saturating_sub(4)
                                    };
                                    top.offset_in_item = px(0.);
                                    scroll.scroll_to(top);
                                    cx.notify()
                                },
                            )),
                        );
                        if !forward {
                            pages = pages.child(text(
                                &format!("{}–{} из {count}", start + 1, start + 4),
                                11.,
                                pal::MUTED,
                            ))
                        }
                    }
                    col = col.child(pages);
                }
                col = col.child(
                    h_flex()
                        .gap(px(5.))
                        .items_center()
                        .flex_wrap()
                        .child(dot(pal::ALERT))
                        .child(text("Занято", 10., pal::MUTED))
                        .child(dot(pal::ACCENT))
                        .child(text("Возможно", 10., pal::MUTED))
                        .child(dot(pal::MUTED))
                        .child(text("Нет данных", 10., pal::MUTED)),
                );
            }
        }
        if let Some(input) = self.inputs.get("proposal/compare") {
            col = col
                .child(Input::new(input).small())
                .children(self.people_menu("proposal/compare", cx));
        }
        col.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Guest, Span, slot, state};
    #[test]
    fn forty_calendars_only_allow_a_fully_known_window() {
        let mut guests = vec![
            Guest {
                slots: "0".repeat(96),
                ..Default::default()
            };
            40
        ];
        guests[39].slots.replace_range(40..44, "2222");
        guests[32].slots.replace_range(44..48, "4444");
        let axis = Span {
            start: 600,
            end: 780,
        };
        let stamp = Span {
            start: 600,
            end: 660,
        };
        let mut busy = Vec::new();
        super::include_busy(&guests, axis, &mut busy);
        assert_eq!(
            stamp.nearest(axis, &busy, 0),
            Some(Span {
                start: 720,
                end: 780
            })
        );
        guests[18].slots.clear();
        super::include_busy(&guests, axis, &mut busy);
        assert!(stamp.nearest(axis, &busy, 0).is_none());
    }
    #[test]
    fn edges_partial_quarters_and_unknown_rights() {
        let mut g = Guest {
            slots: "0".repeat(96),
            ..Default::default()
        };
        g.slots.replace_range(40..43, "124");
        assert_eq!(
            state(
                &g,
                Span {
                    start: 540,
                    end: 600
                }
            ),
            b'0'
        );
        assert_eq!(
            state(
                &g,
                Span {
                    start: 599,
                    end: 601
                }
            ),
            b'1'
        );
        assert_eq!(
            state(
                &g,
                Span {
                    start: 600,
                    end: 630
                }
            ),
            b'2'
        );
        assert_eq!(
            state(
                &g,
                Span {
                    start: 600,
                    end: 631
                }
            ),
            b'4'
        );
        g.slots.pop();
        assert_eq!(slot(&g, 450), b'4');
    }
}
