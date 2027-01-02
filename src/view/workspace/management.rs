use super::*;

impl Workspace {
    pub(super) fn open_management(&mut self, cx: &mut Context<Self>) {
        self.overview = None;
        self.form = None;
        self.managing = true;
        if let Some(active) = &self.active {
            active.update(cx, |desk, cx| {
                desk.close_local_secrets(cx);
                desk.visible.set(false);
                desk.phrase_shown = false;
            });
        }
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        self.close_menu(cx);
    }

    pub(super) fn management_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = v_flex()
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(12.))
            .bg(c(pal::CARD));
        let editable = self.can_manage_spaces();
        for (i, space) in self.list.spaces.iter().enumerate() {
            let id = space.id.clone();
            let edit_id = id.clone();
            let current = id == self.list.current;
            rows = rows.child(
                h_flex()
                    .items_center()
                    .gap(px(14.))
                    .p(px(15.))
                    .when(i > 0, |r| r.border_t_1().border_color(c(pal::BORDER)))
                    .child(badge(&space.name, space.color, 38.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap(px(4.))
                            .child(
                                text(&space.name, 16., pal::TEXT)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(text(
                                if current {
                                    "Текущее пространство"
                                } else {
                                    "На этом компьютере"
                                },
                                13.,
                                if current { pal::ACCENT } else { pal::MUTED },
                            )),
                    )
                    .when(!current, |r| {
                        r.child(
                            Button::new(eid(format!("open-space-{i}")))
                                .outline()
                                .label("Открыть")
                                .accessibility_label(s(&format!(
                                    "Открыть пространство {}",
                                    space.name
                                )))
                                .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx))),
                        )
                    })
                    .when(editable, |r| {
                        r.child(
                            Button::new(eid(format!("edit-space-{i}")))
                                .ghost()
                                .icon(Icon::default().path("icons/pencil.svg").size(px(16.)))
                                .label("Изменить")
                                .accessibility_label(s(&format!(
                                    "Изменить пространство {}",
                                    space.name
                                )))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_form(Mode::Rename(edit_id.clone()), window, cx)
                                })),
                        )
                    }),
            );
        }
        let content=v_flex().w_full().max_w(px(760.)).flex_none().gap(px(18.))
            .child(Button::new("manage-back").ghost().self_start().label("‹ К пространству").on_click(cx.listener(|this,_,_,cx|this.close_overview(cx))))
            .child(h_flex().items_center().gap(px(12.)).flex_wrap()
                .child(text("Настройки пространств",25.,pal::TEXT).font_weight(FontWeight::BOLD).flex_1())
                .when(editable,|r|r.child(Button::new("space-new").primary().icon(Icon::default().path("icons/plus.svg").size(px(16.)))
                  .label(if self.list.pending.is_some(){"Продолжить создание"}else{"Новое пространство"})
                  .on_click(cx.listener(|this,_,win,cx|this.open_form(Mode::Create,win,cx))))))
            .child(rows)
            .child(text("Чтобы проверить подключение агента и права обмена, нажмите «Изменить» у текущего пространства.",14.,pal::MUTED));
        h_flex()
            .size_full()
            .child(rail_box().when_some(self.switcher(cx), |rail, button| rail.child(button)))
            .child(
                v_flex()
                    .id("space-management-scroll")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .items_center()
                    .p(px(28.))
                    .child(content),
            )
            .into_any_element()
    }
}
