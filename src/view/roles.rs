use super::*;

pub(super) fn select_label(value: &str, action: &str) -> String {
    if value.is_empty() || value == "нет" {
        return match action {
            "set_role_spare" | "set_default_spare" => "Без запасной",
            "set_role_model" => "Не назначена",
            _ if value.is_empty() => "Выбрать",
            _ => "Нет",
        }
        .into();
    }
    value.to_owned()
}

impl Desk {
    pub(super) fn role_title(
        &self,
        row: &dsl::Component,
        path: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut title = h_flex().gap(px(4.)).items_center().min_w(px(0.)).w_full();
        let name = row.name().to_owned();
        title = title.child(text(&name, 13., pal::TEXT).flex_1().min_w(px(0.)));
        if !row.children.is_empty() {
            let id = row.id.clone();
            let handle = cx.weak_entity();
            let help = format!("Настроить · {name}");
            let key = format!("{path}-preferences");
            title = title.child(
                Button::new(eid(key))
                    .small()
                    .ghost()
                    .icon(Icon::default().path("icons/settings.svg").size(px(15.)))
                    .tooltip(s(&help))
                    .accessibility_label(s(&help))
                    .on_click(move |_, win, cx| {
                        let id = id.clone();
                        let handle = handle.clone();
                        let name = name.clone();
                        win.open_dialog(cx, move |dialog, win, cx| {
                            let body = handle
                                .update(cx, |this, cx| {
                                    let row = this
                                        .doc
                                        .as_ref()?
                                        .components
                                        .iter()
                                        .find(|c| c.id == "roles-table")?
                                        .children
                                        .iter()
                                        .find(|c| c.id == id)?
                                        .clone();
                                    let mut body = v_flex().min_w(px(0.)).gap(px(8.));
                                    if !row.caption.is_empty() {
                                        body = body.child(text(&row.caption, 13., pal::MUTED));
                                    }
                                    if let Some(select) =
                                        row.cells.first().and_then(|c| c.select.clone())
                                    {
                                        let field = dsl::Component {
                                            kind: "row".into(),
                                            subtitle: "Модель".into(),
                                            selects: vec![select],
                                            ..Default::default()
                                        };
                                        body =
                                            body.child(this.row(&field, "role-model".into(), cx));
                                    }
                                    for (i, cfg) in row.children.iter().enumerate() {
                                        body = body.child(
                                            div().border_t_1().border_color(c(pal::BORDER)).child(
                                                this.comp(cfg, format!("role-preference-{i}"), cx),
                                            ),
                                        );
                                    }
                                    if let Some(error) = &this.error {
                                        body = body.child(text(error, 12., pal::ALERT));
                                    }
                                    Some(body.into_any_element())
                                })
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| {
                                    text(
                                        "Настройки изменились. Откройте роль снова.",
                                        13.,
                                        pal::MUTED,
                                    )
                                    .into_any_element()
                                });
                            dialog
                                .title(s(&name))
                                .width(px(610.))
                                .bg(c(pal::CARD))
                                .child(
                                    div()
                                        .id("role-options")
                                        .max_h(win.viewport_size().height - px(180.))
                                        .overflow_y_scroll()
                                        .child(body),
                                )
                        });
                    }),
            );
        }
        title.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_roles_are_unambiguous() {
        assert_eq!(super::select_label("нет", "set_default_spare"), "Без запасной");
        assert_eq!(super::select_label("нет", "set_role_model"), "Не назначена");
        assert_eq!(super::select_label("нет", "set_role_spare"), "Без запасной");
        assert_eq!(super::select_label("нет", "save_settings"), "Нет");
        assert_eq!(super::select_label("30 с", "set_role_timeout"), "30 с");
    }
}
