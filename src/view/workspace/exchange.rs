use super::*;

const STATUS_RETRY_MS: [u64; 8] = [0, 250, 500, 1000, 2000, 4000, 8000, 16000];

fn fetch_status(client: &Client) -> anyhow::Result<dsl::SpaceExchange> {
    let Fetched::Changed(doc, _) =
        client.screen("settings:agents~space-profile-state", "", None)?
    else {
        anyhow::bail!("Сёма не вернул состояние пространства");
    };
    doc.space_exchange
        .filter(|status| !status.profile_status.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Сёма не вернул статус профиля"))
}

fn profile_control_label(status: Option<&dsl::SpaceExchange>) -> &'static str {
    if status.is_some_and(|status| status.profile_selected) {
        "Выбрать, где управлять"
    } else {
        "Передать управление на сервер"
    }
}

impl Workspace {
    pub(super) fn refresh_exchange(&mut self, cx: &mut Context<Self>) {
        if !self.editing_active_space() {
            return;
        }
        self.exchange_generation += 1;
        let generation = self.exchange_generation;
        cx.spawn(async move |this, cx| {
            for delay in STATUS_RETRY_MS {
                if delay != 0 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(delay))
                        .await;
                }
                let Ok(client) = this.read_with(cx, |workspace, cx| {
                    (workspace.exchange_generation == generation
                        && workspace.editing_active_space())
                    .then(|| {
                        workspace
                            .active
                            .as_ref()
                            .and_then(|desk| desk.read(cx).client.clone())
                    })
                }) else {
                    return;
                };
                match client {
                    None => return,
                    Some(None) => continue,
                    Some(Some(client)) => {
                        // The controls become available as soon as the local process
                        // starts, even if its status response is delayed.
                        let _ = this.update(cx, |_, cx| cx.notify());
                        let result = cx
                            .background_executor()
                            .spawn(async move { fetch_status(&client) })
                            .await;
                        match result {
                            Ok(status) => {
                                let _ = this.update(cx, |workspace, cx| {
                                    workspace.apply_exchange_status(generation, Ok(status), cx);
                                });
                                return;
                            }
                            Err(error) if std::env::var_os("SEMA_DESK_DEBUG").is_some() => {
                                eprintln!("Не удалось прочитать состояние пространства: {error:#}");
                            }
                            Err(_) => {}
                        }
                    }
                }
            }
            let _ = this.update(cx, |workspace, cx| {
                workspace.apply_exchange_status(generation, Err(()), cx);
            });
        })
        .detach();
    }

    fn editing_active_space(&self) -> bool {
        matches!(self.form.as_ref().map(|form| &form.mode), Some(Mode::Rename(id)) if *id == self.list.current)
    }

    fn apply_exchange_status(
        &mut self,
        generation: u64,
        result: Result<dsl::SpaceExchange, ()>,
        cx: &mut Context<Self>,
    ) {
        if self.exchange_generation != generation || !self.editing_active_space() {
            return;
        }
        if let Ok(status) = &result {
            let peer = if status.profile_peer.is_empty() {
                "local"
            } else {
                status.profile_peer.as_str()
            };
            if let Some(active) = &self.active {
                active.update(cx, |desk, cx| {
                    local_waiting::remember_port(&desk.profile.data, status);
                    desk.observe_profile(peer, cx);
                });
            }
        }
        if let Some(form) = &mut self.form {
            form.exchange = Some(result);
        }
        cx.notify();
    }

    pub(super) fn exchange_view(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let mut section = v_flex()
            .gap(px(12.))
            .border_t_1()
            .border_color(c(pal::BORDER))
            .pt(px(20.))
            .child(
                text("Управление пространством", 18., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
            );
        if !matches!(&form.mode,Mode::Rename(id) if *id==self.list.current) {
            return section.child(text("Откройте это пространство, чтобы проверить подключение агента и настроить обмен.",14.,pal::MUTED)).into_any_element();
        }
        let dirty = self
            .caption()
            .is_none_or(|s| s.color != form.color || s.name != form.name.read(cx).value().as_str());
        let disabled = form.busy || dirty;
        let status = form
            .exchange
            .as_ref()
            .and_then(|result| result.as_ref().ok());
        let client_ready = self
            .active
            .as_ref()
            .is_some_and(|desk| desk.read(cx).client.is_some());
        let message = match &form.exchange {
            Some(Ok(status)) => crate::view::openspec::service_wording(&status.profile_status),
            Some(Err(())) => "Не удалось проверить, где открыто пространство.".into(),
            None => "Проверяю состояние пространства…".into(),
        };
        section = section
            .child(text(
                &message,
                15.,
                if status.is_some() {
                    pal::TEXT
                } else {
                    pal::MUTED
                },
            ))
            .child(
                Button::new("space-profile-control")
                    .primary()
                    .label(profile_control_label(status))
                    .disabled(disabled || !client_ready)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_agent_sync("settings:agents~space-profile", window, cx)
                    })),
            );
        let mut controls = h_flex().gap(px(10.)).flex_wrap();
        if status.is_some_and(|status| !status.paired && !status.connected)
            && cfg!(target_os = "macos")
        {
            controls = controls.child(
                Button::new("pair-local-agent")
                    .ghost()
                    .label(if form.pairing {
                        "Подключаю…"
                    } else {
                        "Подключить агента на этом Mac"
                    })
                    .disabled(disabled)
                    .on_click(cx.listener(|this, _, _, cx| this.pair_local(cx))),
            );
        }
        if dirty {
            section = section.child(text(
                "Перед переходом сохраните название и цвет.",
                13.,
                pal::MUTED,
            ));
        }
        section
            .child(
                controls
                    .child(
                        Button::new("space-agent-log")
                            .ghost()
                            .label("Подключения")
                            .disabled(disabled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_agent_sync("settings:agents~exchange", window, cx)
                            })),
                    )
                    .child(
                        Button::new("space-emergency-off")
                            .ghost()
                            .label("Отозвать все права…")
                            .disabled(disabled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_agent_sync("settings:agents~space-reset", window, cx)
                            })),
                    )
                    .child(
                        Button::new("refresh-space-exchange")
                            .ghost()
                            .label("Обновить")
                            .disabled(form.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_exchange(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Workspace {
    fn pair_local(&mut self, cx: &mut Context<Self>) {
        let Some(socket) = current_data(cx).and_then(crate::link::socket_path) else {
            return;
        };
        let Some(client) = self.active.as_ref().and_then(|d| d.read(cx).client.clone()) else {
            return;
        };
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if form.busy || !matches!(&form.mode, Mode::Rename(id) if *id==self.list.current) {
            return;
        }
        form.pairing = true;
        form.busy = true;
        form.error = None;
        cx.notify();
        let job = cx
            .background_executor()
            .spawn(async move { pair(&client, &socket) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(f) = this.form.as_mut().filter(|f| f.pairing) {
                    f.busy = false;
                    f.pairing = false;
                    f.error = result.err().map(String::from);
                    this.refresh_exchange(cx);
                }
            });
        })
        .detach();
    }
}

fn pair(client: &Client, socket: &Path) -> Result<(), &'static str> {
    use std::{
        io::Write,
        net::TcpListener,
        process::{Command, Stdio},
        time::Duration,
    };
    let exe = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or("Не найдена домашняя папка")?
        .join(".local/bin/semaagent");
    if !exe.is_file() || !socket.exists() {
        return Err("Проверьте установку агента и локальный сокет пространства");
    }
    let status = || match client.screen("settings:agents~space-profile-state", "", None) {
        Ok(Fetched::Changed(d, _)) => d.space_exchange,
        _ => None,
    };
    let state = status().ok_or("Не удалось проверить подключение")?;
    if state.paired || state.connected {
        return Err("Агент уже добавлен. Обновите статус.");
    }
    let action = |name: &str, params: &[(&str, &str)]| {
        client.action(&ActionRequest {
            action: name.into(),
            screen: "settings:agents@new".into(),
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        })
    };
    let link = if state.listen.is_empty() {
        let addr = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|_| "Не удалось выбрать локальный порт")?
            .to_string();
        action("set_agent_listen", &[("listen", &addr)])
            .map_err(|_| "Не удалось включить локальное подключение")?;
        addr
    } else if state
        .listen
        .parse::<std::net::SocketAddr>()
        .is_ok_and(|a| a.ip() == std::net::Ipv4Addr::LOCALHOST && a.port() != 0)
    {
        state.listen
    } else {
        return Err("У пространства уже есть другой адрес приёма агентов. Проверьте подключения.");
    };
    let doc = action(
        "invite_agent",
        &[("name", "Mac-Desktop"), ("role", "житель")],
    )
    .map_err(|_| "Не удалось пригласить агента")?;
    let code = &doc
        .components
        .iter()
        .flat_map(|c| &c.children)
        .find(|c| c.id == "invite-code" && !c.subtitle.is_empty())
        .ok_or("Не удалось получить приглашение")?
        .subtitle;
    let mut child = Command::new(exe)
        .arg("-pair-space")
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|_| "Не удалось запустить агент")?;
    let payload = serde_json::json!({"socket":socket,"link":link,"code":code});
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(payload.to_string().as_bytes()).is_ok());
    if !child.wait().is_ok_and(|r| r.success()) || !sent {
        return Err("Агент не принял приглашение. Проверьте версию службы и повторите.");
    }
    for _ in 0..22 {
        std::thread::sleep(Duration::from_secs(2));
        if status().is_some_and(|s| s.connected) {
            return Ok(());
        }
    }
    Err("Агент добавлен, но пока не вышел на связь. Проверьте службу и обновите статус.")
}

#[cfg(test)]
mod tests {
    use super::{dsl, profile_control_label};

    #[test]
    fn transfer_control_is_available_before_first_status_response() {
        assert_eq!(profile_control_label(None), "Передать управление на сервер");
        let doc: dsl::Document = serde_json::from_str(
            r#"{
            "spaceExchange": {
                "profileStatus": "Нет связи · на этом Mac",
                "profileSelected": true,
                "listen": "",
                "paired": false,
                "connected": false,
                "destinations": null
            },
            "components": null
        }"#,
        )
        .unwrap();
        let status = doc.space_exchange.unwrap();
        assert_eq!(status.profile_status, "Нет связи · на этом Mac");
        assert!(status.profile_peer.is_empty());
        assert_eq!(
            profile_control_label(Some(&status)),
            "Выбрать, где управлять"
        );
    }
}
