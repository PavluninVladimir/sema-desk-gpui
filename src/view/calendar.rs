//! Календарная секция UI-DSL. Каждую дату, пустую ячейку, метку и
//! разрешённый переход присылает сервер. Здесь только раскладка.
use super::*;
use gpui_kit::component::tooltip::Tooltip;

pub(super) fn columns(comp: &dsl::Component) -> Option<usize> {
    match comp.style.as_str() {
        "calendar-week" | "calendar-month" if comp.columns.len() == 7 => Some(7),
        _ => None,
    }
}

fn year_columns(width: Pixels) -> usize {
    if width >= px(810.) {
        3
    } else if width >= px(535.) {
        2
    } else {
        1
    }
}

fn hour_columns(grid: &dsl::Component) -> bool {
    matches!(grid.columns.len(), 1 | 7)
        && grid.children.len() == grid.columns.len()
        && !grid.children[0].children.is_empty()
        && grid
            .children
            .iter()
            .all(|day| day.children.len() == grid.children[0].children.len())
}

impl Desk {
    pub(super) fn hours(&self, grid: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        if !hour_columns(grid) {
            return self.section(grid, path, cx);
        }
        let mut table = v_flex()
            .w_full()
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(10.));
        let mut heading = h_flex().w_full().child(div().w(px(54.)).flex_none());
        for (i, day) in grid.children.iter().enumerate() {
            let today = day.style == "today";
            let mut label = h_flex()
                .id(eid(format!("{path}.d{i}")))
                .min_w(px(0.))
                .flex_1()
                .gap(px(5.))
                .py(px(8.))
                .items_center()
                .justify_center()
                .child(text(&grid.columns[i], 12., if i > 4 { pal::WARN } else { pal::MUTED }))
                .child(
                    div()
                        .size(px(26.))
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .when(today, |el| el.bg(c(pal::ACCENT)))
                        .when(!today && day.level == "selected", |el| el.bg(c(pal::ACCENT_BG)))
                        .child(
                            text(&day.text, 14., if today { pal::CARD } else { pal::TEXT })
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                );
            if let Some(action) = day.actions.first().cloned() {
                let hint = action.label.clone();
                label = label
                    .cursor_pointer()
                    .hover(|el| el.bg(c(pal::SURFACE)))
                    .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
                    .on_click(
                        cx.listener(move |this, _, win, cx| this.run(action.clone(), HashMap::new(), false, win, cx)),
                    );
            }
            heading = heading.child(label);
        }
        table = table.child(heading);
        for (h, slot) in grid.children[0].children.iter().enumerate() {
            let mut line =
                h_flex()
                    .w_full()
                    .items_stretch()
                    .min_h(px(46.))
                    .border_t_1()
                    .border_color(c(pal::SUBTLE))
                    .child(div().w(px(54.)).flex_none().pt(px(5.)).text_center().child(text(
                        &slot.text,
                        11.,
                        pal::MUTED,
                    )));
            for (i, day) in grid.children.iter().enumerate() {
                let key = format!("{path}.{i}.{h}");
                let slot = &day.children[h];
                let mut cell = v_flex()
                    .id(eid(key.clone()))
                    .min_w(px(0.))
                    .flex_1()
                    .p(px(2.))
                    .gap(px(2.))
                    .border_l_1()
                    .border_color(c(pal::SUBTLE))
                    .when(i >= 5, |el| el.bg(c(pal::BG)));
                if slot.children.is_empty()
                    && let Some(action) = slot.actions.first().cloned()
                {
                    let hint = action.label.clone();
                    cell = cell
                        .cursor_pointer()
                        .hover(|el| el.bg(c(pal::ACCENT_BG)))
                        .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
                        .on_click(cx.listener(move |this, _, win, cx| {
                            this.run(action.clone(), HashMap::new(), false, win, cx)
                        }));
                }
                for (j, event) in slot.children.iter().enumerate() {
                    let mut block = v_flex()
                        .id(eid(format!("{key}.e{j}")))
                        .min_w(px(0.))
                        .py(px(3.))
                        .px(px(6.))
                        .rounded(px(5.))
                        .bg(c(pal::ACCENT_BG))
                        .border_l_2()
                        .border_color(c(pal::ACCENT))
                        .child(text(&event.text, 11., pal::ACCENT).truncate())
                        .child(
                            text(&event.title, 13., pal::TEXT)
                                .font_weight(FontWeight::MEDIUM)
                                .truncate(),
                        );
                    if let Some(action) = event.actions.first().cloned() {
                        let hint = format!("{} · {}", event.text, event.title);
                        block = block
                            .cursor_pointer()
                            .hover(|el| el.bg(c(pal::SURFACE)))
                            .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.run(action.clone(), HashMap::new(), false, win, cx)
                            }));
                    }
                    cell = cell.child(block);
                }
                line = line.child(cell);
            }
            table = table.child(line);
        }
        table.into_any_element()
    }

    pub(super) fn year_grid(
        &self,
        comp: &dsl::Component,
        path: String,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let n = year_columns(width);
        let mut year = v_flex().w_full().gap(px(14.));
        for (i, months) in comp.children.chunks(n).enumerate() {
            let mut row = h_flex().w_full().items_start().gap(px(14.));
            for (j, month) in months.iter().enumerate() {
                let key = format!("{path}.{i}.{j}");
                row = row.child(div().flex_1().min_w(px(0.)).child(self.date_grid(month, key, true, cx)));
            }
            year = year.child(row);
        }
        year.into_any_element()
    }

    pub(super) fn date_grid(
        &self,
        grid: &dsl::Component,
        path: String,
        mini: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(n) = columns(grid) else {
            return self.section(grid, path, cx);
        };
        let week = grid.style == "calendar-week";
        let mut table = v_flex()
            .w_full()
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(10.))
            .when(mini, |el| el.p(px(6.)));
        if mini && let Some(a) = grid.actions.first() {
            table = table.child(self.button(a, format!("{path}.month"), true, cx));
        }
        let mut headings = h_flex().w_full().py(px(6.));
        for (i, col) in grid.columns.iter().enumerate() {
            headings = headings.child(
                div()
                    .flex_1()
                    .text_center()
                    .child(text(col, 12., if i > 4 { pal::WARN } else { pal::MUTED }).font_weight(FontWeight::MEDIUM)),
            );
        }
        table = table.child(headings);
        for (r, days) in grid.children.chunks(n).enumerate() {
            let mut line = h_flex()
                .w_full()
                .items_stretch()
                .when(!mini, |row| row.border_t_1().border_color(c(pal::BORDER)));
            for i in 0..n {
                let mut cell = v_flex()
                    .min_w(px(0.))
                    .flex_1()
                    .min_h(px(if mini {
                        28.
                    } else if week {
                        152.
                    } else {
                        76.
                    }))
                    .when(!mini && i != 0, |d| d.border_l_1().border_color(c(pal::SUBTLE)))
                    .when(!mini && i >= 5, |d| d.bg(c(pal::BG)));
                if let Some(day) = days.get(i).filter(|day| !day.id.is_empty()) {
                    let key = format!("{path}.{r}.{i}");
                    let today = day.style == "today";
                    if !mini && day.level == "selected" {
                        cell = cell.bg(c(pal::ACCENT_BG));
                    }
                    let mut date = h_flex()
                        .id(eid(key.clone()))
                        .w_full()
                        .justify_center()
                        .items_center()
                        .py(px(if mini { 1. } else { 5. }))
                        .child(
                            div()
                                .min_w(px(26.))
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .when(today, |d| d.bg(c(pal::ACCENT)))
                                .child(
                                    text(
                                        &day.text,
                                        if mini { 12. } else { 14. },
                                        if today { pal::CARD } else { pal::TEXT },
                                    )
                                    .font_weight(if today {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    }),
                                ),
                        );
                    if let Some(action) = day.actions.first().cloned() {
                        let hint = if day.caption.is_empty() {
                            day.title.clone()
                        } else {
                            day.caption.clone()
                        };
                        date = date
                            .cursor_pointer()
                            .hover(|d| d.bg(c(pal::SURFACE)))
                            .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.run(action.clone(), HashMap::new(), false, win, cx)
                            }));
                        if week {
                            date = date.child(text("+", 13., pal::ACCENT));
                        }
                    }
                    cell = cell.child(date);
                    if mini && !day.dot.is_empty() {
                        cell = cell.child(div().mx_auto().w(px(10.)).h(px(2.)).bg(c(pal::ACCENT)).rounded_full());
                    }
                    for (j, event) in day.children.iter().enumerate() {
                        let mut block = v_flex()
                            .id(eid(format!("{key}.e{j}")))
                            .mx(px(3.))
                            .mb(px(4.))
                            .px(px(5.))
                            .py(px(4.))
                            .bg(c(pal::ACCENT_BG))
                            .rounded(px(5.))
                            .min_w(px(0.))
                            .child(text(&event.text, 11., pal::ACCENT).font_weight(FontWeight::MEDIUM))
                            .child(text(&event.title, 12., pal::TEXT).truncate());
                        if let Some(action) = event.actions.first().cloned() {
                            let name = format!("{} · {}", event.text, event.title);
                            block = block
                                .cursor_pointer()
                                .hover(|d| d.bg(c(pal::SURFACE)))
                                .tooltip(move |win, cx| Tooltip::new(name.clone()).build(win, cx))
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    this.run(action.clone(), HashMap::new(), false, win, cx)
                                }));
                        }
                        cell = cell.child(block);
                    }
                }
                line = line.child(cell);
            }
            table = table.child(line);
        }
        table.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{columns, dsl, px, year_columns};

    #[test]
    fn old_server_days_are_cells_even_without_a_type_or_an_action() {
        let doc: dsl::Component = serde_json::from_str(r#"{"type":"section","style":"calendar-week","columns":["Пн","Вт","Ср","Чт","Пт","Сб","Вс"],"children":[{"id":"2026-12-21","text":"21","children":[{"title":"Встреча","actions":[{"action":"$goto","target":"calendar:event~42"}]}]}]}"#).unwrap();
        assert_eq!(columns(&doc), Some(7));
        assert_eq!(doc.children[0].children[0].actions[0].target, "calendar:event~42");
        assert_eq!(columns(&dsl::Component::default()), None);
    }

    #[test]
    fn hours_require_consistent_columns() {
        let mut grid: dsl::Component =
            serde_json::from_str(r#"{"columns":["Пн"],"children":[{"children":[{"text":"09:00"}]}]}"#).unwrap();
        assert!(super::hour_columns(&grid));
        grid.children[0].children.clear();
        assert!(!super::hour_columns(&grid));
        grid.columns.clear();
        assert!(!super::hour_columns(&grid));
    }

    #[test]
    fn year_fits_available_space() {
        assert_eq!([490., 640., 940.].map(|w| year_columns(px(w))), [1, 2, 3]);
    }
}
