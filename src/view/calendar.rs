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

pub(super) fn hour_columns(grid: &dsl::Component) -> bool {
    matches!(grid.columns.len(), 1 | 3 | 5 | 7)
        && grid.children.len() == grid.columns.len()
        && !grid.children[0].children.is_empty()
        && grid
            .children
            .iter()
            .all(|day| day.children.len() == grid.children[0].children.len())
}

pub(super) fn navigation(doc: &dsl::Document) -> Option<&dsl::Component> {
    doc.components
        .iter()
        .find(|c| c.style == "calendar-nav" && c.actions.len() >= 3 && c.kind == "button")
}

// Use the same source colours in hour and month cells. A project can override
// the edge without losing the source contrast of the text and background.
fn event_palette(event: &dsl::Component) -> (u32, u32, u32) {
    let (fill, ink, edge) = super::planner::colors(&event.role);
    (fill, ink, super::planner::color_sample(&event.badge).unwrap_or(edge))
}

impl Desk {
    fn calendar_icon(
        &self,
        id: &'static str,
        icon: &'static str,
        action: &dsl::Action,
        cx: &mut Context<Self>,
    ) -> Button {
        let a = action.clone();
        let button = Button::new(id)
            .icon(Icon::default().path(icon).size(px(17.)))
            .tooltip(s(&a.label))
            .accessibility_label(s(&a.label))
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, win, cx| {
                this.run(a.clone(), HashMap::new(), false, win, cx)
            }));
        if action.style == "primary" {
            button.primary()
        } else {
            button.ghost()
        }
    }

    pub(super) fn calendar_bar(
        &self,
        doc: &dsl::Document,
        nav: &dsl::Component,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let planner = !nav.children.is_empty() && !nav.title.is_empty();
        // Keep the arrows stationary even when the month title changes.
        let dates = h_flex()
            .flex_none()
            .when(planner, |d| {
                d.child(
                    text(&nav.title, 19., pal::TEXT)
                        .w(px(148.))
                        .flex_none()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .gap(px(2.))
            .items_center()
            .child(self.calendar_icon(
                "previous-period",
                "icons/chevron-left.svg",
                &nav.actions[0],
                cx,
            ))
            .child(self.button(&nav.actions[1], "today".into(), false, cx))
            .child(self.calendar_icon(
                "next-period",
                "icons/chevron-right.svg",
                &nav.actions[2],
                cx,
            ));
        let mut actions = h_flex().flex_none().gap(px(4.)).items_center();
        let mut menu_items: Vec<dsl::Action> = nav.actions[3..].to_vec();
        let has_exchange = doc
            .toolbar_menu
            .iter()
            .any(|a| a.action == "desk_refresh_exchange");
        for a in doc.toolbar_actions.iter().chain(&doc.toolbar_menu) {
            if planner && a.target == "calendar:google" && self.sidebar_visible {
                continue;
            }
            if a.target.starts_with("calendar:new") {
                if !planner || !self.sidebar_visible {
                    actions =
                        actions.child(self.calendar_icon("new-event", "icons/plus.svg", a, cx));
                }
            } else if a.action == "desk_refresh_exchange"
                || (a.action == "calendar_google_refresh" && !has_exchange)
            {
                actions = actions.child(self.calendar_icon(
                    "refresh-calendar",
                    "icons/calendar-sync.svg",
                    a,
                    cx,
                ));
            } else {
                menu_items.push(a.clone());
            }
        }
        let general = self.centre_search.is_none() && has_settings(&doc.screens);
        if general || !menu_items.is_empty() {
            let desk = cx.weak_entity();
            let gear = Button::new("calendar-settings")
                .ghost()
                .icon(Icon::default().path("icons/settings.svg").size(px(17.)))
                .track_focus(&self.centre_focus)
                .tooltip("Настройки календаря")
                .accessibility_label("Настройки календаря")
                .disabled(self.busy)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                    for action in &menu_items {
                        let desk = desk.clone();
                        let a = action.clone();
                        menu = menu.item(PopupMenuItem::new(s(&a.label)).on_click(
                            move |_, win, cx| {
                                let _ = desk.update(cx, |this, cx| {
                                    this.run(a.clone(), HashMap::new(), false, win, cx)
                                });
                            },
                        ));
                    }
                    if general {
                        let desk = desk.clone();
                        if !menu_items.is_empty() {
                            menu = menu.item(PopupMenuItem::separator());
                        }
                        menu = menu.item(PopupMenuItem::new("Все настройки").on_click(
                            move |_, win, cx| {
                                let _ = desk.update(cx, |this, cx| this.show_centre(win, cx));
                            },
                        ));
                    }
                    menu
                });
            actions = actions.child(gear);
        }
        let list = self.full_agenda && planner;
        let week = doc
            .tabs
            .iter()
            .find(|t| t.id.starts_with("calendar:seven") || t.id.starts_with("calendar:week"))
            .map(|t| t.id.clone());
        let dates_width = if planner { 298. } else { 150. };
        // Keep all six modes on one line. The extra 36 px is the New button.
        let tools_width = if self.sidebar_visible { 202. } else { 238. };
        let compact = available < px(dates_width * 2. + 396. + 16.);
        let stacked = !doc.tabs.is_empty() && available < px(dates_width + 372. + 8. + tools_width);
        // 26 px plus padding and border matches the 32 px Today button.
        let mut tabs = h_flex()
            .flex_none()
            .items_center()
            .p(px(2.))
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(7.))
            .bg(c(pal::CARD));
        let modes = doc
            .tabs
            .iter()
            .filter(|t| !t.id.starts_with("calendar:three"))
            .map(|t| {
                (
                    t.id.as_str(),
                    t.title.as_str(),
                    !list && t.id == doc.active_tab,
                )
            })
            .chain(std::iter::once(("", "Список", list)));
        for (index, (id, title, selected)) in modes.enumerate() {
            let id = id.to_owned();
            let week = week.clone();
            tabs = tabs.child(
                div()
                    .id(("period-tab", index))
                    .flex_none()
                    .px(px(if compact && !stacked { 6. } else { 8. }))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .when(selected, |d| d.bg(c(pal::ACCENT_BG)))
                    .when(!selected && !self.busy, |d| {
                        d.cursor_pointer().hover(|d| d.bg(c(pal::SURFACE)))
                    })
                    .child(
                        text(title, 13., if selected { pal::ACCENT } else { pal::TEXT })
                            .whitespace_nowrap()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.busy || selected {
                            return;
                        }
                        this.schedule_state.clear_choice();
                        this.full_agenda = id.is_empty();
                        if !id.is_empty() {
                            this.navigate(id.clone(), cx)
                        } else if !planner && let Some(target) = week.clone() {
                            this.navigate(target, cx)
                        } else {
                            cx.notify()
                        }
                    })),
            );
        }
        let tools = h_flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(8.))
            .child(self.calendar_status(nav))
            .child(actions);
        let row = h_flex()
            .w_full()
            .items_center()
            .gap(px(if compact { 4. } else { 8. }));
        if stacked {
            return v_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(row.child(dates).child(tools))
                .child(tabs)
                .into_any_element();
        }
        // Equal wings centre the switcher. Only the status may shrink.
        row.child(h_flex().flex_1().min_w(px(dates_width)).child(dates))
            .when(!doc.tabs.is_empty(), |row| row.child(tabs))
            .child(tools)
            .into_any_element()
    }
}

