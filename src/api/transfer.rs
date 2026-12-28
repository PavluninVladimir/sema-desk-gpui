//! Разовый перенос. Клиент хранит ключ и пакет только в памяти открытого окна.
use super::{BODY_LIMIT, Client};
use anyhow::{Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

const SRC: &str = "/api/desk/transfer/v1";
const DST: &str = "/api/workspaces/v1";

#[cfg(test)]
mod live;

#[derive(Clone, Deserialize)]
pub struct Section {
    pub id: String,
    pub count: usize,
    pub available: bool,
    #[serde(default)]
    pub reason: String,
}
#[derive(Clone, Deserialize)]
struct Source {
    workspace: String,
    mode: String,
    sections: Vec<Section>,
}

#[derive(Clone)]
pub struct Connection {
    source: Client,
    target: Client,
    profile: Source,
    pub destination: String,
}
#[derive(Clone)]
pub struct Preview {
    pub id: String,
    pub sections: Vec<Section>,
    revision: String,
    digest: String,
    pub expires_at: String,
}
#[derive(Clone, Deserialize, Default)]
pub struct Counts {
    pub tasks: usize,
    pub calendar: usize,
    pub notes: usize,
}
impl Counts {
    pub fn total(&self) -> usize {
        self.tasks
            .saturating_add(self.calendar)
            .saturating_add(self.notes)
    }
}
#[derive(Clone, Deserialize)]
pub struct Receipt {
    #[serde(rename = "transfer_id")]
    pub id: String,
    pub state: String,
    pub inserted: Counts,
    pub duplicates: Counts,
}
fn field(v: &Value, key: &str) -> Result<String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .ok_or_else(|| anyhow!("Неполный ответ сервера"))
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn operation_id(s: &str) -> bool {
    let mut groups = s.split('-');
    [8, 4, 4, 4, 12].into_iter().all(|len| {
        groups
            .next()
            .is_some_and(|group| group.len() == len && group.bytes().all(|c| c.is_ascii_hexdigit()))
    }) && groups.next().is_none()
}
fn base(raw: &str) -> Result<String> {
    let raw = raw.trim();
    let uri: ureq::http::Uri = raw
        .parse()
        .map_err(|_| anyhow!("Нужен адрес HTTPS без пути и параметров"))?;
    let host = uri
        .authority()
        .ok_or_else(|| anyhow!("Укажите адрес сервера"))?
        .as_str();
    ensure!(
        uri.scheme_str() == Some("https")
            && !host.contains('@')
            && uri.host().is_some_and(|s| !s.is_empty())
            && uri.path() == "/"
            && uri.query().is_none()
            && raw.trim_end_matches('/') == format!("https://{host}")
            && !host.contains(['\\', '%'])
            && !host.ends_with(':'),
        "Нужен адрес HTTPS без логина, пути и параметров"
    );
    Ok(format!("https://{host}"))
}
fn request(c: &Client, method: &str, path: &str, data: Value) -> Result<Value> {
    let url = format!("{}{path}", c.base);
    let auth = format!("Bearer {}", c.token);
    let mut response = match method {
        "GET" => c.agent.get(&url).header("Authorization", &auth).call(),
        "POST" => c
            .agent
            .post(&url)
            .header("Authorization", &auth)
            .send_json(data),
        "PUT" => c
            .agent
            .put(&url)
            .header("Authorization", &auth)
            .send_json(data),
        "DELETE" => c.agent.delete(&url).header("Authorization", &auth).call(),
        _ => bail!("Недопустимая операция"),
    }
    .map_err(|_| anyhow!("Нет связи с ядром. Проверьте адрес и сертификат."))?;
    let code = response.status().as_u16();
    match code {
        204 => return Ok(Value::Null),
        200..=299 => {}
        401 | 403 => bail!("Доступ запрещён. Проверьте профиль и ключ владельца."),
        404 => bail!("Операция недоступна. Проверьте версию сервера и номер переноса."),
        409 => bail!("Данные изменились. Проверьте состояние переноса перед повтором."),
        410 => bail!("Срок подтверждения истёк. Подготовьте новый перенос."),
        413 => bail!("Объём превышает предел. Выберите меньше разделов."),
        _ => bail!("Сервер отклонил операцию (HTTP {code})."),
    }
    response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_json()
        .map_err(|_| anyhow!("Ответ ядра не удалось прочитать"))
}

impl Connection {
    pub fn connect(source: Client, address: String, key: String, ca: String) -> Result<Self> {
        let origin = base(&address)?;
        let token = key.trim();
        ensure!(
            !token.is_empty() && token.len() <= 4096 && token.bytes().all(|c| c.is_ascii_graphic()),
            "Проверьте ключ владельца"
        );
        let mut conf = ureq::Agent::config_builder()
            .max_redirects(0)
            .proxy(None)
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false);
        if !ca.trim().is_empty() {
            let path = std::path::Path::new(ca.trim());
            ensure!(
                path.is_absolute()
                    && path.is_file()
                    && path.metadata().is_ok_and(|m| m.len() <= 256 * 1024),
                "Выберите файл сертификата центра в формате PEM"
            );
            let raw =
                std::fs::read(path).map_err(|_| anyhow!("Не удалось прочитать сертификат"))?;
            ensure!(
                !String::from_utf8_lossy(&raw).contains("PRIVATE KEY"),
                "Укажите публичный сертификат, без секретного ключа"
            );
            let cert =
                Certificate::from_pem(&raw).map_err(|_| anyhow!("Ожидается сертификат PEM"))?;
            conf = conf.tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::new_with_certs(&[cert]))
                    .build(),
            );
        }
        let target = Client {
            base: origin,
            token: token.to_owned(),
            agent: ureq::Agent::from(conf.build()),
            tz: source.tz.clone(),
        };
        Self::identify(source, target)
    }
    fn identify(source: Client, target: Client) -> Result<Self> {
        let profile: Source = serde_json::from_value(request(
            &source,
            "GET",
            &format!("{SRC}/source"),
            Value::Null,
        )?)?;
        ensure!(
            profile.mode == "normal",
            "Этот режим профиля не разрешает перенос содержимого"
        );
        let dst = request(&target, "GET", &format!("{DST}/self"), Value::Null)?;
        let destination = field(&dst, "workspace")?;
        ensure!(
            id(&destination)
                && id(&profile.workspace)
                && destination != profile.workspace
                && dst["role"] == "owner",
            "Нужен ключ владельца другого пространства"
        );
        Ok(Self {
            source,
            target,
            profile,
            destination,
        })
    }
    pub fn origin(&self) -> &str {
        &self.target.base
    }
    pub fn sections(&self) -> &[Section] {
        &self.profile.sections
    }
    fn path(&self) -> String {
        format!("{DST}/{}/transfers", self.destination)
    }
    fn matches(&self, v: &Value, nonce: &str) -> Result<()> {
        ensure!(
            operation_id(nonce)
                && v["transfer_id"] == nonce
                && v["source_workspace"] == self.profile.workspace
                && v["destination_workspace"] == self.destination,
            "Изменилось пространство или номер операции"
        );
        Ok(())
    }
    pub fn receipt(&self, id: &str) -> Result<Receipt> {
        let id = id.trim();
        ensure!(operation_id(id), "Проверьте номер операции");
        let id = id.to_ascii_lowercase();
        let path = format!("{}/{}", self.path(), id);
        let data = request(&self.target, "GET", &path, Value::Null)?;
        self.matches(&data, &id)?;
        ensure!(
            matches!(data["state"].as_str(), Some("applied" | "rolled_back")),
            "Квитанции пока нет. Её выдаёт сервер после завершения переноса."
        );
        Ok(serde_json::from_value(data)?)
    }
    pub fn prepare(&self, mut sections: Vec<String>) -> Result<Preview> {
        sections.sort();
        sections.dedup();
        ensure!(
            !sections.is_empty()
                && sections
                    .iter()
                    .all(|id| matches!(id.as_str(), "calendar" | "tasks" | "notes")
                        && self.sections().iter().any(|s| s.available && &s.id == id)),
            "Выберите доступный раздел"
        );
        let i = request(
            &self.target,
            "POST",
            &self.path(),
            json!({"source_workspace":self.profile.workspace,"sections":sections}),
        )?;
        let nonce = field(&i, "transfer_id")?;
        self.matches(&i, &nonce)?;
        let mut accepted: Vec<String> = serde_json::from_value(i["sections"].clone())?;
        accepted.sort();
        ensure!(
            accepted == sections && i["state"] == "prepared",
            "Изменился состав запроса"
        );
        let plan = request(
            &self.source,
            "POST",
            &format!("{SRC}/plans"),
            json!({"transfer_id":nonce,"destination_workspace":self.destination,"sections":sections,"expires_at":i["expires_at"]}),
        )?;
        self.matches(&plan, &nonce)?;
        let list: Vec<Section> = serde_json::from_value(plan["sections"].clone())?;
        let mut ids = list.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        ids.sort();
        ensure!(
            ids == sections && list.iter().all(|s| s.available),
            "Источник не подтвердил состав"
        );
        Ok(Preview {
            id: nonce,
            sections: list,
            revision: field(&plan, "revision")?,
            digest: field(&plan, "digest")?,
            expires_at: field(&plan, "expires_at")?,
        })
    }
    pub fn confirm(&self, p: &Preview) -> Result<Receipt> {
        let path = format!("{}/{}", self.path(), p.id);
        // Сначала проверяем квитанцию. Ответ мог потеряться уже после успешного приёма.
        let prior = request(&self.target, "GET", &path, Value::Null)?;
        self.matches(&prior, &p.id)?;
        if prior["state"] == "applied" {
            return Ok(serde_json::from_value(prior)?);
        }
        if prior["state"] == "prepared" {
            let result = request(
                &self.target,
                "POST",
                &format!("{path}/confirm"),
                json!({"confirmed":true,"digest":p.digest,"revision":p.revision}),
            )?;
            self.matches(&result, &p.id)?;
            ensure!(
                result["state"] == "confirmed",
                "Нет подтверждения от сервера"
            );
        } else {
            ensure!(prior["state"] == "confirmed", "План больше недоступен")
        }
        let b = request(
            &self.source,
            "POST",
            &format!("{SRC}/plans/{}/export", p.id),
            json!({"revision":p.revision,"confirmed":true}),
        )?;
        self.matches(&b, &p.id)?;
        ensure!(
            b["digest"] == p.digest && b["revision"] == p.revision,
            "Источник изменился"
        );
        let data = request(
            &self.target,
            "PUT",
            &path,
            json!({"confirmed":true,"bundle":b}),
        )?;
        self.matches(&data, &p.id)?;
        ensure!(data["state"] == "applied", "Перенос не подтверждён");
        Ok(serde_json::from_value(data)?)
    }
    pub fn cancel(&self, p: &Preview) -> Result<()> {
        let target = request(
            &self.target,
            "DELETE",
            &format!("{}/{}", self.path(), p.id),
            Value::Null,
        );
        let source = request(
            &self.source,
            "DELETE",
            &format!("{SRC}/plans/{}", p.id),
            Value::Null,
        );
        target?;
        source?;
        Ok(())
    }
    pub fn rollback(&self, receipt: &Receipt) -> Result<Receipt> {
        ensure!(operation_id(&receipt.id), "Проверьте номер операции");
        let data = request(
            &self.target,
            "POST",
            &format!("{}/{}/rollback", self.path(), receipt.id),
            json!({"confirmed":true}),
        )?;
        self.matches(&data, &receipt.id)?;
        ensure!(data["state"] == "rolled_back", "Откат не подтверждён");
        Ok(serde_json::from_value(data)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_destination_validation() {
        assert_eq!(
            base("https://server.example:8443/").unwrap(),
            "https://server.example:8443"
        );
        for v in [
            "http://server.example",
            "https://guest@server.example",
            "https://host/foo",
            "https://host/?x",
            "https://host/#x",
            "ftp://host",
            "//server",
            "https://server%40host",
        ] {
            assert!(base(v).is_err(), "{v}");
        }
        for v in ["", "..", "f/../../etc", "one%2Ftwo", "a?b", "foo#1"] {
            assert!(!id(v))
        }
    }

    #[test]
    fn operation_number_is_a_uuid() {
        assert!(operation_id("84f11d0a-0b25-4b13-947f-09517b480be5"));
        for invalid in [
            "sema_workspace_token",
            "../84f11d0a-0b25-4b13-947f-09517b480be5",
            "84f11d0a-0b25-4b13-947f-09517b480be5\n",
            "84f11d0a-0b25-4b13-947f-09517b480be5-a",
            "84f11d0a-0b25-4b13-94x7-09517b480be5",
        ] {
            assert!(!operation_id(invalid));
        }
    }
}
