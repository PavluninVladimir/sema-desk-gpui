use super::*;
use crate::mcp;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

impl Desk {
    pub(super) fn start_mcp_watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                let available = this.read_with(cx, |this, _| {
                    this.mcp_free().then(|| this.profile.data.clone())
                });
                let Ok(available) = available else { break };
                let Some(dir) = available else { continue };
                let Some(request) = mcp::take(&dir) else {
                    continue;
                };
                match request {
                    mcp::Request::View(title, screen) => {
                        let _ = this.update(cx, |this, cx| {
                            this.pending = Some(Pending::Confirm {
                                action: dsl::Action {
                                    action: "$mcp_open".into(),
                                    target: screen.to_string(),
                                    style: "primary".into(),
                                    confirm: format!("Запрос MCP. Открыть раздел «{title}»?"),
                                    confirm_ok: "Открыть".into(),
                                    ..Default::default()
                                },
                                params: HashMap::new(),
                            });
                            cx.notify()
                        });
                    }
                    mcp::Request::ProjectPassword(root) => {
                        let candidate = this
                            .read_with(cx, |desk, _| {
                                let client = desk
                                    .client
                                    .as_ref()
                                    .filter(|client| client.secret_scope().is_none())?;
                                Some((client.clone(), desk.request_generation))
                            })
                            .ok()
                            .flatten();
                        let Some((client, generation)) = candidate else {
                            continue;
                        };
                        let lookup_root = root.clone();
                        let lookup_dir = dir.clone();
                        let project = cx
                            .background_executor()
                            .spawn(async move {
                                let scope = mcp::project_scope(&lookup_dir, &lookup_root)?;
                                let screen = scope.create_password_screen()?;
                                let local = client.local_secret_client(scope.clone());
                                match local.screen(&screen, "", None).ok()? {
                                    Fetched::Changed(doc, _) if !doc.heading.trim().is_empty() => {
                                        Some((
                                            scope,
                                            doc.heading.chars().take(240).collect::<String>(),
                                        ))
                                    }
                                    _ => None,
                                }
                            })
                            .await;
                        let _ = this.update(cx, |desk, cx| {
                            if !desk.mcp_free() || generation != desk.request_generation {
                                return;
                            }
                            if let Some((scope, title)) = project {
                                desk.pending =
                                    Some(Pending::McpProjectPassword { root, scope, title });
                            } else {
                                desk.info = Some(
                                    "Папка не связана с подтверждённым проектом на этом Mac."
                                        .into(),
                                );
                            }
                            cx.notify();
                        });
                    }
                }
            }
        })
        .detach();
    }

    fn mcp_free(&self) -> bool {
        self.visible.get()
            && !self.busy
            && self.pending.is_none()
            && !self.centre_open
            && self.doc.is_some()
            && self.local_secrets_panel.is_none()
            && !self.screen.contains(":new")
            && !self.screen.contains("compose")
    }

    pub(super) fn accept_mcp_project_password(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(Pending::McpProjectPassword { root, scope, .. }) = self.pending.take() else {
            return;
        };
        let allowed = self.mcp_free()
            && mcp::enabled(&self.profile.data)
            && mcp::project_scope(&self.profile.data, &root).as_ref() == Some(&scope);
        if allowed && let Some(screen) = scope.create_password_screen() {
            self.open_local_secrets_at(scope, screen, win, cx);
        } else {
            self.info =
                Some("Привязка проекта изменилась. Запросите открытие формы заново.".into());
        }
        cx.notify();
    }

    pub(super) fn accept_mcp(&mut self, screen: String, cx: &mut Context<Self>) {
        if self.visible.get() && mcp::valid_target(&screen) && mcp::enabled(&self.profile.data) {
            self.navigate(screen, cx);
        } else {
            self.info = Some("Переход по MCP недоступен.".into());
            cx.notify();
        }
    }

    pub(super) fn mcp_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let handle = cx.weak_entity();
        let enabled = mcp::enabled(&self.profile.data);
        Button::new("desk-mcp").outline().small()
            .label(if enabled {"MCP включён"}else{"MCP"})
            .tooltip("Локальное управление разделами. Каждый переход нужно подтвердить в Desk.")
            .icon(Icon::default().path("icons/chevron-down.svg").size(px(13.)))
            .dropdown_menu_with_anchor(Anchor::TopRight,move|menu,_,_|{
                let target=handle.clone();
                let copy=handle.clone();
                menu.item(PopupMenuItem::new(if enabled {"Выключить управление по MCP"}else{"Включить переходы с подтверждением"}).on_click(move|_,_,cx|{
                    let _=target.update(cx,|this,cx|{
                        let dir = &this.profile.data;
                        let result=crate::link::save_value(dir,mcp::KEY,(!enabled).into()).map(|()| {
                            if enabled { mcp::clear(dir); }
                        });
                        match result{
                            Ok(())=>{this.info=Some(if enabled{"Управление по MCP выключено."}else{"MCP включён. Подтверждайте переходы в Desk. Содержимое разделов клиенту недоступно."}.into());}
                            Err(e)=>this.error=Some(format!("Не удалось сохранить настройку MCP. {e}"))
                        }
                        cx.refresh_windows();
                    });
                })).item(PopupMenuItem::new("Скопировать конфигурацию MCP").on_click(move|_,_,cx|{
                    let _=copy.update(cx,|this,cx|{
                        if let Ok(exe)=std::env::current_exe(){
                            let config=serde_json::json!({"mcpServers":{"sema-desk":{"command":exe,"args":["--mcp", this.profile.id]}}});
                            cx.write_to_clipboard(ClipboardItem::new_string(config.to_string()));
                            this.info=Some("Конфигурация MCP скопирована. Вставьте её в настройки клиента.".into());
                        }else{this.error=Some("Не удалось определить путь к Desk.".into());}
                        cx.notify();
                    });
                }))
            }).into_any_element()
    }
}
