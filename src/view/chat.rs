use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use std::{fs::File, path::Path};

pub(super) fn is_chat(doc: &dsl::Document) -> bool {
    matches!(doc.screen.as_str(), "ask" | "chats") || doc.screen.starts_with("chat:")
}

pub(super) fn control_label(action: &str) -> Option<&'static str> {
    match action {
        "set_chat_model" => Some("Модель"),
        "set_chat_effort" => Some("Режим"),
        _ => None,
    }
}

pub(super) fn keeps_composer(action: &str) -> bool {
    control_label(action).is_some() || matches!(action, "rename_chat" | "stop_chat")
}

pub(super) fn attachment(doc: &dsl::Document) -> Option<&dsl::Action> {
    is_chat(doc).then_some(())?;
    let act = doc.composer.as_ref()?.attach.as_ref()?;
    (act.action == "attach_file" && act.target.parse::<i64>().is_ok_and(|id| id > 0)).then_some(act)
}

fn menu_actions(doc: &dsl::Document) -> impl Iterator<Item = &dsl::Action> {
    doc.toolbar_menu.iter().filter(|action| {
        !action.action.is_empty() && (action.action != "delete_chat" || !action.confirm.is_empty())
    })
}

fn external_recipient(doc: &dsl::Document) -> bool {
    doc.composer
        .as_ref()
        .is_some_and(|composer| !composer.peer.is_empty() || !composer.call.is_empty())
        || doc
            .toolbar_actions
            .iter()
            .any(|action| action.target.starts_with("settings:wechat"))
}

fn open_file(path: &Path) -> anyhow::Result<(String, File, u64)> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("Проверьте имя файла"))?;
    anyhow::ensure!(path.is_file(), "Выберите обычный файл");
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    anyhow::ensure!(metadata.is_file(), "Выберите обычный файл");
    Ok((name.into(), file, metadata.len()))
}

impl Desk {
    pub(super) fn chat_controls(&self, doc: &dsl::Document, cx: &mut Context<Self>) -> AnyElement {
        let mut row = h_flex().flex_wrap().items_center().gap(px(8.)).min_w_0().max_w_full();
        for (index, select) in doc.header_selects.iter().enumerate() {
            let mut select = select.clone();
            if select.label.is_empty() {
                if let Some(label) = control_label(&select.action.action) {
                    select.label = label.into();
                }
            }
            row = row.child(div().max_w(px(280.)).min_w_0().child(self.inline_select(
                &select,
                format!("chat-control-{index}"),
                cx,
            )));
        }
        row.into_any_element()
    }

