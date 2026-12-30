//! Time changes stay local to the drag until the user chooses the scope.
use super::*;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use std::cell::Cell;
use std::rc::Rc;
const PALETTE: [(&str, &str, u32); 7] = [
    ("red", "Красный", 0xd73932),
    ("gold", "Золотой", 0xe3970a),
    ("green", "Зелёный", 0x128363),
    ("blue", "Синий", 0x2556dd),
    ("purple", "Фиолетовый", 0x8446c7),
    ("pink", "Розовый", 0xcd377a),
    ("", "Без цвета", 0xa09f9b),
];
pub(super) fn swatch(key: &str) -> Option<u32> {
    if let Some(hex) = key
        .strip_prefix('#')
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return u32::from_str_radix(hex, 16).ok();
    }
    PALETTE
        .iter()
        .find(|p| !key.is_empty() && p.0 == key)
        .map(|p| p.2)
}
fn delete_menu_action<'a>(item: &'a dsl::Component, id: &str) -> Option<&'a dsl::Action> {
    item.menu.iter().find(|action| {
        action.action == "desk_calendar_delete"
            && action.target == id
            && !action.confirm.is_empty()
            && matches!(action.value.as_str(), "guest" | "cancel" | "personal")
    })
}

pub(in crate::view) fn event_menu(
    block: Stateful<Div>,
    item: &dsl::Component,
    cx: &mut Context<Desk>,
) -> AnyElement {
    let Some(target) = item
        .actions
        .first()
        .and_then(|a| a.target.strip_prefix("calendar:event~"))
        .filter(|_| !item.id.is_empty())
    else {
        return block.into_any_element();
    };
    let id = target.to_owned();
    let stamp = item.id.clone();
    let current = item.badge.clone();
    let desk = cx.weak_entity();
    let group = item.subtitle == "series";
    let delete = delete_menu_action(item, &id).cloned();
    let project = item
        .props
        .iter()
        .find(|p| p.label == "Проект")
        .map(|p| p.value.clone());
    block
        .context_menu(move |mut menu, _, cx| {
            let Some(entity) = desk.upgrade() else {
                return menu;
            };
            let nav = entity
                .read(cx)
                .doc
                .as_deref()
                .and_then(calendar::navigation);
            let settings = entity
                .read(cx)
                .doc
                .as_deref()
                .and_then(|d| {
                    d.toolbar_menu
                        .iter()
                        .find(|a| a.target.starts_with("calendar:colors~"))
                })
                .cloned();
            if let Some(label) = &project {
                let owner = desk.clone();
                let screen = format!("calendar:links~{id}");
                menu = menu.item(
                    PopupMenuItem::new(format!("Проект и задачи · {label}")).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |d, cx| {
                                if !d.busy && d.pending.is_none() {
                                    d.navigate(screen.clone(), cx)
                                }
                            });
                        },
                    ),
                );
            }
            if let Some(action) = delete.clone() {
                let owner = desk.clone();
                let version = stamp.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new(action.label.clone()).on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |d, cx| {
                                if d.busy || d.pending.is_some() {
                                    return;
                                }
                                let params = HashMap::from([
                                    ("version".into(), version.clone()),
                                    ("mode".into(), action.value.clone()),
                                    ("scope".into(), "single".into()),
                                ]);
                                d.run(action.clone(), params, false, win, cx)
                            });
                        }),
                    )
                    .item(PopupMenuItem::separator());
            }
            menu = menu.label(if group {
                "Цвет темы всей серии"
            } else {
                "Цвет темы встречи"
            });
            let mut palette = PALETTE[..6]
                .iter()
                .map(|(key, title, rgb)| ((*key).to_owned(), *title, *rgb))
                .collect::<Vec<_>>();
            if let Some(nav) = nav {
                for p in &nav.props {
                    if p.label.starts_with('#')
                        && let Some(color) = swatch(&p.label)
                    {
                        palette.push((p.label.clone(), "Тема", color));
                    }
                }
            }
            palette.push((String::new(), PALETTE[6].1, PALETTE[6].2));
            menu = menu.max_h(px(420.)).scrollable(true);
            for (key, title, color) in palette {
                let (desk, id, stamp) = (desk.clone(), id.clone(), stamp.clone());
                let selected = key == current;
                let title = nav
                    .and_then(|n| {
                        n.props
                            .iter()
                            .find(|p| p.label == key && !p.value.is_empty())
                    })
                    .map(|p| p.value.as_str())
                    .unwrap_or(title)
                    .to_owned();
                menu = menu.item(
                    PopupMenuItem::element(move |_, _| {
                        h_flex()
                            .gap(px(9.))
                            .items_center()
                            .child(div().rounded_full().size(px(10.)).bg(c(color)))
                            .child(text(&title, 13., pal::TEXT).max_w(px(280.)).truncate())
                            .when(selected, |d| d.child(text("✓", 12., pal::ACCENT)))
                    })
                    .on_click(move |_, _, cx| {
                        let _ = desk.update(cx, |d, cx| {
                            if !d.busy {
                                d.post(
                                    dsl::Action {
                                        action: "desk_calendar_color".into(),
                                        target: id.clone(),
                                        ..Default::default()
                                    },
                                    HashMap::from([
                                        ("version".into(), stamp.clone()),
                                        ("color".into(), key.clone()),
                                    ]),
                                    cx,
                                )
                            }
                        });
                    }),
                );
            }
            if let Some(settings) = settings {
                let desk = desk.clone();
                menu = menu.item(PopupMenuItem::separator()).item(
                    PopupMenuItem::new("Настроить цвета…").on_click(move |_, win, cx| {
                        let _ = desk.update(cx, |d, cx| {
                            d.run(settings.clone(), HashMap::new(), false, win, cx)
                        });
                    }),
                );
            }
            menu
        })
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Move,
    Start,
    End,
}
#[derive(Clone)]
pub(super) struct MeetingDrag {
    target: String,
    title: String,
    stamp: String,
    day: String,
    deadlines: bool,
    series: bool,
    notify: bool,
    start: i32,
    end: i32,
    edge: Edge,
    offset: Rc<Cell<Pixels>>,
    pub(super) width: Rc<Cell<Pixels>>,
    pub(super) track: Rc<Cell<Pixels>>,
}
fn clock(t: i32) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}
fn date(day: &str) -> String {
    day.split('-').rev().collect::<Vec<_>>().join(".")
}
impl MeetingDrag {
    pub(super) fn new(e: &dsl::Component, day: &str) -> Option<Self> {
        if !matches!(e.level.as_str(), "single" | "series") || e.id.is_empty() {
            return None;
        }
        let (a, b) = e.text.split_once('–')?;
        let (start, end) = (calendar::minutes(a)?, calendar::minutes(b)?);
        if end <= start || end >= 1440 {
            return None;
        }
        Some(Self {
            target: e
                .actions
                .first()?
                .target
                .strip_prefix("calendar:event~")?
                .to_owned(),
            title: e.title.clone(),
            stamp: e.id.clone(),
            day: day.into(),
            deadlines: e.fields.iter().any(|f| f.name.starts_with("shift_")),
            series: e.level == "series",
            notify: e.meta == "notify",
            start,
            end,
            edge: Edge::Move,
            offset: Rc::default(),
            width: Rc::default(),
            track: Rc::default(),
        })
    }
    fn interval(&self, y: Pixels) -> (i32, i32) {
        let diff =
            f32::from(y - self.track.get() - self.offset.get()) * 60. / HOUR - self.start as f32;
        let delta = (diff / 15.).round() as i32 * 15;
        match self.edge {
            Edge::Move => {
                let shift = delta.clamp(-(self.start / 15) * 15, ((1439 - self.end) / 15) * 15);
                (self.start + shift, self.end + shift)
            }
            Edge::Start => (
                (self.start + delta).clamp(0, self.end - (self.end - self.start).min(15)),
                self.end,
            ),
            Edge::End => (
                self.start,
                (self.end + delta).clamp(self.start + (self.end - self.start).min(15), 1439),
            ),
        }
    }
    fn scope(&self, day: &str, a: i32, b: i32) -> Option<bool> {
        if day != self.day && self.edge != Edge::Move
            || day == self.day && a == self.start && b == self.end
        {
            return None;
        }
        Some(self.series && day == self.day)
    }
    pub(super) fn confirm(&self, day: &str, w: &mut Window, cx: &mut Context<Desk>) {
        let (a, b) = self.interval(w.mouse_position().y);
        let Some(series) = self.scope(day, a, b) else {
            return;
        };
        let choose_tasks = self.deadlines && day != self.day;
        let message = format!("Изменить время встречи «{}»?", self.title);
        let mut detail = format!(
            "Было    {}   {}–{}\nСтанет   {}   {}–{}",
            date(&self.day),
            clock(self.start),
            clock(self.end),
            date(day),
            clock(a),
            clock(b)
        );
        if series {
            detail.push_str("\nДля всей серии изменится время всех повторений.")
        }
        if self.notify {
            detail.push_str("\nУчастники получат уведомление об изменении.")
        }
        if choose_tasks {
            detail.push_str("\nДалее выберите сроки связанных задач.");
        }
        let answers: &'static [&'static str] = if series {
            &["Отмена", "Только эту встречу", "Всю серию"]
        } else {
            if choose_tasks {
                &["Отмена", "Выбрать задачи"]
            } else {
                &["Отмена", "Изменить встречу"]
            }
        };
        let weak = cx.weak_entity();
        let target = self.target.clone();
        let stamp = self.stamp.clone();
        let start = format!("{day}T{}", clock(a));
        let end = format!("{day}T{}", clock(b));
        let notify = self.notify;
        ask(
            cx,
            PromptLevel::Warning,
            message,
            detail,
            answers,
            move |choice, cx| {
                let scope = match choice {
                    1 => "single",
                    2 if series => "series",
                    _ => return,
                };
                let _ = weak.update(cx, |desk, cx| {
                    if desk.busy {
                        return;
                    }
                    if choose_tasks {
                        desk.navigate(format!("calendar:shift~{target}~{stamp}~{start}~{end}"), cx);
                        return;
                    }
                    let params = HashMap::from([
                        ("version".into(), stamp),
                        ("start".into(), start),
                        ("end".into(), end),
                        ("scope".into(), scope.into()),
                        ("confirmed".into(), "true".into()),
                        ("notify".into(), notify.to_string()),
                    ]);
                    desk.save_move(
                        dsl::Action {
                            action: "desk_calendar_move".into(),
                            target,
                            ..Default::default()
                        },
                        params,
                        cx,
                    )
                });
            },
        )
    }
}
pub(super) fn card_height(a: i32, b: i32) -> f32 {
    ((b - a) as f32 * HOUR / 60. - 2.).max(6.)
}
struct Preview(MeetingDrag, Pixels);
impl Render for Preview {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mouse = w.mouse_position().y;
        let (a, b) = self.0.interval(mouse);
        let width = self.0.width.get().max(px(12.));
        let height = card_height(a, b);
        let label = format!("{}–{}", clock(a), clock(b));
        // GPUI anchors the drag to the grip. Offset to the same snapped top as the drop.
        let top = self.0.track.get() + px(a as f32 * HOUR / 60. + 1.) - mouse + self.1;
        div().relative().w(width).h(px(height)).child(
            v_flex()
                .absolute()
                .top(top)
                .left_0()
                .w(width)
                .h(px(height))
                .bg(appearance::solid(pal::ACCENT))
                .rounded(px(6.))
                .shadow_md()
                .overflow_hidden()
                .px(px(5.))
                .pt(px(if height >= 34. { 3. } else { 0. }))
                .when(height >= 34., |d| {
                    d.child(
                        text(&self.0.title, 12., pal::CARD)
                            .font_weight(FontWeight::BOLD)
                            .line_height(px(15.))
                            .truncate(),
                    )
                })
                .child(
                    text(&label, if width < px(90.) { 10. } else { 12. }, pal::CARD)
                        .line_height(px(height.min(15.)))
                        .truncate(),
                ),
        )
    }
}
pub(super) fn draggable(
    mut card: Stateful<Div>,
    data: MeetingDrag,
    height: f32,
    key: &str,
) -> Stateful<Div> {
    let grip = (height / 4.).clamp(1., 5.);
    for edge in [Edge::Start, Edge::End] {
        let mut d = data.clone();
        d.edge = edge;
        let top = if edge == Edge::Start {
            0.
        } else {
            height - grip
        };
        card = card.child(
            div()
                .id(eid(format!("grip-{key}-{edge:?}")))
                .absolute()
                .top(px(top))
                .left_0()
                .w_full()
                .h(px(grip))
                .cursor(CursorStyle::ResizeUpDown)
                .hover(|d| d.bg(c(pal::ACCENT).opacity(0.35)))
                .on_drag(d, move |d, off, w, cx| ghost(d, off.y, px(top), w, cx)),
        );
    }
    card.on_drag(data, |d, off, w, cx| ghost(d, off.y, px(0.), w, cx))
}
fn ghost(
    d: &MeetingDrag,
    off: Pixels,
    grip: Pixels,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Preview> {
    d.offset.set(off + grip + px(1.));
    d.track
        .set(w.mouse_position().y - d.offset.get() - px(d.start as f32 * HOUR / 60.));
    cx.new(|_| Preview(d.clone(), off))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn delete_requires_matching_menu_and_confirmation() {
        let mut row: dsl::Component = serde_json::from_str(
            r#"{
            "id":"stamp", "actions":[{"action":"$goto","target":"calendar:event~A"}],
            "menu":[{"action":"desk_calendar_delete","target":"A","value":"guest",
                     "confirm":"Только у меня?", "confirmOk":"Удалить у меня"}]
        }"#,
        )
        .unwrap();
        assert_eq!(
            delete_menu_action(&row, "A").unwrap().confirm_ok,
            "Удалить у меня"
        );
        assert!(delete_menu_action(&row, "B").is_none());
        row.menu[0].confirm.clear();
        assert!(delete_menu_action(&row, "A").is_none());
        row.menu.clear();
        assert!(delete_menu_action(&row, "A").is_none());
    }
    #[::core::prelude::v1::test]
    fn move_resize_and_cancel() {
        for minutes in [15, 30, 45, 60, 90, 120] {
            assert_eq!(
                card_height(600, 600 + minutes) + 2.,
                HOUR * minutes as f32 / 60.
            );
        }
        let mut row = dsl::Component {
            id: "v".into(),
            level: "series".into(),
            text: "10:00–10:20".into(),
            actions: vec![dsl::Action {
                target: "calendar:event~A".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut d = MeetingDrag::new(&row, "2026-12-22").unwrap();
        d.track.set(px(-200.));
        d.offset.set(px(7.));
        let y = px(11. * HOUR - 200. + 7.);
        assert_eq!(d.interval(y), (660, 680));
        assert_eq!(d.scope(&d.day, 600, 620), None);
        assert_eq!(d.scope(&d.day, 660, 680), Some(true));
        assert_eq!(d.scope("2026-12-23", 600, 620), Some(false));
        d.edge = Edge::Start;
        assert_eq!(d.interval(y - px(60.)), (585, 620));
        assert_eq!(d.scope("2026-12-23", 585, 620), None);
        d.edge = Edge::End;
        assert_eq!(d.interval(y), (600, 680));
        row.level.clear();
        assert!(MeetingDrag::new(&row, "2026-12-22").is_none());
        assert!(swatch("").is_none());
        assert!(swatch("purple").is_some());
    }
}
