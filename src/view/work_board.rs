use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

#[derive(Clone)]
struct TaskDrag {
    title: String,
    moves: Vec<dsl::Action>,
    screen: String,
}

struct TaskPreview(String);
impl Render for TaskPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(c(pal::CARD))
            .rounded(px(8.))
            .p(px(12.))
            .child(text(&self.0, 14., pal::TEXT))
    }
}

// A section may carry controls of its own. Fall back to the generic renderer
// whenever the compact list would hide them.
pub(super) fn is_work_list(group: &dsl::Component) -> bool {
    !group.children.is_empty()
        && group.style.is_empty()
        && group.actions.is_empty()
        && group.lazy.is_empty()
        && group.caption.is_empty()
        && group.badge.is_empty()
        && group.subtitle.is_empty()
        && group.text.is_empty()
        && !group.collapsed
        && group.children.iter().all(|card| {
            card.kind == "section"
                && card.style == "work-card"
                && card.actions.is_empty()
                && card.children.iter().all(|c| c.kind == "button")
        })
}

fn metadata(caption: &str, group: &str) -> String {
    let mut fields = Vec::new();
    for (index, part) in caption.split('·').map(str::trim).enumerate() {
        if part.is_empty() || (part == group && (index == 1 || index >= 3)) {
            continue;
        }
        let label = if index >= 3 {
            task_list::task_date(part)
        } else {
            part.to_owned()
        };
        if !fields.contains(&label) {
            fields.push(label);
        }
    }
    fields.join("  ·  ")
}

