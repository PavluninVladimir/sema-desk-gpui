use super::*;

use gpui_kit::component::checkbox::Checkbox;

impl Choice {
    fn is_local(&self) -> bool {
        self.local || self.name.split(" · ").next() == Some("Сёма на этом Mac")
    }

    fn presentation(&self) -> (String, String) {
        if self.is_local() {
            return ("Сёма на этом Mac".into(), "Локальная память".into());
        }
        let mut parts = self.name.split(" · ");
        let host = parts.next().unwrap_or(&self.name);
        let device = parts.next().unwrap_or("");
        let title = if device.is_empty() {
            host.to_owned()
        } else {
            format!("{host} · {device}")
        };
        (title, "Память на сервере".into())
    }
}

impl Map {
    pub(super) fn memory_status(&self) -> &str {
        if self.effective == "code1:off" || self.name == "Только на этом компьютере"
        {
            "Память не подключена"
        } else {
            &self.name
        }
    }

    fn profile_choices(&self) -> impl Iterator<Item = &Choice> {
        self.choices.iter().filter(|choice| {
            choice
                .id
                .strip_prefix("code1:")
                .is_some_and(|id| !id.is_empty() && id != "off" && !id.contains(','))
        })
    }

    fn configured_profiles(&self) -> &[String] {
        let profiles = if self.direct.is_empty() {
            self.effective_profiles.as_deref()
        } else {
            self.direct_profiles.as_deref()
        };
        let legacy = if self.direct.is_empty() {
            &self.effective
        } else {
            &self.direct
        };
        profiles.unwrap_or(std::slice::from_ref(legacy))
    }

    fn selected_profiles(&self) -> Vec<String> {
        let available: Vec<_> = self.profile_choices().map(|choice| &choice.id).collect();
        self.configured_profiles()
            .iter()
            .filter(|id| available.contains(id))
            .cloned()
            .collect()
    }

    fn primary_profile(&self) -> Option<&String> {
        let [primary, _, ..] = self.configured_profiles() else {
            return None;
        };
        self.profile_choices()
            .any(|choice| choice.id == *primary)
            .then_some(primary)
    }

    fn profile_argument(&self, selected: &[String], primary: Option<&str>) -> Option<String> {
        let ids: Vec<_> = self
            .profile_choices()
            .filter(|choice| selected.contains(&choice.id))
            .map(|choice| choice.id.as_str())
            .collect();
        if ids.len() != selected.len() {
            return None;
        }
        match ids.as_slice() {
            [] => None,
            [id] => Some((*id).into()),
            _ if self.selection_supported => {
                let primary = primary.filter(|id| ids.contains(id))?;
                let ids =
                    std::iter::once(primary).chain(ids.into_iter().filter(|id| *id != primary));
                Some(format!("code2:{}", ids.collect::<Vec<_>>().join(",")))
            }
            _ => None,
        }
    }
}

impl Code {
    fn start_profile_selection(&mut self) -> Vec<String> {
        if let Some(selected) = self.pending_profiles.take() {
            return selected;
        }
        let selected = self.map.selected_profiles();
        self.pending_primary_profile = self.map.primary_profile().cloned();
        selected
    }

    fn set_memory_profiles(&mut self, selected: Vec<String>) {
        if self
            .pending_primary_profile
            .as_ref()
            .is_some_and(|id| !selected.contains(id))
        {
            self.pending_primary_profile = None;
        }
        self.pending_profiles = Some(selected);
    }

    fn profile_update(&self) -> Option<ProfileUpdate> {
        let map = &self.map;
        let actual = map.selected_profiles();
        let selected = self.pending_profiles.as_deref().unwrap_or(&actual);
        let primary = if self.pending_profiles.is_some() {
            self.pending_primary_profile.as_ref()
        } else {
            map.primary_profile()
        };
        let route = map.profile_argument(selected, primary.map(String::as_str))?;
        let history_import = if map.selection_supported {
            self.pending_history_import
                .or((map.history_import && route != map.direct).then_some(false))
        } else {
            None
        };
        if route == map.direct && history_import.unwrap_or(map.history_import) == map.history_import
        {
            return None;
        }
        Some(ProfileUpdate {
            route,
            history_import,
        })
    }

    fn select_memory_profile(&mut self, id: &str, checked: bool) {
        self.pending_history_import = None;
        let mut selected = self.start_profile_selection();
        selected.retain(|entry| entry != id);
        if checked {
            if !self.map.selection_supported {
                selected.clear();
            }
            selected.push(id.to_owned());
        }
        self.set_memory_profiles(selected);
    }
}