pub(super) fn minutes(value: &str) -> Option<i32> {
    let (h, m) = value.split_once(':')?;
    let (h, m) = (h.parse::<i32>().ok()?, m.parse::<i32>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m) || h == 24 && m == 0).then(|| h * 60 + m)
}

fn hour_rule(shaded: bool) -> u32 {
    if shaded {
        pal::SHADED_RULE
    } else {
        pal::HOUR_RULE
    }
}

pub(super) fn workday(value: &str) -> (i32, i32) {
    value
        .split_once('-')
        .and_then(|(a, b)| Some((minutes(a)?, minutes(b)?)))
        .filter(|(a, b)| a < b)
        .unwrap_or((9 * 60, 18 * 60))
}

// Светлая часть часа в минутах. Вне неё меняется только фон.
pub(super) fn work_part(slot: &str, span: (i32, i32)) -> (i32, i32) {
    let Some(t) = minutes(slot) else {
        return (0, 60);
    };
    ((span.0 - t).clamp(0, 60), (span.1 - t).clamp(0, 60))
}

// События на весь день закреплены над часами. Старые серверы могут
// прислать только рабочие часы, поэтому ищем индекс по подписи.
pub(super) fn start_hour(doc: &dsl::Document) -> Option<usize> {
    let grid = doc
        .components
        .iter()
        .find(|c| c.style == "calendar-hours" && hour_columns(c))?;
    let timed = grid.children[0]
        .children
        .iter()
        .filter(|row| row.text.contains(':'));
    let first = (workday(&grid.meta).0 / 60 - 1).max(0);
    Some(
        timed
            .clone()
            .position(|row| minutes(&row.text) == Some(first * 60))
            .unwrap_or(0),
    )
}

