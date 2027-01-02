use super::*;
use crate::api::{PROJECT_SECRET_EDIT_VALUE, PROJECT_SECRET_REVEAL};

const EDIT_FORM: &str = "project-secret-edit";
const REVEAL_TIME: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Display {
    ticket: u64,
    visible: Option<(String, String)>,
    pub(super) note_hidden: bool,
}

impl Display {
    pub(super) fn clear(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        self.visible = None;
    }

    pub(super) fn shows(&self, target: &str) -> bool {
        self.value(target).is_some()
    }

    fn value(&self, target: &str) -> Option<&str> {
        self.visible
            .as_ref()
            .filter(|(shown, _)| shown == target)
            .map(|(_, value)| value.as_str())
    }
}

impl Desk {
    pub(super) fn project_secret_reveal_button(
        &self,
        action: &dsl::Action,
        id: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = action.target.clone();
        let action = action.clone();
        let value = self.project_secret_display.value(&target);
        v_flex()
            .gap(px(6.))
            .min_w_0()
            .child(
                Button::new(eid(id))
                    .outline()
                    .small()
                    .label(if value.is_some() {
                        "Скрыть"
                    } else if action.label.is_empty() {
                        "Показать"
                    } else {
                        action.label.as_str()
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(move |desk, _, win, cx| {
                        if desk.project_secret_display.value(&target).is_some() {
                            desk.project_secret_display.clear();
                            cx.notify();
                        } else {
                            desk.run(action.clone(), HashMap::new(), false, win, cx);
                        }
                    })),
            )
            .when_some(value, |view, value| {
                view.child(
                    div()
                        .id("revealed-project-secret")
                        .max_h(px(240.))
                        .max_w(px(400.))
                        .overflow_y_scroll()
                        .p(px(8.))
                        .rounded(px(6.))
                        .bg(c(pal::SURFACE))
                        .child(v_flex().children(value.split('\n').map(|line| {
                            text(line, 14., pal::TEXT)
                                .whitespace_normal()
                                .min_h(px(18.))
                        }))),
                )
            })
            .into_any_element()
    }

    pub(super) fn access_project_secret(
        &mut self,
        action: dsl::Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editing = action.action == PROJECT_SECRET_EDIT_VALUE;
        let Some(client) = self.client.clone() else {
            return;
        };
        let screen = self.screen.clone();
        let target = action.target;
        let Some(scope) = client.secret_scope() else {
            return;
        };
        if !scope.allows_action_on(
            &screen,
            if editing {
                PROJECT_SECRET_EDIT_VALUE
            } else {
                PROJECT_SECRET_REVEAL
            },
            &target,
        ) {
            return;
        }
        let Some((_, field)) = target.rsplit_once(':') else {
            return;
        };
        let field = field.to_owned();
        let title = self
            .doc
            .as_ref()
            .map(|doc| doc.heading.clone())
            .unwrap_or_default();
        let key = Self::field_key(EDIT_FORM, &field);
        let already_loaded = editing
            && field == "body"
            && self
                .areas
                .get(&key)
                .is_some_and(|input| !input.read(cx).value().is_empty());
        self.project_secret_display.clear();
        if already_loaded {
            self.project_secret_display.note_hidden = true;
        }
        let ticket = self.project_secret_display.ticket;
        let generation = self.request_generation;
        cx.notify();
        let executor = cx.background_executor().clone();
        #[cfg(target_os = "macos")]
        let approval = {
            let target = target.clone();
            executor.spawn(async move {
                vault_presence::confirm_project_field(&title, &target, editing)
            })
        };
        #[cfg(not(target_os = "macos"))]
        let _ = title;

        cx.spawn_in(win, async move |this, cx| {
            #[cfg(target_os = "macos")]
            let granted = matches!(approval.await, vault_presence::Decision::Granted);
            #[cfg(not(target_os = "macos"))]
            let granted = false;
            let current = |desk: &Desk| {
                desk.visible.get()
                    && desk.screen == screen
                    && desk.request_generation == generation
                    && desk.project_secret_display.ticket == ticket
            };
            let ready = this.update_in(cx, |desk, _, cx| {
                if !current(desk) {
                    return false;
                }
                if !granted {
                    desk.info = Some("Показ поля не подтверждён.".into());
                    cx.notify();
                }
                granted
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let value = if already_loaded {
                Ok(None)
            } else {
                let request_screen = screen.clone();
                let request_target = target.clone();
                executor
                    .spawn(async move {
                        client
                            .project_secret_field(&request_screen, &request_target, editing)
                            .map(Some)
                    })
                    .await
            };
            let displayed = this.update_in(cx, |desk, win, cx| {
                if !current(desk) {
                    return false;
                }
                let Ok(value) = value else {
                    desk.error = Some("Не удалось открыть поле локальной записи.".into());
                    cx.notify();
                    return false;
                };
                if !editing {
                    if let Some(value) = value {
                        desk.project_secret_display.visible = Some((target, value));
                    }
                } else if field == "body" {
                    let Some(input) = desk.areas.get(&key) else {
                        return false;
                    };
                    input.update(cx, |input, cx| {
                        if input.value().is_empty()
                            && let Some(value) = value
                        {
                            input.set_value(value, win, cx);
                        }
                        input.focus(win, cx);
                    });
                    desk.project_secret_display.note_hidden = false;
                } else {
                    let Some(input) = desk.inputs.get(&key) else {
                        return false;
                    };
                    input.update(cx, |input, cx| {
                        if input.value().is_empty()
                            && let Some(value) = value
                        {
                            input.set_value(value, win, cx);
                        }
                        input.focus(win, cx);
                    });
                }
                cx.notify();
                true
            });
            if !matches!(displayed, Ok(true)) || editing && field != "body" {
                return;
            }
            cx.background_executor().timer(REVEAL_TIME).await;
            let _ = this.update_in(cx, |desk, win, cx| {
                if !current(desk) {
                    return;
                }
                desk.project_secret_display.clear();
                if editing {
                    desk.project_secret_display.note_hidden = true;
                    if let Some(input) = desk.areas.get(&key)
                        && input.read(cx).focus_handle(cx).is_focused(win)
                    {
                        win.focus(&desk.centre_focus, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::Display;

    #[test]
    fn revealed_value_is_bound_to_a_field_and_invalidated() {
        let mut display = Display {
            ticket: 4,
            visible: Some(("record:body".into(), "fixture".into())),
            ..Default::default()
        };
        assert_eq!(display.value("record:body"), Some("fixture"));
        assert_eq!(display.value("record:password"), None);
        display.clear();
        assert_eq!(display.ticket, 5);
        assert!(display.value("record:body").is_none());
    }
}
