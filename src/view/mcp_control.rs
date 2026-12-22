use super::*;
use crate::mcp;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use std::cell::Cell;

thread_local! { static ENABLED:Cell<bool>=const {Cell::new(false)}; }
impl Desk {
    pub(super) fn start_mcp_watch(cx: &mut Context<Self>) {
        let Ok(dir) = crate::server::data_dir() else {
            return;
        };
        ENABLED.set(mcp::enabled(&dir));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                if !ENABLED.get() {
                    continue;
                }
                let free = this.update(cx, |this, _| {
                    !this.busy
                        && this.pending.is_none()
                        && !this.centre_open
                        && this.doc.is_some()
                        && !this.screen.contains(":new")
                        && !this.screen.contains("compose")
                });
                let Ok(free) = free else { break };
                if !free {
                    continue;
                }
                if let Some((title, screen)) = mcp::take(&dir) {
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
            }
        })
        .detach();
    }

    pub(super) fn accept_mcp(&mut self, screen: String, cx: &mut Context<Self>) {
        if ENABLED.get()
            && mcp::valid_target(&screen)
            && crate::server::data_dir().is_ok_and(|dir| mcp::enabled(&dir))
        {
            self.navigate(screen, cx);
        } else {
            self.info = Some("Переход по MCP недоступен.".into());
            cx.notify();
        }
    }

    pub(super) fn mcp_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let handle = cx.weak_entity();
        let enabled = ENABLED.get();
        Button::new("desk-mcp").outline().small()
            .label(if enabled {"MCP включён"}else{"MCP"})
            .tooltip("Локальное управление разделами. Каждый переход нужно подтвердить в Desk.")
            .icon(Icon::default().path("icons/chevron-down.svg").size(px(13.)))
            .dropdown_menu_with_anchor(Anchor::TopRight,move|menu,_,_|{
                let target=handle.clone();
                let copy=handle.clone();
                menu.item(PopupMenuItem::new(if enabled {"Выключить управление по MCP"}else{"Включить переходы с подтверждением"}).on_click(move|_,_,cx|{
                    let _=target.update(cx,|this,cx|{
                        let result=crate::server::data_dir().and_then(|dir|{
                            crate::link::save_value(&dir,mcp::KEY,(!enabled).into())?;
                            if enabled{mcp::clear(&dir);}
                            Ok(())
                        });
                        match result{
                            Ok(())=>{ENABLED.set(!enabled);this.info=Some(if enabled{"Управление по MCP выключено."}else{"MCP включён. Подтверждайте переходы в Desk. Содержимое разделов клиенту недоступно."}.into());}
                            Err(e)=>this.error=Some(format!("Не удалось сохранить настройку MCP. {e}"))
                        }
                        cx.refresh_windows();
                    });
                })).item(PopupMenuItem::new("Скопировать конфигурацию MCP").on_click(move|_,_,cx|{
                    let _=copy.update(cx,|this,cx|{
                        if let Ok(exe)=std::env::current_exe(){
                            let config=serde_json::json!({"mcpServers":{"sema-desk":{"command":exe,"args":["--mcp"]}}});
                            cx.write_to_clipboard(ClipboardItem::new_string(config.to_string()));
                            this.info=Some("Конфигурация MCP скопирована. Вставьте её в настройки клиента.".into());
                        }else{this.error=Some("Не удалось определить путь к Desk.".into());}
                        cx.notify();
                    });
                }))
            }).into_any_element()
    }
}
