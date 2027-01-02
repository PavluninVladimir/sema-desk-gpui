use super::*;

const PORT_KEY: &str = "agentWaitingPort";

pub(crate) fn parse_url(url: &str) -> Option<u16> {
    let path = url.strip_prefix("sema-desk://waiting/")?;
    let port: u16 = path.parse().ok()?;
    (port != 0 && path == port.to_string()).then_some(port)
}

pub(in crate::view) fn saved_port(data: &std::path::Path) -> Option<u16> {
    crate::link::read_value(data, PORT_KEY).and_then(|v| serde_json::from_value(v).ok())
}

pub(in crate::view) fn remember_port(data: &std::path::Path, state: &dsl::SpaceExchange) {
    let port = state
        .listen
        .strip_prefix("127.0.0.1:")
        .and_then(|path| parse_url(&format!("sema-desk://waiting/{path}")))
        .filter(|_| state.paired);
    let value = serde_json::json!(port);
    if crate::link::read_value(data, PORT_KEY).unwrap_or_default() != value {
        let _ = crate::link::save_value(data, PORT_KEY, value);
    }
}

pub(in crate::view) const SCREEN: &str = "notifications";

impl Desk {
    pub(in crate::view) fn open_waiting_notifications(
        &mut self,
        port: u16,
        cx: &mut Context<Self>,
    ) {
        if self.client.is_some() {
            self.navigate(SCREEN.into(), cx);
        } else {
            self.pending_waiting = Some(port);
        }
    }

    pub(in crate::view) fn waiting_start_screen(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        #[cfg(target_os = "macos")]
        if let Some(client) = self.client.clone() {
            let data = self.profile.data.clone();
            let job = cx.background_executor().spawn(async move {
                // Этот служебный экран всегда читает состояние встроенного Сёмы.
                if let Ok(Fetched::Changed(doc, _)) =
                    client.screen("settings:agents~space-profile-peer", "", None)
                    && let Some(state) = doc.space_exchange
                {
                    remember_port(&data, &state);
                }
            });
            cx.spawn(async move |_, _| {
                job.await;
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
        self.pending_waiting.take().map(|_| SCREEN.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_url;
    #[test]
    fn waiting_url_only_selects_a_valid_port() {
        let port = parse_url("sema-desk://waiting/8123").unwrap();
        assert_eq!(port, 8123);
        for bad in [
            "https://waiting/8123",
            "sema-desk://waiting/0",
            "sema-desk://waiting/65536",
            "sema-desk://waiting/08123",
            "sema-desk://waiting/8123?screen=settings",
            "sema-desk://waiting/8123/extra",
            "sema-desk://waiting/-1",
        ] {
            assert!(parse_url(bad).is_none());
        }
    }
}
