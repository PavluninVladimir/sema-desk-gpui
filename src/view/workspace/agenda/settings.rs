use super::*;
use crate::api::{AgendaCalendar, AgendaSettings, Processing, ReserveRoute, Visibility};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

pub(super) struct Draft {
    original: AgendaSettings,
    value: AgendaSettings,
    calendars: Vec<AgendaCalendar>,
    revision: String,
    fresh: bool,
    from: Option<String>,
    to: Option<String>,
}

impl Draft {
    pub fn new(reply: &AgendaDay) -> Self {
        Self {
            original: reply.settings.clone(),
            value: reply.settings.clone(),
            calendars: reply.calendars.clone(),
            revision: reply.revision.clone(),
            fresh: true,
            from: None,
            to: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.value != self.original
    }

    pub fn update(&mut self, latest: Option<&AgendaDay>) {
        self.fresh = latest.is_some_and(|latest| latest.revision == self.revision);
        if let Some(latest) = latest {
            self.calendars.clone_from(&latest.calendars);
        }
    }

    fn set_mode(&mut self, mode: Processing) {
        self.value.mode = mode;
        match mode {
            Processing::Local => self.value.routes.clear(),
            Processing::Normal => self.value.routes.retain(|route| !remote(&route.to)),
            Processing::Hybrid => {}
        }
        self.from = None;
        self.to = None;
    }

    fn allows_route(&self, route: &ReserveRoute) -> bool {
        let mode = self.value.mode;
        mode != Processing::Local
            && !same_calendar(&route.from, &route.to)
            && self
                .calendars
                .iter()
                .any(|calendar| calendar.id == route.from && !remote(&calendar.id))
            && self.calendars.iter().any(|calendar| {
                calendar.id == route.to
                    && calendar.writable
                    && (mode == Processing::Hybrid || !remote(&calendar.id))
            })
    }

    fn candidate(&self) -> Option<ReserveRoute> {
        let route = ReserveRoute {
            from: self.from.clone()?,
            to: self.to.clone()?,
        };
        let duplicate = self.value.routes.iter().any(|existing| {
            same_calendar(&existing.from, &route.from) && same_calendar(&existing.to, &route.to)
        });
        (self.allows_route(&route) && !duplicate).then_some(route)
    }

    fn available(&self, origin: bool) -> Vec<(String, String)> {
        if self.value.mode == Processing::Local {
            return Vec::new();
        }
        self.calendars
            .iter()
            .filter(|calendar| {
                if origin {
                    !remote(&calendar.id)
                        && self
                            .to
                            .as_ref()
                            .is_none_or(|to| !same_calendar(to, &calendar.id))
                } else {
                    calendar.writable
                        && self
                            .from
                            .as_ref()
                            .is_none_or(|from| !same_calendar(from, &calendar.id))
                        && (self.value.mode == Processing::Hybrid || !remote(&calendar.id))
                }
            })
            .map(|calendar| (calendar.id.clone(), calendar.title.clone()))
            .collect()
    }

    fn title(&self, id: &str) -> &str {
        self.calendars
            .iter()
            .find(|calendar| calendar.id == id)
            .map_or("Недоступный календарь", |calendar| {
                &calendar.title
            })
    }
}

fn remote(id: &str) -> bool {
    id.starts_with("remote:")
}

fn same_calendar(a: &str, b: &str) -> bool {
    fn google_id(key: &str) -> Option<&str> {
        let (_, id) = key.strip_prefix("google:")?.split_once(':')?;
        (!id.is_empty()).then_some(id)
    }

    a == b || google_id(a).is_some_and(|id| google_id(b) == Some(id))
}

impl Overview {
    fn edit(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        if self.loading || self.saving {
            return;
        }
        if let Some(draft) = self.draft.as_mut().filter(|draft| draft.fresh) {
            change(draft);
            self.notice = None;
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else { return };
        if self.loading
            || self.saving
            || !draft.fresh
            || !draft.dirty()
            || !draft
                .value
                .routes
                .iter()
                .all(|route| draft.allows_route(route))
        {
            return;
        }
        let Some(client) = self
            .sources
            .iter()
            .find(|(space, _)| space.id == self.current)
            .and_then(|(_, desk)| Overview::client(desk, cx))
        else {
            self.refresh(cx);
            return;
        };
        let settings = draft.value.clone();
        let revision = draft.revision.clone();
        self.notice = None;
        self.day = None;
        self.saving = true;
        let task = cx
            .background_executor()
            .spawn(async move { client.save_agenda(&settings, &revision) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                this.notice = Some(match result {
                    Ok(()) => {
                        this.draft = None;
                        ("Настройки сохранены".into(), false)
                    }
                    Err(error) => (error.to_string(), true),
                });
                this.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn settings(&self, cx: &mut Context<Self>) -> Div {
        let name = self
            .sources
            .iter()
            .find(|(space, _)| space.id == self.current)
            .map(|(space, _)| space.name.as_str())
            .unwrap_or_default();
        let panel = v_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::CARD))
            .child(
                text(&format!("Доступ к пространству «{name}»"), 16., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD),
            );
        let Some(draft) = &self.draft else {
            return panel.child(text(
                if self.saving {
                    "Сохраняю настройки…"
                } else if self.loading {
                    "Загружаю настройки…"
                } else {
                    "Настройки текущего пространства недоступны"
                },
                13.,
                pal::MUTED,
            ));
        };
        let disabled = self.loading || self.saving || !draft.fresh;
        let modes = [
            (Processing::Normal, "Обычная"),
            (Processing::Local, "На устройстве"),
            (Processing::Hybrid, "Гибридная"),
        ];
        let visibility = [
            (Visibility::Hidden, "Скрыть"),
            (Visibility::Busy, "Занятость"),
            (Visibility::Details, "Подробности"),
        ];
        let mode_actions = modes.into_iter().fold(options(), |row, (value, label)| {
            row.child(
                Button::new(eid(format!("overview-mode-{value:?}")))
                    .outline()
                    .label(label)
                    .accessibility_label(s(&format!("Обработка · {label}")))
                    .selected(draft.value.mode == value)
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(|draft| draft.set_mode(value), cx)
                    })),
            )
        });
        let visibility_actions = visibility
            .into_iter()
            .fold(options(), |row, (value, label)| {
                row.child(
                    Button::new(eid(format!("overview-visibility-{value:?}")))
                        .outline()
                        .label(label)
                        .accessibility_label(s(&format!("В общей повестке · {label}")))
                        .selected(draft.value.visibility == value)
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(|draft| draft.value.visibility = value, cx)
                        })),
                )
            });
        let invalid = draft
            .value
            .routes
            .iter()
            .any(|route| !draft.allows_route(route));
        panel
            .child(field("Обработка").child(mode_actions).child(text(
                match draft.value.mode {
                    Processing::Normal => "Действуют настройки моделей пространства.",
                    Processing::Local => "Только локальные модели и эмбеддеры. Резервирование отключено.",
                    Processing::Hybrid => "Локальные модели и эмбеддеры. Разрешённые поручения могут выполняться в других пространствах.",
                },
                12., pal::MUTED
            )))
            .child(field("В общей повестке").child(visibility_actions))
            .child(Checkbox::new("overview-tasks")
                .label("Показывать сроки личных задач")
                .checked(draft.value.tasks)
                .disabled(disabled)
                .on_change(cx.listener(|this, checked, _, cx| this.edit(|draft| draft.value.tasks = *checked, cx))))
            .child(self.routes(draft, disabled, cx))
            .when(!draft.fresh && !self.loading, |panel| panel.child(text(
                "Настройки изменились или недоступны. Сбросьте правку, чтобы заново получить настройки.",
                13., pal::ALERT,
            )))
            .when(invalid, |panel| panel.child(text(
                "Некоторые пары календарей недоступны. Удалите их или обновите повестку.",
                13., pal::ALERT,
            )))
            .child(options()
                .child(Button::new("overview-save").primary().label(if self.saving { "Сохранение…" } else { "Сохранить" })
                    .accessibility_label("Сохранить настройки текущего пространства")
                    .disabled(disabled || !draft.dirty() || invalid)
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))))
                .child(Button::new("overview-reset").ghost().label("Сбросить правку")
                    .disabled(self.loading || self.saving || !draft.dirty())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.draft = None;
                        this.notice = None;
                        this.refresh(cx);
                    }))))
    }

    fn routes(&self, draft: &Draft, disabled: bool, cx: &mut Context<Self>) -> Div {
        let disabled_count = draft
            .original
            .routes
            .iter()
            .filter(|route| {
                !draft.value.routes.contains(route)
                    && (draft.value.mode == Processing::Local
                        || draft.value.mode == Processing::Normal && remote(&route.to))
            })
            .count();
        let mut section = field("Занимать время").child(text(
            "Передаются только время и отдельный код.",
            12.,
            pal::MUTED,
        ));
        for (index, route) in draft.value.routes.iter().enumerate() {
            let label = format!("{} → {}", draft.title(&route.from), draft.title(&route.to));
            let route = route.clone();
            section = section.child(
                h_flex()
                    .id(eid(format!("overview-route-{index}")))
                    .gap(px(8.))
                    .items_center()
                    .child(text(&label, 13., pal::TEXT).flex_1().min_w_0())
                    .child(
                        Button::new(eid(format!("overview-remove-route-{index}")))
                            .small()
                            .ghost()
                            .label("Убрать")
                            .accessibility_label(s(&format!("Убрать пару {label}")))
                            .disabled(disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(
                                    |draft| {
                                        draft.value.routes.retain(|existing| existing != &route)
                                    },
                                    cx,
                                );
                            })),
                    ),
            );
        }
        if draft.value.mode != Processing::Local {
            section = section.child(
                options()
                    .child(self.calendar_picker(draft, true, disabled, cx))
                    .child(self.calendar_picker(draft, false, disabled, cx))
                    .child(
                        Button::new("overview-add-route")
                            .outline()
                            .label("Добавить")
                            .accessibility_label("Добавить пару календарей")
                            .disabled(disabled || draft.candidate().is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit(
                                    |draft| {
                                        if let Some(route) = draft.candidate() {
                                            draft.value.routes.push(route);
                                            draft.from = None;
                                            draft.to = None;
                                        }
                                    },
                                    cx,
                                )
                            })),
                    ),
            );
        }
        section.when(disabled_count > 0, |section| {
            section.child(text(
                &format!("При сохранении будут отключены пары календарей: {disabled_count}."),
                13.,
                pal::ALERT,
            ))
        })
    }

    fn calendar_picker(
        &self,
        draft: &Draft,
        origin: bool,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (id, label, selected) = if origin {
            ("overview-from", "Из календаря", draft.from.clone())
        } else {
            ("overview-to", "В календарь", draft.to.clone())
        };
        let choices = draft.available(origin);
        let title = selected
            .as_ref()
            .map(|id| draft.title(id))
            .unwrap_or("Выбрать");
        let accessibility = format!("{label} · {title}");
        let this = cx.weak_entity();
        v_flex()
            .id(eid(format!("{id}-field")))
            .min_w_0()
            .max_w_full()
            .gap(px(3.))
            .child(text(label, 12., pal::MUTED))
            .child(
                Button::new(id)
                    .outline()
                    .min_w_0()
                    .max_w_full()
                    .child(text(title, 13., pal::TEXT).min_w_0().truncate())
                    .child(
                        Icon::default()
                            .path("icons/chevron-down.svg")
                            .size(px(13.))
                            .flex_none(),
                    )
                    .accessibility_label(s(&accessibility))
                    .tooltip(s(&accessibility))
                    .disabled(disabled || choices.is_empty())
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.scrollable(true).max_h(px(260.)).max_w(px(430.));
                        for (id, title) in &choices {
                            let this = this.clone();
                            let checked = Some(id) == selected.as_ref();
                            let id = id.clone();
                            menu =
                                menu.item(PopupMenuItem::new(s(title)).checked(checked).on_click(
                                    move |_, _, cx| {
                                        let _ = this.update(cx, |this, cx| {
                                            this.edit(
                                                |draft| {
                                                    if origin {
                                                        draft.from = Some(id.clone());
                                                    } else {
                                                        draft.to = Some(id.clone());
                                                    }
                                                },
                                                cx,
                                            )
                                        });
                                    },
                                ));
                        }
                        menu
                    }),
            )
    }
}

