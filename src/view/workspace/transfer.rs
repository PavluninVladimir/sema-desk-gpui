use super::*;
use crate::api::transfer::{Connection, Preview, Receipt};
use anyhow::Result;

enum Outcome {
    Connected(Connection),
    Prepared(Preview),
    Done(Receipt),
    Cancelled { close: bool, result: Result<()> },
}

enum Action {
    Apply,
    Cancel { close: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Activity {
    #[default]
    Ready,
    Running,
    ConfirmClose,
    ConfirmRollback,
}

impl Activity {
    fn request_close(&mut self, pending: bool) -> bool {
        match *self {
            Self::Ready if pending => *self = Self::ConfirmClose,
            Self::Ready => return true,
            Self::ConfirmClose | Self::ConfirmRollback => *self = Self::Ready,
            Self::Running => (),
        }
        false
    }
}
pub(super) struct Wizard {
    source: Client,
    name: String,
    address: Entity<InputState>,
    key: Entity<InputState>,
    ca: Entity<InputState>,
    receipt_number: Entity<InputState>,
    linked: Option<Connection>,
    selected: Vec<String>,
    preview: Option<Preview>,
    receipt: Option<Receipt>,
    activity: Activity,
    confirmation_focus: FocusHandle,
    focus_confirmation: bool,
    cancel_failed: bool,
    error: Option<String>,
}
fn label(id: &str) -> &'static str {
    match id {
        "tasks" => "Личные задачи",
        "calendar" => "Свои события календаря",
        "notes" => "Страницы Вики",
        _ => "Недоступный раздел",
    }
}

fn operation_number(id: &str) -> impl IntoElement {
    let id = id.to_owned();
    h_flex()
        .gap(px(8.))
        .items_center()
        .child(text(&format!("Номер операции · {id}"), 13., pal::TEXT))
        .child(
            Button::new("transfer-copy-number")
                .outline()
                .label("Скопировать номер")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))
                }),
        )
}

impl Wizard {
    pub(super) fn new(
        source: Client,
        name: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address =
            cx.new(|cx| InputState::new(w, cx).placeholder("https://server.example:8443"));
        let key = Self::key_input(w, cx);
        let ca = cx.new(|cx| {
            InputState::new(w, cx).placeholder("Необязательно · полный путь к сертификату PEM")
        });
        let receipt_number = cx.new(|cx| InputState::new(w, cx).placeholder("Номер операции"));
        Self {
            source,
            name,
            address,
            key,
            ca,
            receipt_number,
            linked: None,
            selected: vec![],
            preview: None,
            receipt: None,
            activity: Activity::Ready,
            confirmation_focus: cx.focus_handle(),
            focus_confirmation: false,
            cancel_failed: false,
            error: None,
        }
    }