impl Desk {
    pub(super) fn hours(
        &self,
        grid: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !hour_columns(grid) {
            return self.section(grid, path, cx);
        }
        let mut table = v_flex()
            .flex_1()
            .min_h(px(128.))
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
                .child(text(
                    &grid.columns[i],
                    12.,
                    if today { pal::ACCENT } else { pal::MUTED },
                ))
                .child(
                    div()
                        .size(px(26.))
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .when(today, |el| el.bg(appearance::solid(pal::ACCENT)))
                        .when(!today && day.level == "selected", |el| {
                            el.bg(c(pal::ACCENT_BG))
                        })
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
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.run(action.clone(), HashMap::new(), false, win, cx)
                    }));
            }
            heading = heading.child(label);
        }
        table = table.child(heading.flex_none());
        let mut rows = v_flex()
            .id("calendar-scroll")
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.hours_scroll);
        let span = workday(&grid.meta);
        for (h, slot) in grid.children[0].children.iter().enumerate() {
            let (start, end) = work_part(&slot.text, span);
            let mut line = h_flex()
                .w_full()
                .relative()
                .when((start, end) != (0, 60), |line| {
                    line.bg(c(pal::OUTSIDE_HOURS))
                })
                .when(start < end && (start, end) != (0, 60), |line| {
                    line.child(
                        div()
                            .absolute()
                            .left_0()
                            .w_full()
                            .top(relative(start as f32 / 60.))
                            .h(relative((end - start) as f32 / 60.))
                            .bg(c(pal::CARD)),
                    )
                })
                .items_stretch()
                .min_h(px(46.))
                .child(
                    div()
                        .border_t_1()
                        .border_color(c(hour_rule(start == end)))
                        .w(px(54.))
                        .flex_none()
                        .pt(px(5.))
                        .text_center()
                        .child(text(&slot.text, 11., pal::MUTED)),
                );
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
                    .border_color(c(pal::DAY_RULE))
                    .when(i >= 5, |el| el.bg(c(pal::OUTSIDE_HOURS)));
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
                    let (fill, ink, edge) = event_palette(event);
                    let mut block = v_flex()
                        .id(eid(format!("{key}.e{j}")))
                        .min_w(px(0.))
                        .py(px(3.))
                        .px(px(6.))
                        .rounded(px(5.))
                        .bg(c(fill))
                        .border_l_2()
                        .border_color(rgb(edge))
                        .child(text(&event.title, 13., ink).font_weight(FontWeight::SEMIBOLD).truncate())
                        .child(text(&event.text, 12., ink).truncate());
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
                line = line.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.))
                        .border_t_1()
                        .border_color(c(hour_rule(i >= 5 || start == end)))
                        .child(cell),
                );
            }
            if slot.text.contains(':') {
                rows = rows.child(line.flex_none());
            } else {
                table = table.child(line.flex_none());
            }
        }
        table.child(rows).into_any_element()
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
                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(self.date_grid(month, key, true, cx)),
                );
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
        for col in &grid.columns {
            headings = headings.child(
                div().flex_1().text_center().child(
                    text(col, 12., pal::MUTED)
                        .font_weight(FontWeight::MEDIUM),
                ),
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
                    .when(!mini && i != 0, |d| {
                        d.border_l_1().border_color(c(pal::SUBTLE))
                    })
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
                                .when(today, |d| d.bg(appearance::solid(pal::ACCENT)))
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
                        cell = cell.child(
                            div()
                                .mx_auto()
                                .w(px(10.))
                                .h(px(2.))
                                .bg(appearance::solid(pal::ACCENT))
                                .rounded_full(),
                        );
                    }
                    for (j, event) in day.children.iter().enumerate() {
                        let (fill, ink, edge) = event_palette(event);
                        let mut block = v_flex()
                            .id(eid(format!("{key}.e{j}")))
                            .border_l_2().border_color(rgb(edge))
                            .mx(px(3.))
                            .mb(px(4.))
                            .px(px(5.))
                            .py(px(4.))
                            .bg(c(fill))
                            .rounded(px(5.))
                            .min_w(px(0.))
                            .child(
                                text(&event.title, 12., ink)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(text(&event.text, 11., ink).truncate());
                        if let Some(action) = event.actions.first().cloned() {
                            let name = format!("{} · {}", event.text, event.title);
                            let item = event.clone();
                            let date = day.id.clone();
                            block = block
                                .cursor_pointer()
                                .hover(|d| d.bg(c(pal::SURFACE)))
                                .tooltip(move |win, cx| Tooltip::new(name.clone()).build(win, cx))
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    if action.target.starts_with("calendar:event~") && !mini && item.style!="project-meeting" {
                                        this.select_meeting(item.clone(), date.clone(), cx)
                                    } else {
                                        this.run(action.clone(), HashMap::new(), false, win, cx)
                                    }
                                }));
                        }
                        cell = cell.child(super::planner::event_menu(block, event, cx));
                    }
                    if !day.badge.is_empty()
                        && let Some(a) = day.actions.first().cloned()
                    {
                        cell = cell.child(
                            text(&day.badge, 11., pal::ACCENT)
                                .id(eid(format!("{key}.more")))
                                .px(px(5.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.run(a.clone(), HashMap::new(), false, w, cx)
                                })),
                        );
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
    fn hour_and_month_cells_retain_source_and_project() {
        let mut event = dsl::Component { role: "ews:work".into(), ..Default::default() };
        let (bg, fg, edge) = super::event_palette(&event);
        assert_ne!((bg, fg, edge), super::planner::colors(""));
        event.badge = "#bc21f2".into();
        assert_eq!(super::event_palette(&event), (bg, fg, 0xbc21f2));
        event.badge = "not-a-color".into();
        assert_eq!(super::event_palette(&event), (bg, fg, edge));
    }

    #[test]
    fn old_server_days_are_cells_even_without_a_type_or_an_action() {
        let doc: dsl::Component = serde_json::from_str(r#"{"type":"section","style":"calendar-week","columns":["Пн","Вт","Ср","Чт","Пт","Сб","Вс"],"children":[{"id":"2026-12-21","text":"21","children":[{"title":"Встреча","actions":[{"action":"$goto","target":"calendar:event~42"}]}]}]}"#).unwrap();
        assert_eq!(columns(&doc), Some(7));
        assert_eq!(
            doc.children[0].children[0].actions[0].target,
            "calendar:event~42"
        );
        assert_eq!(columns(&dsl::Component::default()), None);
    }

    #[test]
    fn compact_bar_requires_all_three_date_actions() {
        let mut doc = dsl::Document::default();
        doc.components.push(
            serde_json::from_str(r#"{"type":"button","style":"calendar-nav","actions":[{},{}]}"#)
                .unwrap(),
        );
        assert!(super::navigation(&doc).is_none());
        doc.components[0].actions.push(Default::default());
        assert!(super::navigation(&doc).is_some());
        doc.components[0].style.clear();
        assert!(super::navigation(&doc).is_none());
    }

    #[test]
    fn hours_require_consistent_columns() {
        let mut grid: dsl::Component = serde_json::from_str(
            r#"{"columns":["Пн"],"children":[{"children":[{"text":"09:00"}]}]}"#,
        )
        .unwrap();
        for n in 1..=7 {
            grid.columns.resize(n, String::new());
            grid.children.resize(n, grid.children[0].clone());
            assert_eq!(super::hour_columns(&grid), matches!(n, 1 | 3 | 5 | 7));
        }
        grid.children[0].children.clear();
        assert!(!super::hour_columns(&grid));
        grid.columns.clear();
        assert!(!super::hour_columns(&grid));
    }

    #[test]
    fn scroll_opens_at_workday_without_counting_pinned_rows() {
        let mut doc = dsl::Document::default();
        assert_eq!(super::start_hour(&doc), None);
        let mut day = dsl::Component::default();
        day.children.push(dsl::Component {
            text: "Весь день".into(),
            ..Default::default()
        });
        for h in 0..24 {
            day.children.push(dsl::Component {
                text: format!("{h:02}:00"),
                ..Default::default()
            });
        }
        doc.components.push(dsl::Component {
            style: "calendar-hours".into(),
            columns: vec!["Пн".into()],
            children: vec![day],
            ..Default::default()
        });
        assert_eq!(super::start_hour(&doc), Some(8));
        doc.components[0].children[0].children.drain(0..9);
        assert_eq!(super::start_hour(&doc), Some(0));
    }

    #[test]
    fn shade_respects_minutes_and_end_boundary() {
        let span = super::workday("08:30-17:45");
        assert_eq!(super::work_part("07:00", span), (60, 60));
        assert_eq!(super::work_part("08:00", span), (30, 60));
        assert_eq!(super::work_part("09:00", span), (0, 60));
        assert_eq!(super::work_part("17:00", span), (0, 45));
        assert_eq!(super::work_part("18:00", span), (0, 0));
        assert_eq!(super::work_part("Весь день", span), (0, 60));
        assert_eq!(super::workday("00:00-24:00"), (0, 1440));
    }

    #[test]
    fn year_fits_available_space() {
        assert_eq!([490., 640., 940.].map(|w| year_columns(px(w))), [1, 2, 3]);
    }
}
