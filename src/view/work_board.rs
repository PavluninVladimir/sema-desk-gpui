use super::*;

#[derive(Clone)]
struct TaskDrag {
    title: String,
    moves: Vec<dsl::Action>,
    screen: String,
}

struct TaskPreview(String);
impl Render for TaskPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(c(pal::CARD))
            .rounded(px(8.))
            .p(px(12.))
            .child(text(&self.0, 14., pal::TEXT))
    }
}

impl Desk {
    pub(super) fn work_board(
        &self,
        board: &dsl::Component,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = h_flex().items_start().w_full().gap(px(8.));
        for (i, column) in board.children.iter().enumerate() {
            let action = format!("knowledge_{}", column.id);
            let mut list = v_flex()
                .id(eid(format!("{path}.{i}")))
                .flex_1()
                .min_w(px(0.))
                .min_h(px(180.))
                .gap(px(8.))
                .on_drop(cx.listener(move |this, drag: &TaskDrag, window, cx| {
                    if !this.busy
                        && this.screen == drag.screen
                        && let Some(a) = drag.moves.iter().find(|a| a.action == action)
                    {
                        this.run(a.clone(), HashMap::new(), false, window, cx);
                    }
                }))
                .child(text(&column.title, 14., pal::TEXT));
            if let Some(add) = column.actions.first() {
                list = list.child(self.button(add, format!("{path}.{i}.add"), true, cx));
            }
            for (j, card) in column.children.iter().enumerate() {
                let key = format!("{path}.{i}.{j}");
                let data = TaskDrag {
                    title: card.title.clone(),
                    screen: self.screen.clone(),
                    moves: card
                        .children
                        .iter()
                        .flat_map(|c| c.actions.clone())
                        .collect(),
                };
                list = list.child(
                    div()
                        .id(eid(key.clone()))
                        .w_full()
                        .on_drag(data, |drag, _, _, cx| {
                            cx.new(|_| TaskPreview(drag.title.clone()))
                        })
                        .child(self.comp(card, key, cx)),
                );
            }
            row = row.child(list);
        }
        row.into_any_element()
    }
}
