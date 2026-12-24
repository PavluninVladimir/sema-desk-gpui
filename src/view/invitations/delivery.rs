use super::*;
use std::time::Instant;

const GRACE: Duration = Duration::from_secs(8);
#[derive(Default)]
pub(in crate::view) struct Outbox {
    serial: u64,
    items: Vec<Reply>,
    // Только подтверждённые решения текущего сеанса. Старый снимок Exchange
    // не должен снова превращать уже обработанное приглашение в новое.
    sent: std::collections::VecDeque<Receipt>,
}
struct Receipt {
    target: String,
    version: String,
    date: String,
    role: String,
    title: String,
    status: String,
    answer: String,
}
impl Receipt {
    fn matches(&self, e: &dsl::Component) -> bool {
        target(e) == Some(self.target.as_str()) && self.version == e.id && self.role == e.role
    }
}
struct Reply {
    serial: u64,
    target: String,
    version: String,
    title: String,
    date: String,
    role: String,
    queued: Instant,
    request: Option<ActionRequest>,
}
impl Reply {
    fn remaining(&self, now: Instant) -> u64 {
        GRACE
            .saturating_sub(now.saturating_duration_since(self.queued))
            .as_secs_f64()
            .ceil() as u64
    }
    fn take_ready(&mut self, now: Instant) -> Option<ActionRequest> {
        if self.remaining(now) > 0 {
            return None;
        }
        self.request.take()
    }
}
pub(super) fn target(e: &dsl::Component) -> Option<&str> {
    e.actions.first()?.target.strip_prefix("calendar:event~")
}
fn current<'a>(
    agenda: &'a dsl::Component,
    id: &str,
) -> Option<(&'a dsl::Component, &'a dsl::Component)> {
    agenda.children.iter().find_map(|day| {
        day.children
            .iter()
            .find(|e| target(e) == Some(id))
            .map(|e| (day, e))
    })
}
impl Outbox {
    pub(in crate::view) fn delivery_status(&self, e: &dsl::Component) -> Option<&str> {
        if self
            .items
            .iter()
            .any(|r| Some(r.target.as_str()) == target(e))
        {
            return Some("Ответ в очереди на отправку");
        }
        self.sent
            .iter()
            .find(|r| r.matches(e))
            .map(|r| r.status.as_str())
    }
    pub(super) fn contains(&self, e: &dsl::Component) -> bool {
        self.delivery_status(e).is_some()
    }
    pub(in crate::view) fn confirmed_answer(&self, e: &dsl::Component) -> Option<&str> {
        self.sent
            .iter()
            .find(|r| r.matches(e))
            .map(|r| r.answer.as_str())
    }
    fn confirm(&mut self, r: Reply, status: String, answer: String) {
        self.sent.retain(|v| v.target != r.target);
        self.sent.push_front(Receipt {
            target: r.target,
            version: r.version,
            role: r.role,
            date: r.date,
            title: r.title,
            status,
            answer,
        });
        self.sent.truncate(100);
    }
    pub(super) fn confirmations(
        &self,
        agenda: &dsl::Component,
        hidden: &HashSet<String>,
    ) -> Vec<AnyElement> {
        self.sent
            .iter()
            .filter(|r| {
                !hidden.contains(&r.role)
                    && r.date >= agenda.id
                    && r.date < agenda.meta
                    && current(agenda, &r.target)
                        .is_none_or(|(_, e)| r.matches(e) || e.style != "invitation")
            })
            .map(|r| {
                v_flex()
                    .p(px(12.))
                    .rounded(px(12.))
                    .gap(px(4.))
                    .border_1()
                    .border_color(c(pal::BORDER))
                    .child(text(&r.title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(text(&calendar_sync::when(&r.date), 12., pal::MUTED))
                    .child(text(&r.status, 12., pal::OK))
                    .into_any_element()
            })
            .collect()
    }
    pub(in crate::view) fn clear(&mut self) {
        self.items.clear();
        self.sent.clear();
    }
    fn cancel(&mut self, serial: u64) -> Option<Reply> {
        let i = self
            .items
            .iter()
            .position(|v| v.serial == serial && v.request.is_some())?;
        Some(self.items.remove(i))
    }
}
impl Desk {
    pub(super) fn focus_invitation(&mut self, answered: bool, cx: &mut Context<Self>) {
        self.schedule_state.clear_choice();
        self.proposed_invitation = None;
        if answered {
            return;
        }
        if let Some((day, e)) = self
            .doc
            .as_deref()
            .and_then(calendar_sync::snapshot)
            .and_then(|a| {
                visible(a, answered).into_iter().find(|(_, e)| {
                    !self.hidden_calendars.contains(&e.role) && !self.replies.contains(e)
                })
            })
        {
            self.select_meeting(e.clone(), day.id.clone(), cx);
        }
    }
    fn undo_reply(&mut self, serial: u64, cx: &mut Context<Self>) {
        let Some(item) = self.replies.cancel(serial) else {
            return;
        };
        if let Some((day, e)) = self
            .doc
            .as_deref()
            .and_then(calendar_sync::snapshot)
            .and_then(|a| current(a, &item.target))
        {
            self.sidebar_visible = true;
            self.invitation_tab = Some(e.tint != "NoResponseReceived");
            self.select_meeting(e.clone(), day.id.clone(), cx);
        }
        self.info = Some("Отправка ответа отменена".into());
        cx.notify();
    }
    pub(in crate::view) fn reply_bars(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = Instant::now();
        self.replies
            .items
            .iter()
            .map(|r| {
                let serial = r.serial;
                let seconds = r.remaining(now);
                let waiting = r.request.is_some() && seconds > 0;
                let label = if waiting {
                    format!("Ответ уйдёт через {seconds} с")
                } else {
                    "Отправляем ответ…".into()
                };
                h_flex()
                    .flex_none()
                    .w_full()
                    .p(px(8.))
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(c(pal::ACCENT_BG))
                    .child(
                        text(
                            &format!(
                                "{} · {}",
                                r.title,
                                r.request
                                    .as_ref()
                                    .map(|req| if req.params.contains_key("start") {
                                        "Предложить время"
                                    } else {
                                        match req.params.get("answer").map(String::as_str) {
                                            Some("Accept") => "Принять",
                                            Some("Decline") => "Отклонить",
                                            _ => "Возможно",
                                        }
                                    })
                                    .unwrap_or("Ответ")
                            ),
                            12.,
                            pal::TEXT,
                        )
                        .flex_1()
                        .min_w(px(0.))
                        .truncate(),
                    )
                    .child(text(&label, 12., pal::ACCENT))
                    .when(waiting, |bar| {
                        bar.child(
                            Button::new(eid(format!("undo-reply-{serial}")))
                                .outline()
                                .small()
                                .label("Отменить")
                                .on_click(
                                    cx.listener(move |desk, _, _, cx| desk.undo_reply(serial, cx)),
                                ),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }
    pub(in crate::view) fn queue_reply(
        &mut self,
        a: dsl::Action,
        params: HashMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        let Some((day, e)) = self
            .doc
            .as_deref()
            .and_then(calendar_sync::snapshot)
            .and_then(|s| current(s, &a.target))
            .filter(|(_, e)| {
                e.style == "invitation" && e.dot != "local" && params.get("version") == Some(&e.id)
            })
        else {
            self.error = Some("Приглашение изменилось. Откройте его заново.".into());
            cx.notify();
            return;
        };
        if self.replies.contains(e) {
            return;
        }
        self.error = None;
        self.replies.serial += 1;
        let serial = self.replies.serial;
        let request = ActionRequest {
            screen: self.screen.clone(),
            filter: self.filter.clone(),
            action: a.action,
            target: a.target.clone(),
            params,
        };
        self.replies.items.push(Reply {
            serial,
            target: a.target,
            version: e.id.clone(),
            title: e.title.clone(),
            date: day.id.clone(),
            role: e.role.clone(),
            queued: Instant::now(),
            request: Some(request),
        });
        self.pending = None;
        if let Some(answered) = self
            .invitation_tab
            .filter(|_| !self.schedule_state.full_meeting())
        {
            self.focus_invitation(answered, cx);
        }
        cx.notify();
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let waiting = weak
                    .update(cx, |desk, cx| desk.tick_reply(serial, cx))
                    .unwrap_or(false);
                if !waiting {
                    break;
                }
            }
        })
        .detach();
    }
    fn tick_reply(&mut self, serial: u64, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.replies.items.iter_mut().find(|r| r.serial == serial) else {
            return false;
        };
        let Some(req) = r.take_ready(Instant::now()) else {
            cx.notify();
            return true;
        };
        // При переходе на другой экран версию всё равно проверяет сервер перед EWS.
        if self
            .doc
            .as_deref()
            .and_then(calendar_sync::snapshot)
            .and_then(|a| current(a, &r.target))
            .is_some_and(|(_, e)| e.id != r.version || e.style != "invitation" || e.dot == "local")
        {
            self.replies.items.retain(|v| v.serial != serial);
            self.error = Some("Приглашение изменилось. Ответ не отправлен.".into());
            cx.notify();
            return false;
        }
        let Some(client) = self.client.clone() else {
            self.replies.clear();
            cx.notify();
            return false;
        };
        let screen = req.screen.clone();
        let proposed = req.params.contains_key("start");
        let answer = req.params.get("answer").cloned().unwrap_or_default();
        let mut status = match answer.as_str() {
            "Accept" => "Принято",
            "Decline" => "Отклонено",
            _ => "Возможно",
        }
        .to_owned();
        if req.params.get("scope").is_some_and(|s| s == "series") {
            status.push_str(" · вся серия");
        }
        if let Some((date, start)) = req.params.get("start").and_then(|v| v.split_once('T')) {
            status.push_str(&format!(
                " · предложено {} в {start}",
                calendar_sync::when(date)
            ));
        }
        let generation = self.request_generation;
        let job = cx
            .background_executor()
            .spawn(async move { client.action(&req) });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |desk, cx| {
                let Some(i) = desk.replies.items.iter().position(|r| r.serial == serial) else {
                    return;
                };
                let item = desk.replies.items.remove(i);
                desk.etag = None;
                match result {
                    Ok(doc) => {
                        desk.replies.confirm(item, status, answer);
                        if desk.screen == screen
                            && generation == desk.request_generation
                            && !desk.busy
                            && desk.pending.is_none()
                        {
                            desk.request_generation += 1;
                            desk.apply(doc, screen);
                        }
                        desk.info = Some(
                            if proposed {
                                "Предложение отправлено организатору."
                            } else {
                                "Ответ отправлен организатору."
                            }
                            .into(),
                        );
                    }
                    Err(e) => {
                        let reason = format!("{e:#}");
                        desk.error = Some(format!("{} · {}", item.title, reason));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn queued() -> Reply {
        Reply {
            serial: 1,
            target: "a".into(),
            version: "v1".into(),
            title: String::new(),
            date: "2026-12-24".into(),
            role: "ews:test".into(),
            queued: Instant::now(),
            request: Some(ActionRequest {
                action: "desk_invitation_reply".into(),
                target: "a".into(),
                screen: "calendar:week".into(),
                filter: Default::default(),
                params: HashMap::from([
                    ("scope".into(), "series".into()),
                    ("answer".into(), "Decline".into()),
                ]),
            }),
        }
    }
    #[::core::prelude::v1::test]
    fn old_snapshot_cannot_reopen_a_confirmed_invitation() {
        let mut out = Outbox::default();
        let mut item = dsl::Component {
            style: "invitation".into(),
            id: "v1".into(),
            role: "ews:test".into(),
            actions: vec![dsl::Action {
                target: "calendar:event~a".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(out.confirmed_answer(&item), None);
        out.confirm(queued(), "Отклонено".into(), "Decline".into());
        assert_eq!(out.confirmed_answer(&item), Some("Decline"));
        assert!(out.contains(&item));
        item.id = "v2".into();
        assert!(!out.contains(&item));
        assert_eq!(out.confirmed_answer(&item), None);
        out.clear();
        assert!(out.sent.is_empty());
    }
    #[::core::prelude::v1::test]
    fn cancellation_removes_delivery_and_stale_timer_cannot_take_new_reply() {
        let mut out = Outbox::default();
        out.items.push(queued());
        assert!(out.cancel(1).is_some());
        assert!(out.items.is_empty());
        out.items.push(Reply {
            serial: 2,
            ..queued()
        });
        assert!(out.cancel(1).is_none());
        assert_eq!(out.items.len(), 1);
    }
    #[::core::prelude::v1::test]
    fn exactly_eight_seconds_once_with_confirmed_scope() {
        let mut reply = queued();
        let at = reply.queued + GRACE;
        assert_eq!(reply.remaining(reply.queued), 8);
        assert!(reply.take_ready(at - Duration::from_millis(1)).is_none());
        let req = reply.take_ready(at).unwrap();
        assert_eq!(req.params["scope"], "series");
        assert_eq!(req.params["answer"], "Decline");
        assert!(reply.take_ready(at + GRACE).is_none());
    }
}
