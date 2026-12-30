use super::*;
pub(super) struct Popup {
    event: dsl::Component,
    dest: Option<(String, String, String)>,
    checked: HashSet<String>,
}
fn family(item: &dsl::Component) -> &str {
    if !item.badge.is_empty() {
        return &item.badge;
    }
    if item.role == "task" {
        if !item.meta.is_empty() {
            return &item.meta;
        }
        return item.id.trim_start_matches("task_");
    }
    &item.id
}
impl Popup {
    fn new(event: dsl::Component) -> Self {
        let checked = event.children.iter().map(|o| o.id.clone()).collect();
        Self {
            event,
            dest: None,
            checked,
        }
    }
    fn toggle(&mut self, key: &str) {
        let check = !self.checked.contains(key);
        let Some(clicked) = self.event.children.iter().find(|c| c.id == key) else {
            return;
        };
        let root = family(clicked);
        for item in &self.event.children {
            if item.role == clicked.role && family(item) == root {
                if check {
                    self.checked.insert(item.id.clone());
                } else {
                    self.checked.remove(&item.id);
                }
            }
        }
    }
    fn params(&self, project: &str) -> HashMap<String, String> {
        let mut p = HashMap::from([
            ("project".into(), project.into()),
            ("event".into(), self.event.id.clone()),
            ("confirmed".into(), "true".into()),
        ]);
        for o in &self.event.children {
            p.insert(o.id.clone(), self.checked.contains(&o.id).to_string());
        }
        p
    }
}
fn tick(on: bool, some: bool) -> Div {
    let active = on || some;
    div()
        .size(px(17.))
        .flex_none()
        .rounded(px(4.))
        .border_1()
        .border_color(c(if active { pal::ACCENT } else { pal::FAINT }))
        .when(active, |d| {
            d.bg(c(pal::ACCENT)).child(
                text(if on { "✓" } else { "−" }, 13., pal::CARD)
                    .text_center()
                    .line_height(px(15.)),
            )
        })
}
impl Desk {
    pub(super) fn project_button(
        &self,
        key: &str,
        e: &dsl::Component,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let col = planner::color_sample(&e.tint).unwrap_or(pal::MUTED);
        let label = text(&e.caption, 12., pal::TEXT)
            .line_height(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .min_w_0();
        if e.menu
            .first()
            .is_none_or(|a| a.action != "desk_transfer_meeting")
        {
            return label.max_w(relative(0.55)).into_any_element();
        }
        let event = e.clone();
        h_flex()
            .id(eid(format!("day-project-picker-{key}")))
            .cursor_pointer()
            .max_w(relative(0.57))
            .min_w_0()
            .gap(px(4.))
            .text_color(rgb(col))
            .child(label)
            .child(icon("icons/chevron-down.svg", 11.))
            .hover(|d| d.underline())
            .on_click(cx.listener(move |desk, _, _, cx| {
                if !desk.busy {
                    desk.today.popup = Some(Popup::new(event.clone()));
                    cx.notify()
                }
            }))
            .into_any_element()
    }
    pub(super) fn transfer_overlay(
        &self,
        doc: &dsl::Document,
        p: &Popup,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let e = &p.event;
        let moving = p.dest.is_some();
        let mut panel = v_flex()
            .id("today-modal")
            .occlude()
            .max_h(relative(0.9))
            .w(px(if moving { 600. } else { 350. }))
            .max_w(relative(0.94))
            .rounded(px(17.))
            .bg(c(pal::CARD))
            .shadow_lg()
            .p(px(if moving { 28. } else { 20. }))
            .gap(px(11.))
            .overflow_y_scroll()
            .child(
                h_flex()
                    .w_full()
                    .child(
                        text(
                            if moving {
                                "Перенос встречи"
                            } else {
                                &e.title
                            },
                            if moving { 24. } else { 19. },
                            pal::TEXT,
                        )
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::BOLD),
                    )
                    .child(
                        Button::new("day-popup-close")
                            .ghost()
                            .small()
                            .icon(icon("icons/x.svg", 17.))
                            .tooltip("Закрыть")
                            .on_click(cx.listener(|d, _, _, cx| {
                                d.today.popup = None;
                                cx.notify()
                            })),
                    ),
            )
            .when(moving, |d| {
                d.child(text(&e.title, 18., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            })
            .child(text(
                &format!("{} · {} · {}", doc.components[0].title, e.text, e.detail),
                14.,
                pal::MUTED,
            ));
        if let Some((id, name, tint)) = &p.dest {
            let total = e.children.len();
            let selected = p.checked.len();
            let check_all = selected == total;
            panel = panel.child(
                h_flex()
                    .w_full()
                    .p(px(15.))
                    .gap(px(11.))
                    .rounded(px(9.))
                    .bg(sheet(0xF5F7FA, pal::SURFACE))
                    .child(dot(&e.tint))
                    .child(text(&e.caption, 16., pal::TEXT).truncate())
                    .child(text("→", 18., pal::MUTED))
                    .child(dot(tint))
                    .child(
                        text(name, 16., pal::ACCENT)
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            );
            if total > 0 {
                panel = panel
                    .child(
                        h_flex()
                            .mt(px(12.))
                            .child(
                                text("Перенести вместе со встречей", 17., pal::TEXT)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex_1(),
                            )
                            .child(text(&format!("{selected} из {total}"), 14., pal::MUTED)),
                    )
                    .child(
                        h_flex()
                            .id("day-all")
                            .cursor_pointer()
                            .gap(px(13.))
                            .py(px(8.))
                            .border_b_1()
                            .border_color(c(pal::BORDER))
                            .child(tick(check_all, selected != 0))
                            .child(text("Выбрать всё", 15., pal::TEXT))
                            .on_click(cx.listener(move |d, _, _, cx| {
                                if let Some(p) = &mut d.today.popup {
                                    p.checked.clear();
                                    if !check_all {
                                        p.checked
                                            .extend(p.event.children.iter().map(|o| o.id.clone()))
                                    }
                                    cx.notify()
                                }
                            })),
                    );
                if e.children
                    .iter()
                    .any(|o| o.role == "page" && !o.meta.is_empty())
                {
                    panel=panel.child(text("Страницы Вики переносятся целым деревом, включая соседние ветви. Нажмите на любую страницу, чтобы выбрать или исключить всё дерево.",14.,pal::MUTED));
                }
                for (i, o) in e.children.iter().enumerate() {
                    let key = o.id.clone();
                    let on = p.checked.contains(&o.id);
                    let depth = o
                        .level
                        .parse::<usize>()
                        .unwrap_or_else(|_| usize::from(!o.meta.is_empty()));
                    panel = panel.child(
                        h_flex()
                            .id(eid(format!("day-item-{i}")))
                            .flex_none()
                            .cursor_pointer()
                            .gap(px(12.))
                            .py(px(6.))
                            .when(depth > 0, |d| d.ml(px(20. * depth.min(6) as f32)))
                            .rounded(px(6.))
                            .hover(|d| d.bg(c(pal::SUBTLE)))
                            .child(tick(on, false))
                            .child(icon(
                                if o.role == "page" {
                                    "icons/files.svg"
                                } else {
                                    "icons/list-checks.svg"
                                },
                                16.,
                            ))
                            .child(
                                text(&o.title, 15., if on { pal::TEXT } else { pal::MUTED })
                                    .truncate()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(text(&o.caption, 13., pal::MUTED))
                            .on_click(cx.listener(move |d, _, _, cx| {
                                if let Some(p) = &mut d.today.popup {
                                    p.toggle(&key);
                                    cx.notify()
                                }
                            })),
                    );
                }
            }
            let note = if selected == total {
                "Связи, вложения и история сохранятся.".to_owned()
            } else if selected + 1 == total {
                e.children
                    .iter()
                    .find(|o| !p.checked.contains(&o.id))
                    .map(|o| {
                        format!(
                            "«{}» останется в проекте «{}». Связь со встречей сохранится.",
                            o.title, o.detail
                        )
                    })
                    .unwrap_or_default()
            } else {
                "Снятые с выбора объекты останутся в прежних проектах. Связи сохранятся.".into()
            };
            let has_pages = e
                .children
                .iter()
                .any(|o| o.role == "page" && p.checked.contains(&o.id));
            let params = p.params(id);
            let Some(action) = e.menu.first().cloned() else {
                return div().into_any_element();
            };
            panel = panel
                .child(
                    v_flex()
                        .border_t_1()
                        .border_color(c(pal::BORDER))
                        .pt(px(16.))
                        .gap(px(4.))
                        .child(text(&note, 14., pal::MUTED))
 .when(has_pages,|d|d.child(text("В новом проекте история страниц начинается с версии на момент переноса.",14.,pal::MUTED)))
                        .child(text(
                            "Время встречи и почтовый ящик останутся прежними.",
                            14.,
                            pal::MUTED,
                        )),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap(px(11.))
                        .mt(px(9.))
                        .child(
                            Button::new("day-cancel")
                                .outline()
                                .label("Отмена")
                                .on_click(cx.listener(|d, _, _, cx| {
                                    d.today.popup = None;
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("day-apply")
                                .primary()
                                .label("Перенести")
                                .disabled(self.busy)
                                .on_click(cx.listener(move |d, _, _, cx| {
                                    if !d.busy {
                                        d.today.popup = None;
                                        d.post(action.clone(), params.clone(), cx)
                                    }
                                })),
                        ),
                );
        } else {
            panel = panel.child(
                text("Выбрать проект", 14., pal::MUTED)
                    .pt(px(11.))
                    .border_t_1()
                    .border_color(c(pal::BORDER)),
            );
            let projects = project_rows(doc)
                .map(|p| {
                    (
                        p.id.trim_start_matches("tasks:personal@").to_owned(),
                        p.title.clone(),
                        p.meta.clone(),
                    )
                })
                .chain(std::iter::once(("".into(), "Общий".into(), "".into())));
            for (i, (id, name, tint)) in projects.enumerate() {
                let active = id == e.badge;
                panel = panel.child(
                    h_flex()
                        .id(eid(format!("day-pick-{i}")))
                        .cursor_pointer()
                        .flex_none()
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(7.))
                        .gap(px(12.))
                        .hover(|d| d.bg(c(pal::ACCENT_BG)))
                        .child(dot(&tint))
                        .child(text(&name, 15., pal::TEXT).truncate().flex_1().min_w_0())
                        .when(id.is_empty(), |d| {
                            d.child(text("по умолчанию", 12., pal::MUTED))
                        })
                        .when(active, |d| d.child(text("✓", 15., pal::ACCENT)))
                        .on_click(cx.listener(move |d, _, _, cx| {
                            if active {
                                d.today.popup = None
                            } else if let Some(p) = &mut d.today.popup {
                                p.dest = Some((id.clone(), name.clone(), tint.clone()))
                            }
                            cx.notify()
                        })),
                );
            }
            panel =
                panel
                    .child(
                        menu_link("day-new-project", ADD, cx)
                            .border_t_1()
                            .border_color(c(pal::BORDER))
                            .pt(px(11.))
                            .child(text("＋  Создать проект", 15., pal::ACCENT)),
                    )
                    .child(
                        menu_link("day-links", &format!("calendar:links~{}", e.id), cx)
                            .child(text("Связать с задачами", 14., pal::ACCENT)),
                    );
        }
        div()
            .absolute()
            .inset_0()
            .id("today-overlay")
            .occlude()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x00000033))
            .child(panel)
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{Popup, dsl};
    #[test]
    fn selected_by_default_and_preserves_task_families() {
        let mut p = Popup::new(dsl::Component {
            children: [
                ("task_A", "task", ""),
                ("task_B", "task", "A"),
                ("page_C", "page", ""),
            ]
            .map(|(key, role, parent)| dsl::Component {
                id: key.into(),
                role: role.into(),
                meta: parent.into(),
                ..Default::default()
            })
            .to_vec(),
            ..Default::default()
        });
        assert_eq!(p.checked.len(), 3);
        p.toggle("page_C");
        assert_eq!(p.params("WORK")["page_C"], "false");
        p.toggle("task_B");
        assert!(p.checked.is_empty());
        p.toggle("task_A");
        assert_eq!(p.checked.len(), 2);
    }

    #[test]
    fn nested_wiki_pages_share_one_selection_and_leave_other_trees_untouched() {
        let mut p = Popup::new(dsl::Component {
            children: [
                ("ROOT", "ROOT"),
                ("BRANCH", "ROOT"),
                ("LEAF", "ROOT"),
                ("OTHER", "OTHER"),
            ]
            .map(|(id, root)| dsl::Component {
                id: format!("page_{id}"),
                role: "page".into(),
                badge: root.into(),
                ..Default::default()
            })
            .to_vec(),
            ..Default::default()
        });
        p.toggle("page_LEAF");
        assert_eq!(p.checked.len(), 1);
        assert!(p.checked.contains("page_OTHER"));
        p.toggle("page_ROOT");
        assert_eq!(p.checked.len(), 4);
    }
}
