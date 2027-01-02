use super::*;
pub(super) type Row = (Entity<InputState>, Entity<InputState>);
#[derive(serde::Deserialize, serde::Serialize)]
struct Field {
    name: String,
    value: String,
}
fn row(field: Field, win: &mut Window, cx: &mut Context<Desk>) -> Row {
    (
        cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("Название поля")
                .default_value(field.name)
        }),
        cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("Значение")
                .default_value(field.value)
        }),
    )
}
impl Desk {
    pub(super) fn init_extras(&mut self, raw: &str, win: &mut Window, cx: &mut Context<Self>) {
        if self.extras.is_some() {
            return;
        }
        self.extras = serde_json::from_str::<Vec<Field>>(raw)
            .ok()
            .map(|fields| fields.into_iter().map(|f| row(f, win, cx)).collect());
    }
    pub(super) fn extra_values(&self, cx: &App) -> Option<String> {
        let fields: Vec<_> = self
            .extras
            .as_ref()?
            .iter()
            .map(|(n, v)| Field {
                name: n.read(cx).value().trim().to_owned(),
                value: v.read(cx).value().trim().to_owned(),
            })
            .filter(|f| !f.name.is_empty() || !f.value.is_empty())
            .collect();
        serde_json::to_string(&fields).ok()
    }
    pub(super) fn extra_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(rows) = &self.extras else {
            return text(
                "Поля не прочитаны. Сохранённые значения останутся без изменений.",
                13.,
                pal::MUTED,
            )
            .into_any_element();
        };
        let mut col = v_flex().gap(px(8.));
        for (i, (n, v)) in rows.iter().enumerate() {
            col = col.child(
                h_flex()
                    .gap(px(8.))
                    .child(div().w(relative(0.35)).child(Input::new(n)))
                    .child(div().min_w_0().flex_1().child(Input::new(v)))
                    .child(
                        Button::new(eid(format!("remove-extra-{i}")))
                            .ghost()
                            .icon(Icon::default().path("icons/trash-2.svg"))
                            .tooltip("Удалить поле")
                            .accessibility_label(s(&format!("Удалить поле {}", i + 1)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(rows) = this.extras.as_mut().filter(|r| i < r.len()) {
                                    rows.remove(i);
                                }
                                cx.notify()
                            })),
                    ),
            );
        }
        if rows.len() < 30 {
            col = col.child(
                h_flex().child(
                    Button::new("add-extra")
                        .ghost()
                        .icon(Icon::default().path("icons/plus.svg"))
                        .label("Добавить поле")
                        .on_click(cx.listener(|this, _, win, cx| {
                            if let Some(rows) = this.extras.as_mut().filter(|r| r.len() < 30) {
                                rows.push(row(
                                    Field {
                                        name: String::new(),
                                        value: String::new(),
                                    },
                                    win,
                                    cx,
                                ));
                            }
                            cx.notify()
                        })),
                ),
            );
        }
        col.into_any_element()
    }
}