    pub(super) fn chat_menu(
        &self,
        doc: &dsl::Document,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let actions: Vec<_> = menu_actions(doc).cloned().collect();
        (!actions.is_empty()).then(|| {
            let owner = cx.weak_entity();
            let screen = self.screen.clone();
            Button::new("chat-more")
                .ghost()
                .icon(Icon::default().path("icons/ellipsis.svg"))
                .tooltip("Ещё действия")
                .accessibility_label("Ещё действия")
                .disabled(self.busy)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                    menu = menu.max_w(px(360.)).max_h(px(320.)).scrollable(true);
                    for action in &actions {
                        let owner = owner.clone();
                        let screen = screen.clone();
                        let action = action.clone();
                        let item = PopupMenuItem::new(s(&action.label));
                        let item = if action.style == "destructive" {
                            item.danger()
                        } else {
                            item
                        };
                        menu = menu.item(item.on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |desk, cx| {
                                if desk.screen == screen
                                    && !desk.busy
                                    && desk.visible.get()
                                    && desk.doc.as_ref().is_some_and(|doc| {
                                        menu_actions(doc).any(|current| current == &action)
                                    })
                                {
                                    desk.run(action.clone(), HashMap::new(), false, win, cx);
                                }
                            });
                        }));
                    }
                    menu
                })
                .into_any_element()
        })
    }

    pub(super) fn chat_attachment_button(
        &self,
        action: &dsl::Action,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let action = action.clone();
        Button::new("chat-attach")
            .ghost()
            .icon(Icon::default().path("icons/paperclip.svg"))
            .tooltip("Прикрепить файл")
            .accessibility_label("Прикрепить файл")
            .disabled(self.busy)
            .on_click(cx.listener(move |desk, _, _, cx| {
                let screen = desk.screen.clone();
                let action = action.clone();
                if desk.doc.as_ref().is_some_and(|doc| external_recipient(doc)) {
                    let owner = cx.weak_entity();
                    ask(
                        cx,
                        PromptLevel::Warning,
                        "Прикрепить файл".into(),
                        "Выбранный файл сразу получит собеседник.".into(),
                        &["Выбрать файл", "Отмена"],
                        move |answer, cx| {
                            if answer == 0 {
                                let _ = owner.update(cx, |desk, cx| {
                                    desk.pick_chat_attachment(screen, action, cx)
                                });
                            }
                        },
                    );
                } else {
                    desk.pick_chat_attachment(screen, action, cx);
                }
            }))
            .into_any_element()
    }

    fn pick_chat_attachment(
        &mut self,
        screen: String,
        action: dsl::Action,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || !self.visible.get()
            || self.screen != screen
            || self.doc.as_deref().and_then(attachment) != Some(&action)
        {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let generation = self.request_generation;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Прикрепить".into()),
        });
        cx.spawn(async move |owner, cx| {
            let selected = match picker.await {
                Ok(Ok(Some(mut paths))) => {
                    let Some(path) = paths.pop() else { return };
                    cx.background_executor()
                        .spawn(async move { open_file(&path) })
                        .await
                }
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => Err(err),
            };
            let Ok(job) = owner.update(cx, |desk, cx| {
                if desk.busy
                    || !desk.visible.get()
                    || desk.screen != screen
                    || desk.request_generation != generation
                    || desk.doc.as_deref().and_then(attachment) != Some(&action)
                {
                    return None;
                }
                let (name, file, size) = match selected {
                    Ok(file) => file,
                    Err(error) => {
                        desk.error = Some(format!("Не удалось прочитать файл. {error}"));
                        cx.notify();
                        return None;
                    }
                };
                desk.busy = true;
                desk.error = None;
                desk.request_generation += 1;
                cx.notify();
                let req = ActionRequest {
                    action: action.action,
                    target: action.target,
                    screen: screen.clone(),
                    filter: desk.filter.clone(),
                    ..Default::default()
                };
                Some((desk.request_generation, req, name, file, size))
            }) else {
                return;
            };
            let Some((generation, req, name, file, size)) = job else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { client.attach_chat_file(req, &name, file, size) })
                .await;
            let _ = owner.update(cx, |desk, cx| {
                if desk.request_generation != generation || desk.screen != screen {
                    return;
                }
                desk.busy = false;
                match result {
                    Ok(doc) => desk.sync_screen(doc, None, screen, cx),
                    Err(error) => {
                        desk.error = Some(format!("Не удалось прикрепить файл. {error:#}"))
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
    use super::{attachment, dsl, external_recipient, is_chat, keeps_composer, menu_actions};

    #[test]
    fn chat_controls_respect_the_server_document() {
        let doc = dsl::Document {
            screen: "chat:12".into(),
            ..Default::default()
        };
        assert!(is_chat(&doc));
        assert_eq!(menu_actions(&doc).count(), 0);
        assert!(attachment(&doc).is_none());
        let actions = vec![
            dsl::Action {
                action: "rename_chat".into(),
                prompt: "Название чата".into(),
                ..Default::default()
            },
            dsl::Action {
                action: "delete_chat".into(),
                ..Default::default()
            },
        ];
        let mut doc = dsl::Document {
            toolbar_menu: actions,
            ..doc
        };
        assert_eq!(menu_actions(&doc).count(), 1);
        doc.toolbar_menu[1].confirm = "Удалить?".into();
        assert_eq!(menu_actions(&doc).count(), 2);
        doc.composer = Some(dsl::Composer {
            peer: "Проверка".into(),
            attach: Some(dsl::Action {
                action: "attach_file".into(),
                target: "12".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(attachment(&doc).map(|a| a.target.as_str()), Some("12"));
        assert!(external_recipient(&doc));
        let composer = doc.composer.as_mut().unwrap();
        composer.peer.clear();
        composer.call = "Сёма".into();
        assert!(external_recipient(&doc));
        doc.composer
            .as_mut()
            .unwrap()
            .attach
            .as_mut()
            .unwrap()
            .target = "0".into();
        assert!(attachment(&doc).is_none());
        assert!(keeps_composer("set_chat_effort"));
        assert!(!keeps_composer("send_message"));
    }
}
