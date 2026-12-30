//! Desktop calendar. All navigation and events come from a single server document.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
#[path = "meeting_drag.rs"]
mod meeting_drag;
pub(super) use meeting_drag::event_menu;
use meeting_drag::{MeetingDrag, swatch};
// A native Div tooltip otherwise floats above the colour menu even after a right click.
struct MeetingHint(String);
impl Render for MeetingHint {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if w.context_stack()
            .iter()
            .any(|key| key.contains("PopupMenu"))
        {
            return div().into_any_element();
        }
        Tooltip::new(self.0.clone()).build(w, cx).into_any_element()
    }
}

const HOUR: f32 = 48.;
const AXIS: f32 = 52.;

const NOW_COLOR: u32 = 0xE63130;
const BADGE_H: f32 = 20.;
fn time_marker(days: &[dsl::Component], clock: &str) -> Option<(f32, f32)> {
    if !days.iter().any(|d| d.style == "today") {
        return None;
    }
    let minute = calendar::minutes(clock)?;
    if minute >= 1440 {
        return None;
    }
    let y = minute as f32 * HOUR / 60.;
    Some((
        (y - 1.).clamp(0., 24. * HOUR - 2.),
        (y - BADGE_H / 2.).clamp(0., 24. * HOUR - BADGE_H),
    ))
}
fn overlaps_hour(top: f32, h: usize) -> bool {
    let y = h as f32 * HOUR;
    top < y + 21. && top + BADGE_H > y + 1.
}
pub(super) fn color_sample(key: &str) -> Option<u32> {
    swatch(key)
}

pub(super) fn colors(source: &str) -> (u32, u32, u32) {
    if source.starts_with("ews:") {
        (pal::WARN_BG, 0x6E4500, pal::WARN)
    } else if source.starts_with("google:") {
        (pal::OK_BG, 0x1F5C38, pal::OK)
    } else {
        (pal::ACCENT_BG, 0x173DA8, pal::ACCENT)
    }
}
#[derive(Debug, PartialEq)]
pub(super) struct Slot {
    pub(super) index: usize,
    pub(super) start: i32,
    pub(super) stop: i32,
    pub(super) lane: usize,
    pub(super) lanes: usize,
}
pub(super) fn layout(rows: &[dsl::Component]) -> Vec<Slot> {
    let mut slots: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, e)| {
            let (a, b) = e.text.split_once('–')?;
            let (start, end) = (calendar::minutes(a)?, calendar::minutes(b)?);
            (end > start).then_some(Slot {
                index,
                start,
                stop: end.min(1440),
                lane: 0,
                lanes: 1,
            })
        })
        .collect();
    slots.sort_by_key(|s| (s.start, -s.stop));
    let mut ends = Vec::<i32>::new();
    let mut group = 0;
    for i in 0..slots.len() {
        let start = slots[i].start;
        if ends.iter().all(|&end| end <= start) {
            for x in &mut slots[group..i] {
                x.lanes = ends.len()
            }
            group = i;
            ends.clear();
        }
        let lane = ends
            .iter()
            .position(|&end| end <= start)
            .unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(0)
        }
        ends[lane] = slots[i].stop;
        slots[i].lane = lane;
    }
    for x in &mut slots[group..] {
        x.lanes = ends.len()
    }
    slots
}

// Use actual event times, never the minimum pixel height used by layout().
// The gaps describe the visible timed meetings; all-day entries stay separate.
fn gaps(rows: &[dsl::Component], (mut start, stop): (i32, i32)) -> Vec<(i32, i32)> {
    let mut times = rows
        .iter()
        .filter_map(|row| {
            let (a, b) = row.text.split_once('–')?;
            let (a, b) = (calendar::minutes(a)?, calendar::minutes(b)?);
            (a < b && b > start && a < stop).then_some((a, b))
        })
        .collect::<Vec<_>>();
    times.sort_unstable();
    let mut open = Vec::new();
    for (a, b) in times.into_iter().chain([(stop, stop)]) {
        if a - start >= 15 {
            open.push((start, a));
        }
        start = start.max(b);
    }
    open
}

fn day_events<'a>(agenda: &'a dsl::Component, id: &str) -> &'a [dsl::Component] {
    agenda
        .children
        .iter()
        .find(|x| x.id == id)
        .map_or(&[], |x| x.children.as_slice())
}

