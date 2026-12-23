use super::*;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::popover::{Popover, PopoverState};

struct Entry {
    value: String,
    name: String,
    group: String,
    source: String,
}
impl Entry {
    fn parse(value: &str, action: &str) -> Self {
        let label = roles::select_label(value, action);
        let (mut name, group) = label.split_once(" · ").unwrap_or((
            &label,
            if action == "set_image_model" && value != "Автоматически" {
                "fal.ai"
            } else {
                ""
            },
        ));
        let mut source = "";
        if group.eq_ignore_ascii_case("pi")
            && let Some((id, model)) = name.split_once('/')
        {
            name = model;
            source = id;
        }
        Self {
            value: value.into(),
            name: name.into(),
            group: group.into(),
            source: source.into(),
        }
    }
    fn matches(&self, q: &str) -> bool {
        q.is_empty()
            || self.value.to_lowercase().contains(q)
            || self.name.to_lowercase().contains(q)
            || self.group.to_lowercase().contains(q)
    }
    fn sub(&self) -> String {
        if self.source.is_empty() {
            self.group.clone()
        } else {
            format!("{} · {}", self.group, self.source)
        }
    }
}

fn badge(group: &str) -> Div {
    let initials = group
        .split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .take(2)
        .collect::<String>();
    h_flex()
        .flex_none()
        .size(px(23.))
        .rounded(px(6.))
        .bg(c(pal::SURFACE))
        .items_center()
        .justify_center()
        .child(text(&initials, 10., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
}

struct List {
    input: Entity<InputState>,
    options: Vec<Entry>,
    sel: dsl::Select,
    owner: WeakEntity<Desk>,
    popup: WeakEntity<PopoverState>,
}
impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.input.read(cx).value().trim().to_lowercase();
        let mut list = v_flex()
            .w_full()
            .id(eid(format!("models-search-{q}")))
            .max_h(px(292.))
            .overflow_y_scroll();
        let mut last = "";
        let mut count = 0;
        for (i, opt) in self
            .options
            .iter()
            .enumerate()
            .filter(|(_, o)| o.matches(&q))
        {
            count += 1;
            if !opt.group.is_empty() && last != opt.group {
                last = &opt.group;
                list = list.child(
                    h_flex()
                        .gap(px(7.))
                        .items_center()
                        .px(px(6.))
                        .pt(px(8.))
                        .pb(px(3.))
                        .child(badge(last))
                        .child(
                            text(last, 12., pal::TEXT)
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .flex_1(),
                        ),
                );
            }
            let (action, key, value, owner, pop) = (
                self.sel.action.clone(),
                self.sel.name.clone(),
                opt.value.clone(),
                self.owner.clone(),
                self.popup.clone(),
            );
            let chosen = opt.value == self.sel.value;
            list = list.child(
                h_flex()
                    .id(("model-option", i))
                    .w_full()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .py(px(6.))
                    .px(px(7.))
                    .when(!opt.group.is_empty(), |r| r.pl(px(34.)))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(chosen, |r| r.bg(c(pal::ACCENT_BG)))
                    .hover(|r| r.bg(c(pal::SURFACE)))
                    .child(text(&opt.name, 12., pal::TEXT).min_w(px(0.)).flex_1())
                    .when(!opt.source.is_empty(), |r| {
                        r.child(
                            text(&opt.source, 11., pal::MUTED)
                                .max_w(px(118.))
                                .truncate(),
                        )
                    })
                    .when(chosen, |r| r.child(text("✓", 13., pal::ACCENT)))
                    .on_click(move |_, w, cx| {
                        let _ = pop.update(cx, |state, cx| state.dismiss(w, cx));
                        let _ = owner.update(cx, |desk, cx| {
                            if !chosen && !desk.busy {
                                desk.run(
                                    action.clone(),
                                    HashMap::from([(key.clone(), value.clone())]),
                                    false,
                                    w,
                                    cx,
                                );
                            }
                        });
                    }),
            );
        }
        if count == 0 {
            list = list.child(text("Ничего не найдено", 13., pal::MUTED).p(px(10.)))
        }
        v_flex()
            .w(px(380.))
            .gap(px(5.))
            .child(Input::new(&self.input))
            .child(list)
    }
}

impl Desk {
    pub(super) fn model_picker(
        &self,
        sel: &dsl::Select,
        options: Vec<String>,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picked = Entry::parse(&sel.value, &sel.action.action);
        let note = picked.sub();
        let owner = cx.weak_entity();
        let select = sel.clone();
        let trigger = Button::new(eid(format!("model-{path}")))
            .outline()
            .w_full()
            .min_w(px(0.))
            .h(px(42.))
            .px(px(7.))
            .disabled(self.busy || options.is_empty())
            .tooltip(s(&roles::select_label(&sel.value, &sel.action.action)))
            .accessibility_label(s(&picked.name))
            .when(!note.is_empty(), |b| b.child(badge(&picked.group)))
            .child(
                v_flex()
                    .gap(px(1.))
                    .min_w(px(0.))
                    .flex_1()
                    .child(
                        text(&picked.name, 12., pal::TEXT)
                            .line_height(px(15.))
                            .truncate(),
                    )
                    .when(!note.is_empty(), |d| {
                        d.child(text(&note, 10., pal::MUTED).line_height(px(13.)).truncate())
                    }),
            )
            .child(
                Icon::default()
                    .path("icons/chevron-down.svg")
                    .size(px(13.))
                    .flex_none(),
            );
        // The trigger is rebuilt on hover, focus and UI refreshes. Keep the
        // same list alive from mouse-down through mouse-up and while typing.
        Popover::new(eid(format!("choose-{path}")))
            .anchor(Anchor::TopLeft)
            .trigger(trigger)
            .content(move |_, w, cx| {
                let popup = cx.weak_entity();
                w.use_keyed_state(eid(format!("open-models-{path}")), cx, |w, cx| {
                    let input =
                        cx.new(|cx| InputState::new(w, cx).placeholder("Модель или провайдер"));
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                        .detach();
                    let mut entries: Vec<_> = options
                        .iter()
                        .map(|v| Entry::parse(v, &select.action.action))
                        .collect();
                    entries.sort_by(|a, b| a.group.cmp(&b.group));
                    List {
                        input,
                        options: entries,
                        sel: select.clone(),
                        owner: owner.clone(),
                        popup,
                    }
                })
            })
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Entry;
    #[test]
    fn identical_model_names_keep_the_route() {
        let a = Entry::parse("one/model · Pi", "set_role_model");
        let b = Entry::parse("two/model · Pi", "set_role_model");
        assert_eq!(a.group, "Pi");
        assert_eq!(a.name, b.name);
        assert_ne!(a.value, b.value);
        assert_eq!(b.source, "two");
        assert!(a.matches("pi") && b.matches("two") && !a.matches("two"));
        assert_eq!(Entry::parse("нет", "set_role_spare").name, "Без запасной");
        assert_eq!(
            Entry::parse("fal-ai/model", "set_image_model").group,
            "fal.ai"
        );
        assert_eq!(
            Entry::parse("model · API · http://127.0.0.1", "set_role_model").group,
            "API · http://127.0.0.1"
        );
    }
}
