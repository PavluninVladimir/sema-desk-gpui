use super::*;
pub(super) fn entry(
    id: String,
    label: &str,
    path: &'static str,
    selected: bool,
    indent: f32,
) -> Stateful<Div> {
    let ink = if selected { pal::ACCENT } else { pal::TEXT };
    div()
        .id(eid(id))
        .flex()
        .items_center()
        .w_full()
        .h(px(32.))
        .flex_none()
        .pl(px(9. + indent))
        .pr(px(6.))
        .gap(px(9.))
        .rounded(px(7.))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .role(accesskit::Role::Button)
        .aria_label(s(label))
        .focus_visible(|d| d.underline())
        .when(selected, |d| d.bg(c(pal::ACCENT_BG)))
        .when(!selected, |d| d.hover(|h| h.bg(c(pal::SUBTLE))))
        .child(
            Icon::default()
                .path(path)
                .size(px(16.))
                .text_color(c(if selected { ink } else { pal::MUTED })),
        )
        .child(
            text(label, 14., ink)
                .min_w_0()
                .flex_1()
                .truncate()
                .when(selected, |t| t.font_weight(FontWeight::SEMIBOLD)),
        )
}
impl Desk {
    pub(super) fn code_tree_top(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let mut products = v_flex()
            .id("repo-list")
            .max_h(relative(0.42))
            .overflow_y_scroll()
            .flex_none()
            .gap(px(2.))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        text(
                            if v.all_projects {
                                "Все проекты"
                            } else {
                                "Репозитории"
                            },
                            16.,
                            pal::TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Button::new("code-add")
                            .ghost()
                            .icon(Icon::default().path("icons/plus.svg").size(px(16.)))
                            .tooltip("Добавить репозиторий")
                            .accessibility_label("Добавить репозиторий")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_code(cx))),
                    ),
            );
        let paths = if v.all_projects {
            v.all_paths()
        } else {
            v.linked_paths(&self.screen)
        };
        for (i, p) in paths.iter().enumerate() {
            let group = v.links.get(p);
            let new_group = i == 0 || v.links.get(&paths[i - 1]) != group;
            if v.all_projects && new_group {
                let title = group
                    .map(|id| {
                        v.targets
                            .iter()
                            .find(|t| &t.0 == id)
                            .map(|t| t.1.as_str())
                            .unwrap_or("Связанный проект")
                    })
                    .unwrap_or("Без проекта");
                products = products.child(caption(title).ml(px(8.)).mt(px(7.)).mb(px(3.)));
            }
            let child = !new_group
                && i > 0
                && v.repo_name(&paths[i - 1]) == v.repo_name(p)
                && v.labels.get(p).is_some_and(|l| !l.part.is_empty());
            let label = if child {
                v.labels
                    .get(p)
                    .map(|l| l.part.as_str())
                    .filter(|x| !x.is_empty())
                    .unwrap_or_else(|| leaf(p))
            } else {
                v.repo_name(p)
            };
            let path = p.clone();
            let selected = if paths.contains(&v.key()) {
                p == &v.key()
            } else {
                p == &v.map.root
            };
            products = products.child(
                entry(
                    format!("repo-{i}"),
                    label,
                    v.repo_icon(p),
                    selected,
                    if child { 20. } else { 0. },
                )
                .aria_label(s(&v.repo_label(p)))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.load_code(path.clone(), None, cx)),
                ),
            );
        }
        products.into_any_element()
    }
    pub(super) fn code_tree_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let memory = v.map.memory_status();
        let key = v.key();
        let binding = v
            .links
            .get(&key)
            .and_then(|id| v.targets.iter().find(|t| &t.0 == id))
            .map(|(_, n)| format!("Проект · {n}"))
            .unwrap_or_else(|| {
                if v.links.contains_key(&key) {
                    "Изменить привязку".into()
                } else {
                    "Привязать к проекту".into()
                }
            });
        v_flex()
            .flex_none()
            .border_t_1()
            .border_color(c(pal::BORDER))
            .pt(px(7.))
            .gap(px(2.))
            .child(
                entry("code-bind".into(), &binding, "icons/link.svg", v.bind, 0.)
                    .child(
                        Icon::default()
                            .path("icons/chevron-right.svg")
                            .size(px(14.)),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.code_preserve_source(cx) {
                            return;
                        }
                        this.code_cancel_read();
                        this.code.bind = !this.code.bind;
                        this.code.profiles = false;
                        if this.code.bind {
                            this.code_targets(cx)
                        }
                        cx.notify()
                    })),
            )
            .child(
                entry(
                    "code-memory".into(),
                    &format!("Память · {memory}"),
                    "icons/brain.svg",
                    v.profiles,
                    0.,
                )
                .child(
                    Icon::default()
                        .path("icons/chevron-right.svg")
                        .size(px(14.)),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.code_preserve_source(cx) {
                        return;
                    }
                    this.code_cancel_read();
                    let v = &mut this.code;
                    v.profiles = !v.profiles;
                    v.pending_profiles = None;
                    v.pending_primary_profile = None;
                    v.pending_history_import = None;
                    v.bind = false;
                    cx.notify()
                })),
            )
            .into_any_element()
    }
}