impl Desk {
    pub(super) fn planner_menu(
        &self,
        doc: &dsl::Document,
        mini: &dsl::Component,
        sources: &dsl::Component,
        agenda: &dsl::Component,
        window: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut panel = v_flex().w_full().gap(px(16.)).p(px(14.)).pt(px(16.));
        let notices: Vec<_> = sources
            .children
            .iter()
            .filter(|s| !self.hidden_calendars.contains(&s.id))
            .flat_map(|s| s.children.iter())
            .filter(|c| c.style == "cancelled" && !c.actions.is_empty())
            .collect();
        let switcher = self.invitation_switch(agenda, notices.len(), cx);
        if let Some(answered) = self.invitation_tab {
            panel = panel.child(self.invitation_inbox(agenda, answered, &notices, cx));
        } else {
            if let Some(new) = doc
                .toolbar_actions
                .iter()
                .find(|a| a.target.starts_with("calendar:new"))
            {
                panel = panel.child(self.primary_action(new, "Новое событие", "planner-add", cx));
            }
            let mut header = h_flex().items_center().child(
                text(&mini.title, 13., pal::TEXT)
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            );
            for (i, a) in mini.actions.iter().take(2).enumerate() {
                let a = a.clone();
                header = header.child(
                    Button::new(eid(format!("mini-month-{i}")))
                        .ghost()
                        .small()
                        .icon(
                            Icon::default()
                                .path(if i == 0 {
                                    "icons/chevron-left.svg"
                                } else {
                                    "icons/chevron-right.svg"
                                })
                                .size(px(14.)),
                        )
                        .tooltip(s(&a.label))
                        .accessibility_label(s(&a.label))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.run(a.clone(), HashMap::new(), false, w, cx)
                        })),
                );
            }
            let mut month = v_flex().gap(px(2.)).child(header).child(
                h_flex().children(
                    mini.columns
                        .iter()
                        .map(|d| text(d, 11., pal::MUTED).flex_1().text_center().py(px(4.))),
                ),
            );
            for (week, days) in mini.children.chunks(7).enumerate() {
                let mut line = h_flex().items_center();
                for i in 0..7 {
                    let Some(day) = days.get(i).filter(|d| !d.id.is_empty()) else {
                        line = line.child(div().flex_1());
                        continue;
                    };
                    let active = day.level == "selected";
                    let today = day.style == "today";
                    let mut d = h_flex()
                        .id(eid(format!("pick-{week}-{i}")))
                        .flex_1()
                        .h(px(26.))
                        .items_center()
                        .justify_center()
                        .when(day.level == "period" || active, |d| d.bg(c(pal::ACCENT_BG)))
                        .hover(|d| d.bg(c(pal::BORDER)))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_center()
                                .size(px(25.))
                                .rounded_full()
                                .when(today, |d| d.bg(appearance::solid(pal::ACCENT)))
                                .when(active && !today, |d| {
                                    d.border_1().border_color(c(pal::ACCENT))
                                })
                                .child(text(
                                    &day.text,
                                    12.,
                                    if today {
                                        pal::CARD
                                    } else if active {
                                        pal::ACCENT
                                    } else if i > 4 {
                                        pal::MUTED
                                    } else {
                                        pal::TEXT
                                    },
                                )),
                        );
                    if let Some(a) = day.actions.first().cloned() {
                        d = d
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.run(a.clone(), HashMap::new(), false, w, cx)
                            }))
                    }
                    line = line.child(d);
                }
                month = month.child(line)
            }
            let mut choices = v_flex()
                .gap(px(3.))
                .child(text(&sources.title.to_uppercase(), 11., pal::MUTED).pb(px(4.)));
            for (i, source) in sources.children.iter().enumerate() {
                let id = source.id.clone();
                let on = !self.hidden_calendars.contains(&id);
                let (_, _, tint) = colors(&id);
                let label = if source.caption.is_empty() {
                    source.title.clone()
                } else {
                    format!("{} · {}", source.title, source.caption)
                };
                choices = choices.child(
                    h_flex()
                        .id(eid(format!("source-{i}")))
                        .gap(px(9.))
                        .items_center()
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c(pal::SURFACE)))
                        .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                        .child(
                            h_flex()
                                .size(px(15.))
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(c(tint))
                                .when(on, |d| {
                                    d.bg(c(tint)).child(
                                        text("✓", 12., pal::CARD).font_weight(FontWeight::BOLD),
                                    )
                                }),
                        )
                        .child(
                            text(&source.title, 13., if on { pal::TEXT } else { pal::MUTED })
                                .truncate()
                                .min_w(px(0.))
                                .flex_1(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.schedule_state.clear_choice();
                            if !this.hidden_calendars.remove(&id) {
                                this.hidden_calendars.insert(id.clone());
                            }
                            cx.notify()
                        })),
                );
            }
            panel = panel.child(month).child(choices);
            if let Some(a) = doc
                .toolbar_menu
                .iter()
                .find(|a| a.target == "calendar:google")
                .cloned()
            {
                panel = panel.child(
                    Button::new("manage-calendars")
                        .ghost()
                        .small()
                        .label("Управление календарями")
                        .tooltip("Подключённые календари")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.run(a.clone(), HashMap::new(), false, w, cx)
                        })),
                );
            }
            if let Some((_, status)) = doc.subheading.split_once(" · ") {
                panel = panel.child(text(status, 12., pal::MUTED));
            }
        }
        let shown = self.calendar_sidebar.width(window);
        v_flex()
            .relative()
            .w(shown)
            .h_full()
            .flex_none()
            .bg(c(pal::MENU))
            .border_r_1()
            .border_color(c(pal::BORDER))
            .child(switcher)
            .child(
                div()
                    .id(if self.invitation_tab.is_some() {
                        "planner-invites"
                    } else {
                        "planner-menu"
                    })
                    .min_h(px(0.))
                    .flex_1()
                    .overflow_y_scroll()
                    .child(panel),
            )
            .child(calendar_sidebar::Sidebar::handle(shown, window, cx))
            .into_any_element()
    }
    pub(super) fn primary_action(
        &self,
        a: &dsl::Action,
        title: &'static str,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let a = a.clone();
        h_flex()
            .id(id)
            .w_full()
            .h(px(34.))
            .flex_none()
            .px(px(11.))
            .rounded(px(8.))
            .bg(appearance::solid(pal::ACCENT))
            .hover(|d| d.bg(appearance::solid(0x173DA8)))
            .items_center()
            .justify_between()
            .cursor_pointer()
            .child(text(title, 13., pal::CARD).font_weight(FontWeight::SEMIBOLD))
            .child(
                text("C", 11., pal::CARD)
                    .px(px(6.))
                    .py(px(1.))
                    .bg(c(0x3A64DE))
                    .border_1()
                    .border_color(c(0x6686E4))
                    .rounded(px(4.)),
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                if !this.busy
                    && !(a.target.starts_with("calendar:new") && this.focus_quick_entry(w, cx))
                {
                    this.run(a.clone(), HashMap::new(), false, w, cx)
                }
            }))
            .into_any_element()
    }
    fn event_card(
        &self,
        e: &dsl::Component,
        key: String,
        day: &str,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (bg, ink, rule) = colors(&e.role);
        if e.style == "invitation-preview" {
            return v_flex()
                .size_full()
                .min_w(px(0.))
                .px(px(4.))
                .overflow_hidden()
                .justify_center()
                .bg(c(pal::ACCENT_BG))
                .rounded(px(6.))
                .border_1()
                .border_dashed()
                .border_color(c(pal::ACCENT))
                .child(
                    text(&e.text, 11., pal::ACCENT)
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .when(height >= 34., |d| {
                    d.child(text("Предложение", 11., pal::ACCENT).truncate())
                })
                .into_any_element();
        }
        let drag = (!self.schedule_state.moving())
            .then(|| MeetingDrag::new(e, day))
            .flatten();
        let measure = drag.as_ref().map(|d| d.width.clone());
        let mut block = v_flex()
            .when_some(measure, |d, width| {
                d.on_children_prepainted(move |children, _, _| {
                    if let Some(bounds) = children.first() {
                        width.set(bounds.size.width);
                    }
                })
                .child(div().absolute().left_0().top_0().w_full().h(px(0.)))
            })
            .id(eid(key.clone()))
            .relative()
            .size_full()
            .px(px(5.))
            .when_some(swatch(&e.badge), |d, color| {
                d.pr(px(15.)).child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(px(5.))
                        .size(px(8.))
                        .rounded_full()
                        .bg(c(color)),
                )
            })
            .min_w(px(0.))
            .overflow_hidden()
            .justify_center()
            .rounded(px(6.))
            .bg(c(bg))
            .border_l_2()
            .border_color(c(rule))
            .when(e.tint == "NoResponseReceived", |d| {
                d.bg(c(pal::CARD)).border_1().border_dashed()
            })
            .when(e.tint == "Tentative", |d| d.border_1().border_dashed())
            .when(e.tint == "Decline", |d| d.opacity(0.55))
            .child(
                text(&e.title, 12., ink)
                    .line_height(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(height < 45., |d| d.truncate())
                    .when(height >= 45., |d| {
                        d.line_clamp(if height >= 64. { 3 } else { 2 })
                    }),
            )
            .when(height >= 34., |d| {
                let note = match e.tint.as_str() {
                    "NoResponseReceived" => "Нет ответа",
                    "Tentative" => "Возможно",
                    "Decline" => "Не пойду",
                    _ => &e.text,
                };
                d.child(text(note, 11., ink).line_height(px(14.)).truncate())
            });
        if !e.actions.is_empty() {
            let (item, date) = (e.clone(), day.to_owned());
            let hint = format!(
                "{} · {}\n{}Правая кнопка — цвет темы",
                e.text,
                e.title,
                if e.level.is_empty() {
                    ""
                } else {
                    "Перетащите встречу или потяните за край.\n"
                }
            );
            block = block
                .cursor_pointer()
                .when(self.schedule_state.selected(e), |d| {
                    d.border_2().border_color(c(pal::ACCENT))
                })
                .hover(|d| d.border_1().border_color(c(rule)))
                .tooltip(move |_, cx| cx.new(|_| MeetingHint(hint.clone())).into())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.select_meeting(item.clone(), date.clone(), cx)
                }));
        }
        if let Some(data) = drag {
            block = meeting_drag::draggable(block, data, height, &key);
        }
        event_menu(block, e, cx)
    }
    fn schedule(&self, agenda: &dsl::Component, full: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut list = v_flex().w_full().gap(px(18.)).p(px(16.));
        let first = if full {
            0
        } else {
            agenda
                .children
                .iter()
                .position(|d| d.level == "selected")
                .unwrap_or(0)
        };
        let work = self
            .doc
            .as_ref()
            .and_then(|doc| doc.components.iter().find(|c| c.style == "calendar-hours"))
            .map(|grid| calendar::workday(&grid.meta));
        let mut shown = false;
        for (i, d) in agenda.children.iter().enumerate().skip(first) {
            if d.style == "invitation-day" {
                continue;
            }
            let focus = !full && d.level == "selected";
            if d.children.is_empty() && !focus {
                continue;
            }
            shown = true;
            let mut letters = d.title.chars();
            let title = if d.style == "today" {
                format!(
                    "Сегодня, {}",
                    d.title.split_once(", ").map_or(d.title.as_str(), |v| v.1)
                )
            } else {
                format!(
                    "{}{}",
                    letters.next().unwrap_or_default().to_uppercase(),
                    letters.as_str()
                )
            };
            let mut header = text(&title, 15., pal::TEXT)
                .font_weight(FontWeight::SEMIBOLD)
                .id(eid(format!("agenda-day-{i}")));
            if let Some(a) = d.actions.first().cloned() {
                header = header
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run(a.clone(), HashMap::new(), false, w, cx)
                    }))
            }
            let mut group = v_flex().gap(px(4.)).child(header);
            for (j, e) in d.children.iter().enumerate() {
                let (_, _, tint) = colors(&e.role);
                let mut row = h_flex()
                    .id(eid(format!("appt-{i}-{j}")))
                    .when_some(swatch(&e.badge), |d, color| {
                        d.child(
                            div()
                                .flex_none()
                                .size(px(8.))
                                .mt(px(4.))
                                .rounded_full()
                                .bg(c(color)),
                        )
                    })
                    .gap(px(9.))
                    .items_start()
                    .py(px(7.))
                    .border_b_1()
                    .border_color(c(pal::SUBTLE))
                    .child(
                        text(
                            if full {
                                &e.text
                            } else {
                                e.text.split('–').next().unwrap_or(&e.text)
                            },
                            12.,
                            tint,
                        )
                        .w(px(if full { 94. } else { 66. }))
                        .flex_none(),
                    )
                    .child(
                        v_flex()
                            .min_w(px(0.))
                            .flex_1()
                            .gap(px(3.))
                            .when(e.tint == "NoResponseReceived", |d| {
                                d.child(text("Нет ответа", 11., pal::WARN))
                            })
                            .child(text(&e.title, 13., pal::TEXT).font_weight(FontWeight::MEDIUM))
                            .when(!e.caption.is_empty(), |r| {
                                r.child(text(&e.caption, 12., pal::MUTED))
                            }),
                    );
                if !e.actions.is_empty() {
                    let (item, date) = (e.clone(), d.id.clone());
                    row = row
                        .cursor_pointer()
                        .hover(|d| d.bg(c(pal::SURFACE)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_meeting(item.clone(), date.clone(), cx)
                        }))
                }
                group = group.child(event_menu(row, e, cx));
            }
            if d.children.is_empty() {
                group = group.child(text("Нет событий", 13., pal::MUTED));
            }
            if focus && let Some((mut start, end)) = work {
                if d.style == "today"
                    && let Some(now) = self
                        .doc
                        .as_deref()
                        .and_then(calendar::navigation)
                        .and_then(|nav| calendar::minutes(&nav.meta))
                {
                    start = start.max(now);
                }
                let open = gaps(&d.children, (start, end));
                if !open.is_empty() {
                    let clock = |m: i32| format!("{:02}:{:02}", m / 60, m % 60);
                    let ranges = open
                        .iter()
                        .map(|&(a, b)| format!("{}–{}", clock(a), clock(b)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let heading = if d.children.iter().any(|e| !e.text.contains('–')) {
                        "Окна от 15 минут без учёта событий на весь день"
                    } else {
                        "Окна от 15 минут"
                    };
                    group = group
                        .child(text(heading, 12., pal::MUTED).pt(px(7.)))
                        .child(text(&ranges, 12., pal::TEXT));
                }
            }
            list = list.child(group)
        }
        if !shown {
            list = list.child(text("Нет событий за этот период", 13., pal::MUTED));
        }
        div()
            .id(if full {
                "all-meetings"
            } else {
                "side-meetings"
            })
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .when(full, |d| d.flex_1())
            .when(!full, |d| {
                d.flex_none()
                    .w(px(280.))
                    .border_l_1()
                    .border_color(c(pal::BORDER))
                    .bg(c(pal::BG))
            })
            .child(list)
            .into_any_element()
    }

    fn time_grid(
        &self,
        grid: &dsl::Component,
        agenda: &dsl::Component,
        clock: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut header = h_flex()
            .flex_none()
            .w_full()
            .h(px(48.))
            .items_stretch()
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(div().w(px(AXIS)).flex_none());
        let mut all = h_flex()
            .w_full()
            .flex_none()
            .items_stretch()
            .py(px(4.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(
                text("Весь день", 10., pal::MUTED)
                    .w(px(AXIS))
                    .pt(px(3.))
                    .text_center()
                    .flex_none(),
            );
        let mut pins = h_flex()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(24. * HOUR))
            .items_stretch()
            .child(div().w(px(AXIS)).flex_none());
        for (i, d) in grid.children.iter().enumerate() {
            let today = d.style == "today";
            let mut label = h_flex()
                .id(eid(format!("col-{i}")))
                .min_w(px(0.))
                .flex_1()
                .gap(px(5.))
                .items_center()
                .justify_center()
                .when(today, |d| d.bg(c(0xF5F7FF)))
                .child(text(
                    &grid.columns[i],
                    12.,
                    if today { pal::ACCENT } else { pal::MUTED },
                ))
                .child(
                    h_flex()
                        .size(px(26.))
                        .rounded_full()
                        .justify_center()
                        .items_center()
                        .when(today, |d| d.bg(appearance::solid(pal::ACCENT)))
                        .when(!today && d.level == "selected", |d| d.bg(c(pal::ACCENT_BG)))
                        .child(
                            text(&d.text, 14., if today { pal::CARD } else { pal::TEXT })
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                );
            if let Some(a) = d.actions.first().cloned() {
                label = label
                    .cursor_pointer()
                    .hover(|d| d.bg(c(pal::SURFACE)))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run(a.clone(), HashMap::new(), false, w, cx)
                    }))
            }
            header = header.child(label);
            let events = day_events(agenda, &d.id);
            let mut fixed = v_flex()
                .min_w(px(0.))
                .flex_1()
                .gap(px(2.))
                .px(px(3.))
                .min_h(px(21.));
            for (j, e) in events
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.text.contains('–'))
            {
                fixed = fixed.child(div().h(px(21.)).child(self.event_card(
                    e,
                    format!("allday-{i}-{j}"),
                    &d.id,
                    21.,
                    cx,
                )));
            }
            all = all.child(fixed);
            let date = d.id.clone();
            let mut track = div()
                .id(eid(format!("track-{i}")))
                .flex_1()
                .min_w(px(0.))
                .relative()
                .on_drag_move::<MeetingDrag>(|ev, _, cx| {
                    if ev.bounds.contains(&ev.event.position) {
                        ev.drag(cx).track.set(ev.bounds.origin.y);
                    }
                })
                .on_drop(cx.listener(move |this, drag: &MeetingDrag, w, cx| {
                    if !this.busy {
                        drag.confirm(&date, w, cx)
                    }
                }));
            // Предложенное время влияет только на раскладку. В расчёт занятости оно не попадает.
            let mut projected;
            let events = if self.invitation_tab.is_some()
                && self.sidebar_visible
                && self.proposed_invitation.is_none()
                && let Some(preview) = self
                    .schedule_state
                    .shift
                    .as_ref()
                    .and_then(|s| s.preview(agenda, &d.id))
            {
                projected = events.to_vec();
                projected.push(preview);
                projected.as_slice()
            } else {
                events
            };
            for slot in layout(events) {
                let height = meeting_drag::card_height(slot.start, slot.stop);
                let top = (slot.start as f32 * HOUR / 60. + 1.).min(24. * HOUR - height);
                track = track.child(
                    div()
                        .absolute()
                        .left(relative(slot.lane as f32 / slot.lanes as f32))
                        .top(px(top))
                        .w(relative(1. / slot.lanes as f32))
                        .h(px(height))
                        .px(px(if slot.lanes == 1 { 3. } else { 1. }))
                        .child(self.event_card(
                            &events[slot.index],
                            format!("timed-{i}-{}", slot.index),
                            &d.id,
                            height,
                            cx,
                        )),
                );
            }
            pins = pins.child(track);
        }
        let marker = time_marker(&grid.children, clock);
        if let Some((line, badge)) = marker {
            // Обе части в координатах встреч. У краёв суток сдвигается только подпись.
            pins = pins
                .child(
                    div()
                        .absolute()
                        .left(px(AXIS - 6.))
                        .right(px(0.))
                        .top(px(line))
                        .h(px(2.))
                        .bg(c(NOW_COLOR)),
                )
                .child(
                    h_flex()
                        .absolute()
                        .left(px(3.))
                        .w(px(AXIS - 6.))
                        .top(px(badge))
                        .h(px(BADGE_H))
                        .rounded_full()
                        .bg(c(NOW_COLOR))
                        .items_center()
                        .justify_center()
                        .child(
                            text(clock, 12., pal::CARD)
                                .line_height(px(16.))
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                );
        }
        let mut rows = v_flex()
            .relative()
            .id("calendar-scroll")
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.hours_scroll);
        let span = calendar::workday(&grid.meta);
        for (h, slot) in grid.children[0]
            .children
            .iter()
            .enumerate()
            .filter(|(_, s)| s.text.contains(':'))
        {
            let (start, end) = calendar::work_part(&slot.text, span);
            let mut line = h_flex()
                .flex_none()
                .w_full()
                .items_stretch()
                .h(px(HOUR))
                .child(
                    text(
                        if marker.is_some_and(|(_, top)| overlaps_hour(top, h)) {
                            ""
                        } else {
                            &slot.text
                        },
                        11.,
                        pal::MUTED,
                    )
                    .w(px(AXIS))
                    .flex_none()
                    .text_center()
                    .pt(px(3.))
                    .border_t_1()
                    .border_color(c(pal::SUBTLE)),
                );
            for (i, day) in grid.children.iter().enumerate() {
                let weekend = matches!(grid.columns[i].as_str(), "Сб" | "Вс");
                let mut cell = div()
                    .id(eid(format!("slot-{i}-{h}")))
                    .relative()
                    .min_w(px(0.))
                    .flex_1()
                    .border_l_1()
                    .border_t_1()
                    .border_color(c(pal::SUBTLE))
                    .bg(c(pal::OUTSIDE_HOURS))
                    .when(!weekend && end > start, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(relative(start as f32 / 60.))
                                .h(relative((end - start) as f32 / 60.))
                                .w_full()
                                .bg(c(if day.style == "today" {
                                    0xFAFBFF
                                } else {
                                    pal::CARD
                                })),
                        )
                    });
                if let Some(a) = day.children[h].actions.first().cloned() {
                    cell = cell
                        .cursor_pointer()
                        .hover(|d| d.border_color(c(pal::ACCENT_BG)))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.run(a.clone(), HashMap::new(), false, w, cx)
                        }))
                }
                line = line.child(cell)
            }
            rows = rows.child(line);
        }
        v_flex()
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .child(header)
            .child(all)
            .child(rows.child(pins))
            .into_any_element()
    }
    pub(super) fn planner(
        &self,
        doc: &dsl::Document,
        nav: &dsl::Component,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let [mini, sources, snapshot] = nav.children.as_slice() else {
            return None;
        };
        if sources.style != "calendar-sources" || snapshot.style != "calendar-agenda" {
            return None;
        }
        if self.schedule_state.full_meeting() {
            return Some(
                v_flex()
                    .size_full()
                    .bg(c(pal::CARD))
                    .child(v_flex().flex_none().w_full().children(self.bars(cx)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .overflow_hidden()
                            .child(self.meeting_panel(true, cx)),
                    )
                    .into_any_element(),
            );
        }
        let grid = doc.components.iter().find(|c| {
            matches!(
                c.style.as_str(),
                "calendar-hours" | "calendar-month" | "calendar-year"
            )
        })?;
        let mut filtered;
        let agenda = if self.hidden_calendars.is_empty() && !self.schedule_state.moving() {
            snapshot
        } else {
            filtered = snapshot.clone();
            self.schedule_state.project(&mut filtered);
            for day in &mut filtered.children {
                day.children
                    .retain(|e| !self.hidden_calendars.contains(&e.role))
            }
            &filtered
        };
        let show_menu = self.sidebar_visible;
        let available = width
            - px(rail::RAIL + 28.)
            - if show_menu {
                self.calendar_sidebar.width(width)
            } else {
                px(0.)
            };
        let detail = self.schedule_state.has_details();
        // При двух встречах в одном часу у каждой должна остаться читаемая подпись.
        let min_width = if grid.style == "calendar-hours" && grid.children.len() >= 5 {
            1100.
        } else {
            850.
        };
        let side = detail || (available >= px(min_width) && !self.full_agenda);
        let mut main = v_flex().flex_1().min_w(px(0.)).h_full().bg(c(pal::CARD));
        if let Some(origin) = self.agenda.origin.clone() {
            main = main.child(
                Button::new("planner-back")
                    .ghost()
                    .small()
                    .label("‹ К письмам")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.agenda.origin = None;
                        this.forget_screen_state();
                        this.load(origin.clone(), cx)
                    })),
            )
        }
        main = main
            .child(
                div()
                    .px(px(14.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(c(pal::BORDER))
                    .child(self.calendar_bar(doc, nav, available, cx))
                    .child(
                        h_flex()
                            .pt(px(8.))
                            .items_center()
                            .gap(px(6.))
                            .child(div().flex_1().min_w(px(0.)).child(self.quick_bar(nav, cx)))
                            .child(self.assist_button("calendar", cx)),
                    ),
            )
            .when(self.assist.open, |d| {
                d.child(self.assist_panel("calendar", cx))
            })
            .children(self.bars(cx));
        let header = main;
        let mut main = v_flex().flex_1().min_w(px(0.)).h_full();
        if self.full_agenda {
            main = main.child(self.schedule(agenda, true, cx))
        } else if grid.style == "calendar-hours" && calendar::hour_columns(grid) {
            let hours = self.time_grid(grid, agenda, &nav.meta, cx);
            let viewport = available + px(28. - calendar_sync::PANEL_WIDTH);
            const DAY_MIN: f32 = 84.;
            let minimum = px(AXIS + DAY_MIN * grid.children.len() as f32);
            main = if detail
                && let Some(scroll) =
                    self.schedule_state
                        .grid_scroll(&grid.children, viewport, AXIS, DAY_MIN)
            {
                main.child(
                    div()
                        .id("meeting-grid")
                        .w_full()
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_x_scroll()
                        .track_scroll(scroll)
                        .child(v_flex().h_full().w_full().min_w(minimum).child(hours)),
                )
            } else {
                main.child(hours)
            }
        } else if grid.style == "calendar-year" {
            let available = available - px(if side { 280. } else { 0. });
            main = main.child(self.year_content(grid, agenda, nav, available, side && !detail, cx));
        } else if grid.style == "calendar-month" {
            let mut month = grid.clone();
            for day in &mut month.children {
                if day.id.is_empty() {
                    continue;
                }
                let events = day_events(agenda, &day.id);
                day.children = events.iter().take(3).cloned().collect();
                day.caption = format!("{} · {}", day.title, events.len());
                if events.len() > 3 {
                    day.badge = format!("+ ещё {}", events.len() - 3)
                }
            }
            main = main.child(
                div()
                    .id("planner-month")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(self.date_grid(&month, "planner-grid".into(), false, cx)),
            );
        } else {
            return None;
        }
        let mut row = h_flex()
            .size_full()
            .child(self.rail(doc, Some(show_menu), false, cx));
        if show_menu {
            row = row.child(self.planner_menu(doc, mini, sources, agenda, width, cx))
        }
        let body = h_flex()
            .w_full()
            .min_h(px(0.))
            .flex_1()
            .items_stretch()
            .child(main)
            .when(detail, |r| r.child(self.meeting_panel(false, cx)))
            .when(side && !detail && grid.style != "calendar-year", |r| {
                r.child(self.schedule(agenda, false, cx))
            });
        Some(row.child(header.child(body)).into_any_element())
    }
}
#[cfg(test)]
mod tests {
    use super::{BADGE_H, HOUR, dsl, gaps, layout, overlaps_hour, time_marker};
    #[test]
    fn one_clock_for_visible_days_without_overlapping_hour_labels() {
        for n in [1, 3, 5, 7] {
            let mut days = vec![dsl::Component::default(); n];
            assert_eq!(time_marker(&days, "16:03"), None);
            days[n - 1].style = "today".into();
            let (line, top) = time_marker(&days, "16:03").unwrap();
            assert!((line - 16. * HOUR - 1.4).abs() < 0.01);
            assert!(overlaps_hour(top, 16) && !overlaps_hour(top, 15));
            assert_eq!(time_marker(&days, "00:00"), Some((0., 0.)));
            assert_eq!(time_marker(&days, "23:59").unwrap().1, 24. * HOUR - BADGE_H);
            assert_eq!(time_marker(&days, "24:00"), None);
            assert_eq!(time_marker(&days, ""), None);
        }
    }
    #[test]
    fn agenda_gaps_respect_real_durations_overlaps_and_working_hours() {
        let rows = [
            "12:05–12:10",
            "09:15–10:00",
            "09:30–10:15",
            "10:28–11:45",
            "Весь день",
            "16:00–21:00",
        ]
        .map(|v| dsl::Component {
            text: v.into(),
            ..Default::default()
        });
        assert_eq!(
            gaps(&rows, (540, 1080)),
            [(540, 555), (705, 725), (730, 960)]
        );
        assert_eq!(gaps(&rows, (720, 1080)), [(730, 960)]);
        assert!(gaps(&rows, (1110, 1080)).is_empty());
    }
    #[test]
    fn minute_lanes_reuse_space_without_covering_neighbours() {
        let appointments = [
            "10:30–10:45",
            "09:00–11:00",
            "09:15–10:30",
            "11:00–12:00",
            "Весь день",
            "23:45–24:00",
        ]
        .map(|s| dsl::Component {
            text: s.into(),
            ..Default::default()
        });
        let rows = layout(&appointments);
        assert_eq!(
            rows.iter()
                .map(|s| (s.index, s.lane, s.lanes))
                .collect::<Vec<_>>(),
            [(1, 0, 2), (2, 1, 2), (0, 1, 2), (3, 0, 1), (5, 0, 1)]
        );
        assert_eq!((rows[2].start, rows[4].stop), (630, 1440));
    }
}
