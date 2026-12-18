//! Разговор с Sema Server: экран (`GET /api/ui`) и действие (`POST /api/action`).
//! Тот же договор, что у браузера: приложение не знает предметной области.

use crate::dsl::{Document, DICTIONARY};
use anyhow::{anyhow, Context as _, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

const BODY_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
    tz: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ActionRequest {
    pub action: String,
    pub target: String,
    pub screen: String,
    pub filter: String,
    pub params: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Health {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub version: String,
}

/// Ответ на запрос экрана: новый документ или «не изменился» (304 по ETag).
pub enum Fetched {
    Changed(Document, Option<String>),
    Same,
}

impl Client {
    pub fn new(base: impl Into<String>, token: impl Into<String>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build()
            .into();
        Client { base: base.into(), token: token.into(), agent, tz: local_timezone() }
    }

    pub fn health(&self) -> Result<Health> {
        let mut resp = self
            .agent
            .get(&format!("{}/api/health", self.base))
            .config()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .call()?;
        if !resp.status().is_success() {
            return Err(anyhow!("health: HTTP {}", resp.status()));
        }
        Ok(resp.body_mut().read_json()?)
    }

    /// Экран по адресу. `etag` — от прошлого ответа: сервер ответит 304,
    /// и перерисовывать нечего.
    pub fn screen(&self, screen: &str, filter: &str, etag: Option<&str>) -> Result<Fetched> {
        let mut req = self
            .agent
            .get(&format!("{}/api/ui", self.base))
            .query("screen", screen)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string());
        if !filter.is_empty() {
            req = req.query("filter", filter);
        }
        if !self.tz.is_empty() {
            req = req.header("X-Sema-TZ", &self.tz);
        }
        if let Some(tag) = etag {
            req = req.header("If-None-Match", tag);
        }
        let mut resp = req.call().context("Сёма не ответила на запрос экрана")?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(Fetched::Same);
        }
        let tag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(anyhow!("экран «{screen}»: HTTP {status} {}", text.trim()));
        }
        let doc: Document = resp.body_mut().with_config().limit(BODY_LIMIT).read_json()?;
        Ok(Fetched::Changed(doc, tag))
    }

    /// Действие человека. Сервер отвечает готовым документом экрана, на
    /// который действие увело.
    pub fn action(&self, req: &ActionRequest) -> Result<Document> {
        let mut resp = self
            .agent
            .post(&format!("{}/api/action", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string())
            .send_json(req)
            .context("Сёма не ответила на действие")?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(anyhow!("{}", text.trim().trim_start_matches("bad request: ")));
        }
        Ok(resp.body_mut().with_config().limit(BODY_LIMIT).read_json()?)
    }

    /// Файл Сёмы: байты отдаёт только сервер (`GET /api/files/<id>`).
    pub fn file(&self, id: &str) -> Result<(Vec<u8>, String)> {
        let mut resp = self
            .agent
            .get(&format!("{}/api/files/{}", self.base, id))
            .header("Authorization", &format!("Bearer {}", self.token))
            .call()?;
        if !resp.status().is_success() {
            return Err(anyhow!("файл {id}: HTTP {}", resp.status()));
        }
        let name = resp
            .headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split("filename=").nth(1))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_else(|| format!("sema-file-{id}"));
        let bytes = resp.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
        Ok((bytes, name))
    }
}

/// Часовой пояс машины по ссылке /etc/localtime: сервер берёт его как пояс
/// хозяина, если сам ещё не знает (`X-Sema-TZ`).
fn local_timezone() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        if !tz.is_empty() {
            return tz;
        }
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_str().and_then(|s| s.split("zoneinfo/").nth(1)).map(String::from))
        .unwrap_or_default()
}
