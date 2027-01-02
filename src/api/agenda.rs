use super::*;
use jiff::civil::Date;

const AGENDA_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Processing {
    Normal,
    Local,
    Hybrid,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Hidden,
    Busy,
    Details,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AgendaSettings {
    pub mode: Processing,
    pub visibility: Visibility,
    pub tasks: bool,
    #[serde(default, deserialize_with = "list")]
    pub routes: Vec<ReserveRoute>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReserveRoute {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AgendaCalendar {
    pub id: String,
    pub title: String,
    pub writable: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AgendaKind {
    Event,
    Task,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgendaItem {
    pub kind: AgendaKind,
    pub title: String,
    pub start: Option<String>,
    pub end: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub busy: bool,
    #[serde(default)]
    pub technical: bool,
}

#[derive(Debug, Deserialize)]
pub struct AgendaDay {
    pub settings: AgendaSettings,
    #[serde(default, deserialize_with = "list")]
    pub calendars: Vec<AgendaCalendar>,
    #[serde(default, deserialize_with = "list")]
    pub items: Vec<AgendaItem>,
    pub partial: bool,
    pub revision: String,
    #[serde(default)]
    pub pending: usize,
}

// Пустые Go-срезы могут приходить как null.
fn list<'de, D, T>(deserializer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

impl Client {
    pub fn agenda_day(&self, date: Date, zone: &str) -> Result<AgendaDay> {
        let mut response = self
            .agent
            .get(&format!("{}/api/desk/agenda", self.base))
            .query("date", date.to_string())
            .query("tz", zone)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .config()
            .max_redirects(0)
            .timeout_global(Some(AGENDA_TIMEOUT))
            .build()
            .call()?;
        super::check_profile_response(response.headers())?;
        anyhow::ensure!(response.status().is_success(), "Повестка недоступна");
        Ok(response
            .body_mut()
            .with_config()
            .limit(8 << 20)
            .read_json()?)
    }

    pub fn save_agenda(&self, settings: &AgendaSettings, revision: &str) -> Result<()> {
        #[derive(Serialize)]
        struct Save<'a> {
            settings: &'a AgendaSettings,
            revision: &'a str,
        }

        #[derive(Deserialize)]
        struct Saved {
            ok: bool,
        }

        let mut response = self
            .agent
            .put(&format!("{}/api/desk/agenda", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .config()
            .max_redirects(0)
            .timeout_global(Some(AGENDA_TIMEOUT))
            .build()
            .send_json(Save { settings, revision })
            .context(
                "Не удалось получить подтверждение от Сёмы. Проверьте настройки после обновления.",
            )?;
        super::check_profile_response(response.headers())?;
        match response.status().as_u16() {
            409 | 412 => {
                anyhow::bail!("Настройки изменились. Обновите повестку и повторите правку.")
            }
            400 | 422 => {
                anyhow::bail!("Сёма отклонил параметры. Проверьте режим и выбранные календари.")
            }
            _ => anyhow::ensure!(response.status().is_success(), "Сёма не сохранил настройки"),
        }
        let saved: Saved = response
            .body_mut()
            .with_config()
            .limit(4096)
            .read_json()
            .context("Не удалось прочитать подтверждение. Проверьте настройки после обновления.")?;
        anyhow::ensure!(saved.ok, "Сёма не подтвердил сохранение");
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::net::UnixListener;

    #[test]
    fn agenda_uses_desk_bearer_date_zone_and_current_revision() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("agenda-{nonce}.sock"));
        let listener = UnixListener::bind(&path).unwrap();
        let reply = json!({
            "settings": {"mode": "normal", "visibility": "hidden", "tasks": false, "routes": null},
            "items": null, "calendars": null, "partial": true, "revision": "test-version"
        })
        .to_string();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for body in [reply, r#"{"ok":true}"#.into()] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(size) = lower.strip_prefix("content-length:") {
                        length = size.trim().parse::<usize>().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut request_body = vec![0; length];
                reader.read_exact(&mut request_body).unwrap();
                requests.push((head.to_ascii_lowercase(), request_body));
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            }
            requests
        });

        let client = Client::new(&Endpoint::Socket(path.clone()), "sema_d_test");
        let result = client
            .agenda_day("2026-12-27".parse().unwrap(), "Europe/Samara")
            .unwrap();
        assert!(result.items.is_empty() && result.calendars.is_empty());
        let mut settings = result.settings;
        settings.tasks = true;
        client.save_agenda(&settings, &result.revision).unwrap();
        let requests = server.join().unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(
            requests[0]
                .0
                .starts_with("get /api/desk/agenda?date=2026-12-27&tz=europe%2fsamara ")
        );
        assert!(requests[1].0.starts_with("put /api/desk/agenda "));
        assert!(
            requests
                .iter()
                .all(|(head, _)| head.contains("authorization: bearer sema_d_test"))
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&requests[1].1).unwrap(),
            json!({
                "settings": {"mode": "normal", "visibility": "hidden", "tasks": true, "routes": []},
                "revision": "test-version"
            })
        );
    }
}