impl Desk {
    pub(super) fn work_list(
        &self,
        group: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut list = v_flex().w_full().min_w_0().flex_none();
        if !group.title.is_empty() {
            list = list.child(
                h_flex()
                    .items_center()
                    .gap(px(10.))
                    .pt(px(9.))
                    .pb(px(6.))
                    .child(
                        text(&task_list::task_date(&group.title), 18., pal::TEXT)
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(text(&group.children.len().to_string(), 14., pal::MUTED)),
            );
        }
        for (i, card) in group.children.iter().enumerate() {
            list = list.child(self.board_card(card, &group.title, format!("{path}.{i}"), true, cx));
        }
        list.into_any_element()
    }

    fn board_card(
        &self,
        card: &dsl::Component,
        column: &str,
        key: String,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let actions = card
            .children
            .iter()
            .flat_map(|c| c.actions.iter().cloned())
            .collect::<Vec<_>>();
        let open = actions.iter().find(|a| a.action == "$goto").cloned();
        let drag = (!compact).then(|| TaskDrag {
            title: card.title.clone(),
            screen: self.screen.clone(),
            moves: actions.clone(),
        });
        let owner = cx.weak_entity();
        let screen = self.screen.clone();
        let more = Button::new(eid(format!("{key}.menu")))
            .small()
            .ghost()
            .label("•••")
            .tooltip("Действия с задачей")
            .accessibility_label(s(&format!("Действия · {}", card.title)))
            .disabled(self.busy || actions.is_empty())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for a in &actions {
                    let owner = owner.clone();
                    let screen = screen.clone();
                    let action = a.clone();
                    menu =
                        menu.item(PopupMenuItem::new(s(&a.label)).on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |d, cx| {
                                if !d.busy && d.screen == screen {
                                    d.run(action.clone(), HashMap::new(), false, win, cx)
                                }
                            });
                        }));
                }
                menu
            });
        let meta = metadata(&card.caption, column);
        let header = div()
            .id(eid(format!("{key}.open")))
            .min_w_0()
            .flex_1()
            .py(px(4.))
            .child(
                text(&card.title, 15., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.)),
            )
            .when(compact && !meta.is_empty(), |d| {
                d.child(text(&meta, 13., pal::MUTED).line_height(px(18.)).mt(px(2.)))
            })
            .when_some(open, |d, a| {
                d.cursor_pointer()
                    .hover(|d| d.underline())
                    .on_click(cx.listener(move |d, _, win, cx| {
                        if !d.busy {
                            d.run(a.clone(), HashMap::new(), false, win, cx)
                        }
                    }))
            });
        let Some(drag) = drag else {
            return h_flex()
                .id(eid(key))
                .w_full()
                .min_w_0()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(5.))
                .border_b_1()
                .border_color(c(pal::BORDER))
                .hover(|d| d.bg(c(pal::SUBTLE)))
                .child(header)
                .child(more)
                .into_any_element();
        };
        v_flex()
            .id(eid(key))
            .w_full()
            .min_w_0()
            .rounded(px(11.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::CARD))
            .px(px(13.))
            .pt(px(9.))
            .pb(px(13.))
            .gap(px(5.))
            .hover(|d| d.border_color(c(pal::ACCENT)))
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| TaskPreview(drag.title.clone()))
            })
            .child(
                h_flex()
                    .items_start()
                    .w_full()
                    .gap(px(5.))
                    .child(header)
                    .child(more),
            )
            .when(!meta.is_empty(), |d| {
                d.child(text(&meta, 13., pal::MUTED).line_height(px(17.)))
            })
            .into_any_element()
    }

    pub(super) fn work_board(
        &self,
        board: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = h_flex().items_start().w_full().gap(px(8.));
        for (i, column) in board.children.iter().enumerate() {
            let action = format!("knowledge_{}", column.id);
            let mut list = v_flex()
                .id(eid(format!("{path}.{i}")))
                .flex_1()
                .min_w(px(0.))
                .min_h(px(180.))
                .gap(px(8.))
                .on_drop(cx.listener(move |this, drag: &TaskDrag, window, cx| {
                    if !this.busy
                        && this.screen == drag.screen
                        && let Some(a) = drag.moves.iter().find(|a| a.action == action)
                    {
                        this.run(a.clone(), HashMap::new(), false, window, cx);
                    }
                }));
            let mut header = h_flex()
                .w_full()
                .gap(px(8.))
                .child(
                    text(&column.title, 15., pal::TEXT)
                        .font_family("Sema Wiki")
                        .font_weight(FontWeight::BOLD),
                )
                .child(text(&column.children.len().to_string(), 13., pal::MUTED).flex_1());
            if let Some(add) = column.actions.first() {
                let action = add.clone();
                header = header.child(
                    Button::new(eid(format!("{path}.{i}.add")))
                        .small()
                        .ghost()
                        .icon(Icon::default().path("icons/plus.svg").size(px(16.)))
                        .tooltip(s(&format!("{} · {}", add.label, column.title)))
                        .accessibility_label(s(&format!("Добавить задачу · {}", column.title)))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |d, _, w, cx| {
                            if !d.busy {
                                d.run(action.clone(), HashMap::new(), false, w, cx)
                            }
                        })),
                );
            }
            list = list.child(header);
            for (j, card) in column.children.iter().enumerate() {
                list = list.child(self.board_card(
                    card,
                    &column.title,
                    format!("{path}.{i}.{j}"),
                    false,
                    cx,
                ));
            }
            row = row.child(list);
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn list_only_for_homogeneous_work_cards() {
        use crate::dsl::Component;
        let mut group = Component::default();
        assert!(!super::is_work_list(&group));
        group.children.push(Component {
            kind: "section".into(),
            style: "work-card".into(),
            ..Default::default()
        });
        assert!(super::is_work_list(&group));
        group.children.push(Component::default());
        assert!(!super::is_work_list(&group));
    }
    #[test]
    fn grouped_deadlines_do_not_repeat() {
        assert_eq!(
            super::metadata("№ 3 · В работе ·  · 2026-12-30", "2026-12-30"),
            "№ 3  ·  В работе"
        );
        assert_eq!(
            super::metadata("№ 3 · В работе · Анна · Анна · ", "Задачи"),
            "№ 3  ·  В работе  ·  Анна"
        );
    }
    #[test]
    fn metadata_preserves_dates_assignees_and_cancelled_status() {
        assert_eq!(
            super::metadata("№ 4 · К выполнению ·  · 2026-12-30", "К выполнению"),
            "№ 4  ·  30 дек 2026"
        );
        assert_eq!(
            super::metadata("№ 2 · В работе · Мария · 2027-01-03", "В работе"),
            "№ 2  ·  Мария  ·  3 янв 2027"
        );
        assert_eq!(
            super::metadata("№ 5 · Отменено", "Готово"),
            "№ 5  ·  Отменено"
        );
    }
}