impl Desk {
    pub(super) fn profile_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let m = &v.map;
        let available: Vec<_> = m.profile_choices().collect();
        let actual = m.selected_profiles();
        let selected = v.pending_profiles.as_deref().unwrap_or(&actual);
        let current_primary = m.primary_profile();
        let primary = if v.pending_profiles.is_some() {
            v.pending_primary_profile.as_ref()
        } else {
            current_primary
        };
        let all: Vec<_> = available.iter().map(|p| p.id.clone()).collect();
        let mut panel = v_flex()
            .id("code-profiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(720.))
                    .p(px(24.))
                    .gap(px(8.))
                    .child(text("Память кода", 22., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(text(
                        &format!("Репозиторий  ·  {}", v.repo_name(&m.root)),
                        14.,
                        pal::MUTED,
                    ))
                    .child(
                        text(&format!("Сейчас  ·  {}", m.memory_status()), 15., pal::TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .mt(px(8.)),
                    )
                    .child(
                        text(
                            "Выберите подключения памяти этого репозитория.",
                            14.,
                            pal::MUTED,
                        )
                        .mt(px(10.)),
                    ),
            );
        let mut list = v_flex().w_full().max_w(px(720.)).px(px(24.)).gap(px(7.));
        if m.selection_supported && all.len() > 1 {
            list = list.child(
                Checkbox::new("code-profile-all")
                    .checked(all.iter().all(|id| selected.contains(id)))
                    .indeterminate(!selected.is_empty() && selected.len() < all.len())
                    .label("Выбрать все")
                    .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                        this.code.start_profile_selection();
                        this.code.pending_history_import = None;
                        this.code.set_memory_profiles(if *checked {
                            all.clone()
                        } else {
                            Vec::new()
                        });
                        cx.notify();
                    })),
            );
        }
        for (i, p) in available.iter().enumerate() {
            let (title, detail) = p.presentation();
            let checked = selected.contains(&p.id);
            let id = p.id.clone();
            let primary_id = id.clone();
            list = list.child(
                h_flex()
                    .gap(px(12.))
                    .p(px(12.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(c(if checked { pal::ACCENT } else { pal::BORDER }))
                    .child(
                        Checkbox::new(eid(format!("code-route-{i}")))
                            .checked(checked)
                            .label(title.clone())
                            .accessibility_label(title)
                            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                                this.code.select_memory_profile(&id, *checked);
                                cx.notify();
                            })),
                    )
                    .child(text(&detail, 13., pal::MUTED))
                    .when(checked && selected.len() > 1, |row| {
                        let is_primary = primary == Some(&primary_id);
                        row.child(
                            Button::new(eid(format!("code-main-route-{i}")))
                                .ghost()
                                .selected(is_primary)
                                .label(if is_primary {
                                    "Главная система"
                                } else {
                                    "Сделать главной"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let selected = this.code.start_profile_selection();
                                    if selected.contains(&primary_id) {
                                        if this.code.pending_primary_profile.as_ref()
                                            != Some(&primary_id)
                                        {
                                            this.code.pending_history_import = None;
                                        }
                                        this.code.pending_primary_profile =
                                            Some(primary_id.clone());
                                    }
                                    this.code.set_memory_profiles(selected);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
        if available.is_empty() {
            list = list.child(text(
                "Подключите Сёму в настройках агента.",
                14.,
                pal::MUTED,
            ));
        }
        panel = panel.child(list);
        let mut footer = v_flex().p(px(24.)).max_w(px(720.)).gap(px(10.)).flex_none();
        if selected.len() == 1
            && available
                .iter()
                .any(|p| p.id == selected[0] && p.is_local())
        {
            footer = footer.child(text("Только на этом компьютере", 14., pal::MUTED));
        }
        if !available.is_empty() && selected.is_empty() {
            footer = footer.child(text(
                "Выберите хотя бы одно подключение памяти.",
                14.,
                pal::MUTED,
            ));
        }
        if selected.len() > 1 && primary.is_none() {
            footer = footer.child(text(
                "Выберите главную систему. Она хранит историю и обрабатывает запросы.",
                14.,
                pal::MUTED,
            ));
        }
        let route = m.profile_argument(selected, primary.map(String::as_str));
        if m.selection_supported {
            let history_enabled = v
                .pending_history_import
                .unwrap_or_else(|| m.history_import && route.as_deref() == Some(m.direct.as_str()));
            footer = footer.child(
                Checkbox::new("code-history-import")
                    .checked(history_enabled)
                    .disabled(route.is_none() || v.busy)
                    .label("Импортировать историю Codex и Pi")
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        this.code.pending_history_import = Some(*checked);
                        cx.notify();
                    })),
            ).child(text(
                "Прошлые и новые сообщения этой папки будут храниться только на главной Сёме. Для импорта нужен доступ к области памяти.",
                13.,
                pal::MUTED,
            ));
        }
        if v.pending_profiles.is_some() || v.pending_history_import.is_some() {
            let root = m.root.clone();
            let can_save = v.profile_update().is_some();
            footer = footer.child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        Button::new("apply-profile")
                            .primary()
                            .disabled(!can_save || v.busy)
                            .label("Сохранить выбор")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let code = &this.code;
                                if !code.busy
                                    && code.profiles
                                    && code.map.root == root
                                    && let Some(update) = code.profile_update()
                                {
                                    this.load_code(root.clone(), Some(update), cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("reset-profile")
                            .ghost()
                            .label("Отменить")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.code.pending_profiles = None;
                                this.code.pending_primary_profile = None;
                                this.code.pending_history_import = None;
                                cx.notify()
                            })),
                    ),
            );
        }
        if !m.selection_supported && available.len() > 1 {
            footer = footer.child(text(
                "Обновите Сёма Агент, чтобы выбрать несколько подключений.",
                13.,
                pal::MUTED,
            ));
        }
        panel
            .child(footer.child(text(
                "Доступ к заметкам выдаётся в разделе «Память». Остальные системы получают только подтверждённые записи при отдельных разрешениях на передачу и приём.",
                13.,
                pal::MUTED,
            )))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Code, Map};

    #[test]
    fn old_disabled_and_inherit_routes_are_not_selectable() {
        let map: Map = serde_json::from_value(serde_json::json!({
            "Direct": "code1:off",
            "Name": "Только на этом компьютере",
            "Choices": [{"ID": "", "Name": "Наследовать"},
                        {"ID": "code1:off", "Name": "Только на этом компьютере"},
                        {"ID": "code1:local", "Name": "Сёма на этом Mac · основная"},
                        {"ID": "code1:server", "Name": "sema.local · Mac"}],
            "Files": [], "Nodes": [], "Limited": false
        }))
        .unwrap();
        assert_eq!(map.memory_status(), "Память не подключена");
        let choices: Vec<_> = map.profile_choices().collect();
        assert_eq!(choices.len(), 2);
        assert_eq!(
            choices[0].presentation(),
            ("Сёма на этом Mac".into(), "Локальная память".into())
        );
        assert_eq!(
            choices[1].presentation(),
            ("sema.local · Mac".into(), "Память на сервере".into())
        );
    }

    #[test]
    fn local_choice_can_be_marked_explicitly() {
        let choice: Choice = serde_json::from_value(serde_json::json!({
            "ID": "code1:mac", "Name": "MacBook", "Local": true
        }))
        .unwrap();
        assert!(choice.is_local());
    }

    #[test]
    fn multi_selection_round_trips_and_select_all_has_no_fixed_limit() {
        let ids: Vec<_> = (0..12).map(|i| format!("code1:server{i:02}")).collect();
        let map = Map {
            direct: format!("code2:{}", ids.join(",")),
            direct_profiles: Some(ids.clone()),
            selection_supported: true,
            choices: ids
                .iter()
                .enumerate()
                .map(|(i, id)| Choice {
                    id: id.clone(),
                    name: id.clone(),
                    local: i == 0,
                })
                .collect(),
            ..Map::default()
        };
        assert_eq!(map.selected_profiles(), ids);
        assert_eq!(
            map.profile_argument(&ids, Some(&ids[0])),
            Some(map.direct.clone())
        );
        assert_eq!(map.profile_argument(&ids[..1], None), Some(ids[0].clone()));
        assert_eq!(map.profile_argument(&ids, None), None);
        assert_eq!(
            map.profile_argument(&ids[1..3], Some(&ids[2])),
            Some(format!("code2:{},{}", ids[2], ids[1]))
        );
        assert_eq!(map.profile_argument(&[], None), None);
        assert_eq!(map.profile_argument(&["code1:off".into()], None), None);
        assert_eq!(
            map.profile_argument(&[ids[0].clone(), ids[0].clone()], None),
            None
        );
        assert_eq!(
            map.profile_argument(&["code1:unavailable".into()], None),
            None
        );
    }

    #[test]
    fn inherited_memory_is_displayed_and_old_agents_accept_only_one_selection() {
        let local = "code1:mac".to_owned();
        let remote = "code1:server".to_owned();
        let map = Map {
            effective: local.clone(),
            choices: vec![
                Choice {
                    id: local.clone(),
                    name: "Mac".into(),
                    local: true,
                },
                Choice {
                    id: remote.clone(),
                    name: "Server".into(),
                    local: false,
                },
            ],
            ..Map::default()
        };
        assert_eq!(map.selected_profiles(), vec![local.clone()]);
        assert_eq!(
            map.profile_argument(&[local.clone(), remote.clone()], Some(&remote)),
            None
        );
        assert_eq!(
            map.profile_argument(std::slice::from_ref(&remote), None),
            Some(remote)
        );
    }

    #[test]
    fn history_import_requires_an_explicit_choice_and_does_not_follow_a_route_change() {
        let from = "code1:mac".to_owned();
        let to = "code1:server".to_owned();
        let mut code = Code {
            map: Map {
                direct: from.clone(),
                selection_supported: true,
                choices: vec![
                    Choice {
                        id: from.clone(),
                        name: "Mac".into(),
                        local: true,
                    },
                    Choice {
                        id: to.clone(),
                        name: "Server".into(),
                        local: false,
                    },
                ],
                ..Map::default()
            },
            ..Code::default()
        };
        assert!(code.profile_update().is_none());
        code.pending_history_import = Some(true);
        assert_eq!(
            code.profile_update().and_then(|u| u.history_import),
            Some(true)
        );
        code.map.history_import = true;
        code.select_memory_profile(&from, false);
        code.select_memory_profile(&to, true);
        let update = code.profile_update().unwrap();
        assert_eq!(update.route, to);
        assert_eq!(update.history_import, Some(false));
    }
}