    fn key_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| {
            let input = InputState::new(window, cx)
                .masked(true)
                .placeholder("Ключ владельца целевого пространства");
            debug_assert!(input.presentation().is_masked());
            input
        })
    }

    pub(super) fn focus(&self, cx: &App) -> FocusHandle {
        self.address.read(cx).focus_handle(cx)
    }

    pub(super) fn busy(&self) -> bool {
        self.activity == Activity::Running
    }

    pub(super) fn request_close(&mut self, cx: &mut Context<Self>) -> bool {
        let old = self.activity;
        let leave = self
            .activity
            .request_close(self.preview.is_some() && self.receipt.is_none());
        if self.activity != old {
            self.focus_confirmation = self.activity == Activity::ConfirmClose;
            cx.notify();
        }
        leave
    }

    fn run(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<Outcome> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        self.activity = Activity::Running;
        self.cancel_failed = false;
        self.error = None;
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let id = this.entity_id();
            let close = this.update(cx, |this, cx| {
                this.activity = Activity::Ready;
                let mut leave_wizard = false;
                match answer {
                    Ok(Outcome::Connected(c)) => this.linked = Some(c),
                    Ok(Outcome::Prepared(p)) => this.preview = Some(p),
                    Ok(Outcome::Done(r)) => {
                        this.preview = None;
                        this.receipt = Some(r);
                    }
                    Ok(Outcome::Cancelled {
                        close,
                        result: Ok(()),
                    }) => {
                        this.preview = None;
                        this.selected.clear();
                        leave_wizard = close;
                    }
                    Ok(Outcome::Cancelled {
                        close,
                        result: Err(e),
                    }) => {
                        if close {
                            this.activity = Activity::ConfirmClose;
                            this.focus_confirmation = true;
                        }
                        this.cancel_failed = true;
                        this.error = Some(e.to_string());
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
                leave_wizard
            });
            if matches!(close, Ok(true)) {
                let _ = cx.update(|cx| finish_transfer(id, cx));
            }
        })
        .detach();
        cx.notify()
    }
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let source = self.source.clone();
        let address = self.address.read(cx).value().to_string();
        let key = self.key.read(cx).value().to_string();
        let ca = self.ca.read(cx).value().to_string();
        self.key = Self::key_input(window, cx);
        self.run(cx, move || {
            Connection::connect(source, address, key, ca).map(Outcome::Connected)
        })
    }
    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy() || self.preview.is_some() {
            return;
        }
        if self.selected.contains(&id) {
            self.selected.retain(|v| v != &id)
        } else {
            self.selected.push(id)
        }
        self.error = None;
        cx.notify()
    }
    fn prepare(&mut self, cx: &mut Context<Self>) {
        if self.preview.is_some() || self.receipt.is_some() || self.selected.is_empty() {
            return;
        }
        let Some(link) = self.linked.clone() else {
            return;
        };
        let ids = self.selected.clone();
        self.run(cx, move || link.prepare(ids).map(Outcome::Prepared))
    }

    fn open_receipt(&mut self, cx: &mut Context<Self>) {
        if self.preview.is_some() || self.receipt.is_some() {
            return;
        }
        let Some(link) = self.linked.clone() else {
            return;
        };
        let id = self.receipt_number.read(cx).value().to_string();
        self.run(cx, move || link.receipt(&id).map(Outcome::Done));
    }

    fn rollback(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (Some(link), Some(receipt)) = (self.linked.clone(), self.receipt.clone()) else {
            return;
        };
        if self.activity != Activity::ConfirmRollback {
            self.activity = Activity::ConfirmRollback;
            self.focus_confirmation = true;
            cx.notify();
            return;
        }
        self.run(cx, move || link.rollback(&receipt).map(Outcome::Done));
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (Some(link), Some(plan)) = (self.linked.clone(), self.preview.clone()) else {
            return;
        };
        self.run(cx, move || match action {
            Action::Cancel { close } => Ok(Outcome::Cancelled {
                close,
                result: link.cancel(&plan),
            }),
            Action::Apply => link.confirm(&plan).map(Outcome::Done),
        })
    }

    fn leave_unconfirmed(&mut self) -> bool {
        if !self.cancel_failed || self.activity != Activity::ConfirmClose {
            return false;
        }
        self.preview = None;
        self.activity = Activity::Ready;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Activity;

    #[test]
    fn a_running_request_blocks_navigation_with_or_without_a_plan() {
        let mut activity = Activity::Running;
        assert!(!activity.request_close(false));
        assert!(!activity.request_close(true));
        assert_eq!(activity, Activity::Running);
    }

    #[test]
    fn closing_a_pending_plan_offers_cancellation_and_can_be_dismissed() {
        let mut activity = Activity::Ready;
        assert!(!activity.request_close(true));
        assert_eq!(activity, Activity::ConfirmClose);
        assert!(!activity.request_close(true));
        assert_eq!(activity, Activity::Ready);
        assert!(activity.request_close(false));
    }

    #[test]
    fn closing_during_rollback_confirmation_preserves_the_receipt() {
        let mut activity = Activity::ConfirmRollback;
        assert!(!activity.request_close(false));
        assert_eq!(activity, Activity::Ready);
        assert!(activity.request_close(false));
    }
}
impl Render for Wizard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_confirmation) {
            window.focus(&self.confirmation_focus, cx);
        }
        let busy = self.busy();
        let close_prompt = self.activity == Activity::ConfirmClose;
        let rollback_prompt = self.activity == Activity::ConfirmRollback;
        let mut card = v_flex()
            .w_full()
            .max_w(px(670.))
            .rounded(px(12.))
            .bg(c(pal::CARD))
            .p(px(22.))
            .gap(px(14.))
            .child(text(&format!("Источник · {}", self.name), 14., pal::MUTED));
        if let Some(link) = &self.linked {
            card = card
                .child(text(&format!("Куда · {}", link.origin()), 16., pal::TEXT))
                .child(text(
                    &format!("Пространство · {}", link.destination),
                    13.,
                    pal::MUTED,
                ));
            if let Some(receipt) = &self.receipt {
                let applied = receipt.state == "applied";
                card = card.child(text(
                    if applied {
                        "Перенос завершён"
                    } else {
                        "Откат выполнен"
                    },
                    18.,
                    pal::OK,
                ));
                card = card.child(operation_number(&receipt.id));
                if applied {
                    card = card.child(text(
                        &format!(
                            "Добавлено {} · пропущено повторов {}",
                            receipt.inserted.total(),
                            receipt.duplicates.total()
                        ),
                        14.,
                        pal::TEXT,
                    )).child(text("Сохраните номер операции. Чтобы открыть квитанцию позже, снова подключитесь к этому получателю из исходного пространства с тем же ключом владельца.", 13., pal::MUTED));
                    if rollback_prompt {
                        card = card
                            .child(text("На сервере будут удалены только добавленные этим переносом записи. При наличии изменений откат остановится.", 14., pal::ALERT))
                            .child(Button::new("transfer-keep").outline().label("Оставить записи")
                                .track_focus(&self.confirmation_focus)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.activity = Activity::Ready;
                                    cx.notify();
                                })));
                    }
                    card = card.child(
                        Button::new("transfer-rollback")
                            .outline()
                            .disabled(busy)
                            .label(if rollback_prompt {
                                "Подтвердить откат"
                            } else {
                                "Откатить перенос…"
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.rollback(cx))),
                    );
                }
            } else if let Some(plan) = &self.preview {
                card = card.child(operation_number(&plan.id));
                for section in &plan.sections {
                    card = card.child(text(
                        &format!("{} · {}", label(&section.id), section.count),
                        15.,
                        pal::TEXT,
                    ));
                }
                if close_prompt {
                    card = card
                        .child(text(
                            "Отменить подготовку переноса и вернуться в пространство?",
                            16.,
                            pal::TEXT,
                        ))
                        .child(
                            Button::new("transfer-continue")
                                .primary()
                                .label("Остаться в мастере")
                                .track_focus(&self.confirmation_focus)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.activity = Activity::Ready;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("transfer-cancel-close")
                                .outline()
                                .label("Отменить подготовку и выйти")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.act(Action::Cancel { close: true }, cx)
                                })),
                        );
                    if self.cancel_failed {
                        let wizard = cx.weak_entity();
                        card = card
                            .child(text("Отзыв не подтверждён. Скопируйте номер операции, чтобы проверить результат после повторного подключения.", 14., pal::ALERT))
                            .child(Button::new("transfer-leave-unconfirmed").ghost().label("Выйти без подтверждения отмены")
                                .on_click(move |_, _, cx| {
                                    if matches!(wizard.update(cx, |this, _| this.leave_unconfirmed()), Ok(true)) {
                                        finish_transfer(wizard.entity_id(), cx);
                                    }
                                }));
                    }
                } else {
                    card = card
                        .child(text(&format!("Подтвердите до {}", plan.expires_at), 13., pal::MUTED))
                        .child(text("Будут скопированы выбранные записи и связанные проекты. Исходные данные останутся в этом пространстве.", 14., pal::TEXT))
                        .child(Button::new("transfer-confirm").primary().disabled(busy)
                            .label(if self.error.is_some() { "Проверить и повторить перенос" } else { "Подтвердить перенос" })
                            .on_click(cx.listener(|this, _, _, cx| this.act(Action::Apply, cx))))
                        .child(Button::new("transfer-cancel").outline().disabled(busy).label("Отменить подготовку")
                            .on_click(cx.listener(|this, _, _, cx| this.act(Action::Cancel { close: false }, cx))));
                }
            } else {
                card = card.child(text("Выберите разделы для копирования", 18., pal::TEXT));
                for section in link.sections() {
                    let id = section.id.clone();
                    let selected = self.selected.contains(&id);
                    card = card.child(
                        Button::new(eid(format!("transfer-section-{id}")))
                            .outline()
                            .selected(selected)
                            .disabled(!section.available || busy)
                            .label(s(&format!(
                                "{} · {}{}",
                                label(&id),
                                section.count,
                                if selected { " · выбрано" } else { "" }
                            )))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)),
                            ),
                    );
                    if !section.available && !section.reason.is_empty() {
                        card = card.child(text(&section.reason, 13., pal::MUTED));
                    }
                }
                card = card
                    .child(text("На этом шаге передаются только параметры запроса. Для копирования понадобится отдельное подтверждение.", 13., pal::MUTED))
                    .child(Button::new("transfer-prepare").primary().disabled(self.selected.is_empty() || busy).label("Посмотреть состав")
                        .on_click(cx.listener(|this, _, _, cx| this.prepare(cx))))
                    .child(Button::new("transfer-unlink").ghost().disabled(busy).label("Сменить получателя")
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !this.busy() {
                                this.linked = None;
                                this.selected.clear();
                                this.receipt_number.update(cx, |input, cx| input.set_value("", window, cx));
                                this.error = None;
                                window.focus(&this.focus(cx), cx);
                                cx.notify();
                            }
                        })))
                    .child(div().h(px(1.)).bg(c(pal::BORDER)))
                    .child(text("Квитанция прежнего переноса", 16., pal::TEXT))
                    .child(Input::new(&self.receipt_number).aria_label("Номер операции").disabled(busy))
                    .child(Button::new("transfer-open-receipt").outline().disabled(busy).label("Открыть квитанцию")
                        .on_click(cx.listener(|this, _, _, cx| this.open_receipt(cx))));
            }
        } else {
            card = card
                .child(text("Подключить своё пространство", 18., pal::TEXT))
                .child(text("Адрес сервера", 13., pal::MUTED))
                .child(Input::new(&self.address).aria_label("Адрес сервера").disabled(busy))
                .child(text("Ключ владельца", 13., pal::MUTED))
                .child(Input::new(&self.key).aria_label("Ключ владельца").disabled(busy))
                .child(text("Сертификат центра для частного сервера", 13., pal::MUTED))
                .child(Input::new(&self.ca).aria_label("Путь к публичному сертификату").disabled(busy))
                .child(text("Проверьте адрес перед отправкой ключа. Ключ хранится в памяти мастера. Для копирования понадобится отдельное подтверждение.", 13., pal::MUTED))
                .child(Button::new("transfer-connect").primary().disabled(busy).label("Проверить доступ")
                    .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))));
        }
        if busy {
            card = card.child(text(
                "Выполняется запрос… Подождите перед выходом из мастера.",
                14.,
                pal::MUTED,
            ))
        }
        if let Some(e) = &self.error {
            card = card.child(text(e, 14., pal::ALERT))
        }
        v_flex()
            .size_full()
            .bg(c(pal::BG))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(12.))
                    .items_center()
                    .p(px(14.))
                    .child(
                        Button::new("transfer-back")
                            .ghost()
                            .disabled(busy || close_prompt)
                            .label("К пространству")
                            .on_click(|_, _, cx| {
                                return_from_transfer(cx);
                            }),
                    )
                    .child(
                        text("Перенос на сервер", 21., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(
                div()
                    .id("transfer-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().items_center().p(px(18.)).child(card)),
            )
    }
}