fn options() -> Div {
    h_flex().flex_wrap().gap(px(6.))
}

#[track_caller]
fn field(label: &str) -> Div {
    v_flex()
        .gap(px(7.))
        .child(text(label, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
}

#[cfg(test)]
mod tests {
    use super::{Draft, remote};
    use crate::api::{AgendaCalendar, AgendaDay, Processing, ReserveRoute};
    use serde_json::json;

    fn response() -> AgendaDay {
        serde_json::from_value(json!({
            "settings": {
                "mode": "hybrid", "visibility": "hidden", "tasks": false,
                "routes": [{"from": "local", "to": "remote:approved"}, {"from": "local", "to": "writable"}]
            },
            "calendars": [
                {"id": "local", "title": "Свой календарь", "writable": true},
                {"id": "readonly", "title": "Календарь только для просмотра", "writable": false},
                {"id": "writable", "title": "Календарь с правом записи", "writable": true},
                {"id": "remote:approved", "title": "Разрешённый внешний календарь", "writable": true}
            ],
            "partial": true, "revision": "test-version"
        })).unwrap()
    }

    #[test]
    fn routes_require_allowed_distinct_destinations_and_never_use_remote_origins() {
        let reply = response();
        let draft = Draft::new(&reply);
        for (from, to, allowed) in [
            ("local", "remote:approved", true),
            ("local", "remote:unknown", false),
            ("local", "readonly", false),
            ("local", "writable", true),
            ("local", "local", false),
            ("readonly", "writable", true),
            ("remote:approved", "local", false),
        ] {
            assert_eq!(
                draft.allows_route(&ReserveRoute {
                    from: from.into(),
                    to: to.into()
                }),
                allowed
            );
        }
        assert!(draft.available(true).iter().all(|(id, _)| !remote(id)));
        assert!(draft.available(false).iter().any(|(id, _)| remote(id)));
    }

    #[test]
    fn duplicate_route_accounts_are_checked_on_both_ends() {
        let mut reply = response();
        let origin = "google:one:origin";
        let origin_alias = "google:two:origin";
        let target = "google:one:target";
        let target_alias = "google:two:target";
        reply.calendars.extend(
            [origin, origin_alias, target, target_alias]
                .into_iter()
                .map(|id| AgendaCalendar {
                    id: id.into(),
                    title: id.into(),
                    writable: true,
                }),
        );
        reply.settings.routes.push(ReserveRoute {
            from: origin.into(),
            to: target.into(),
        });
        let mut draft = Draft::new(&reply);
        for (from, to, allowed) in [
            (origin, target, false),
            (origin_alias, target, false),
            (origin, target_alias, false),
            (origin_alias, target_alias, false),
            (origin_alias, "writable", true),
            ("local", target_alias, true),
            (target_alias, origin_alias, true),
        ] {
            draft.from = Some(from.into());
            draft.to = Some(to.into());
            assert_eq!(draft.candidate().is_some(), allowed, "{from} → {to}");
        }
    }

    #[test]
    fn mode_changes_remove_unsupported_routes_only_from_the_draft() {
        let mut draft = Draft::new(&response());
        draft.set_mode(Processing::Normal);
        assert_eq!(draft.value.routes.len(), 1);
        assert!(draft.available(false).iter().all(|(id, _)| !remote(id)));
        assert_eq!(draft.original.routes.len(), 2);
        draft.set_mode(Processing::Local);
        assert!(draft.value.routes.is_empty());
        assert!(draft.available(false).is_empty());
    }

    #[test]
    fn draft_keeps_changes_and_prevents_writes_against_a_new_revision() {
        let mut latest = response();
        let mut draft = Draft::new(&latest);
        draft.value.tasks = true;
        draft.update(Some(&latest));
        assert!(draft.fresh && draft.dirty());
        latest.revision = "new-version".into();
        draft.update(Some(&latest));
        assert!(!draft.fresh && draft.value.tasks);
        assert_eq!(draft.revision, "test-version");
    }
}
