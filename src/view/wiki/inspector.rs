use super::*;

const HISTORY: &str = "tasks:personal~hub:versions:";
pub(super) fn route(id: &str) -> String {
    format!("{HISTORY}{id}")
}

impl Desk {
    pub(super) fn article_panel(
        &self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        tools: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = !doc.screen.starts_with("tasks:personal~wiki:view:");
        let mut side = v_flex()
            .size_full()
            .min_w_0()
            .border_l_1()
            .border_color(c(pal::BORDER))
            .child(
                h_flex()
                    .p(px(12.))
                    .child(
                        text(
                            if editing {
                                "Страница"
                            } else {
                                "Связи и действия"
                            },
                            16.,
                            pal::TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1(),
                    )
                    .child(
                        Button::new("close-article-panel")
                            .small()
                            .ghost()
                            .icon(Icon::default().path("icons/x.svg"))
                            .tooltip("Закрыть · Esc")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.wiki.extras = false;
                                cx.notify()
                            })),
                    ),
            );
        let mut body = v_flex()
            .id("article-info")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.))
            .gap(px(12.));
        if !w.backlinks.is_empty() {
            body = body.child(text("На эту страницу ссылаются", 14., pal::MUTED));
            for x in w.pages.iter().filter(|x| w.backlinks.contains(&x.id)) {
                body = body.child(h_flex().child(self.wiki_nav(
                    format!("back-{}", x.id),
                    &x.title,
                    view(&x.id),
                    false,
                    cx,
                )));
            }
        }
        if !editing {
            for (i, comp) in doc.components.iter().enumerate().skip(2) {
                if comp.kind == "button" {
                    for (j, a) in comp
                        .actions
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| !a.target.starts_with(HISTORY))
                    {
                        let act = a.clone();
                        let icon = match j {
                            0 => "icons/list-checks.svg",
                            1 => "icons/list.svg",
                            2 => "icons/file-text.svg",
                            3 => "icons/user.svg",
                            _ => "icons/link.svg",
                        };
                        body = body.child(
                            h_flex().child(
                                Button::new(eid(format!("wiki-tool-{i}-{j}")))
                                    .ghost()
                                    .small()
                                    .icon(Icon::default().path(icon))
                                    .label(s(&a.label))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        this.run(act.clone(), HashMap::new(), false, win, cx)
                                    })),
                            ),
                        );
                    }
                } else if comp.kind == "form" && matches!(comp.id.as_str(), "edge" | "link-task") {
                    let expanded = self.wiki.link_form == Some(i);
                    let label = if comp.id == "edge" {
                        "Привязать страницу"
                    } else {
                        "Привязать задачу"
                    };
                    body = body.child(
                        h_flex().child(
                            Button::new(eid(format!("show-links-{i}")))
                                .small()
                                .ghost()
                                .label(format!("{}  {label}", if expanded { "▾" } else { "▸" }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.wiki.link_form = (!expanded).then_some(i);
                                    cx.notify()
                                })),
                        ),
                    );
                    if expanded {
                        body = body.child(self.comp(comp, format!("c.{i}"), cx));
                    }
                } else {
                    body = body.child(self.comp(comp, format!("c.{i}"), cx));
                }
            }
        }
        side = side.child(body.child(tools));
        side.into_any_element()
    }

    pub(in crate::view) fn wiki_history(
        &self,
        doc: &dsl::Document,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = doc.screen.strip_prefix(HISTORY)?;
        let back = view(id);
        let revisions = doc.components.get(1..)?;
        if revisions.is_empty()
            || revisions.iter().any(|r| {
                r.kind != "section" || r.children.len() != 1 || r.children[0].kind != "text"
            })
        {
            return None;
        }
        let selected = self.wiki.revision.min(revisions.len() - 1);
        let version = &revisions[selected];
        let narrow = width < px(780.);
        let mut header = h_flex()
            .flex_none()
            .flex_wrap()
            .gap(px(12.))
            .p(px(10.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(
                Button::new("back-article")
                    .small()
                    .ghost()
                    .label("‹ К статье")
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(back.clone(), cx))),
            )
            .child(
                text("История версий", 16., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1(),
            );
        if selected > 0 {
            for a in &version.actions {
                header = header.child(self.button(a, "restore-version".into(), true, cx));
            }
        }
        let mut list = v_flex()
            .id("wiki-revisions")
            .flex_none()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(4.))
            .p(px(10.))
            .bg(c(pal::SURFACE))
            .when(narrow, |l| l.w_full().max_h(px(150.)))
            .when(!narrow, |l| l.w(px(310.)).h_full());
        for (i, r) in revisions.iter().enumerate() {
            list = list.child(
                v_flex()
                    .id(eid(format!("rev-{i}")))
                    .flex_none()
                    .cursor_pointer()
                    .rounded_md()
                    .p(px(10.))
                    .gap(px(5.))
                    .focusable()
                    .tab_stop(true)
                    .role(accesskit::Role::Button)
                    .aria_label(s(&r.title))
                    .hover(|el| el.bg(c(pal::CARD)))
                    .when(selected == i, |el| el.bg(c(pal::ACCENT_BG)))
                    .child(text(
                        &r.title,
                        14.,
                        if i == selected {
                            pal::ACCENT
                        } else {
                            pal::TEXT
                        },
                    ))
                    .child(
                        text(
                            if i == 0 {
                                "Текущая версия"
                            } else {
                                &r.caption
                            },
                            13.,
                            pal::MUTED,
                        )
                        .truncate(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wiki.revision = i;
                        cx.notify()
                    })),
            );
        }
        let raw = &version.children[0].text;
        let mut w = WikiWorkspace::default();
        w.current.id = id.into();
        w.current.version = -(selected as i64) - 1;
        let paper = div()
            .id(eid(format!("revision-{id}-{selected}")))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .when(!narrow, |d| d.h_full())
            .when(narrow, |d| d.w_full())
            .p(px(22.))
            .child(
                v_flex()
                    .flex_none()
                    .w_full()
                    .gap(px(16.))
                    .child(text(&version.caption, 28., pal::TEXT).font_weight(FontWeight::BOLD))
                    .child(self.wiki_markdown(&w, &raw[diagram_objects::body_start(raw)..], 0, cx)),
            );
        let content = if narrow {
            v_flex()
        } else {
            h_flex().items_start()
        };
        Some(
            v_flex()
                .size_full()
                .bg(c(pal::CARD))
                .children(self.bars(cx))
                .child(header)
                .child(
                    content
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(paper)
                        .when(narrow, |el| el.flex_col_reverse())
                        .child(list),
                )
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn history_targets_the_page() {
        assert_eq!(super::route("ABC"), "tasks:personal~hub:versions:ABC");
    }
}
