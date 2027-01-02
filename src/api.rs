//! Разговор с Sema Server: экран (`GET /api/ui`) и действие (`POST /api/action`).
//! Тот же договор, что у браузера: приложение не знает предметной области.

use crate::dsl::{Document, DICTIONARY};
use crate::link::Endpoint;
use anyhow::{anyhow, Context as _, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

mod agenda;
mod local_secrets;
pub(crate) use local_secrets::{LOCAL_SECRETS_HEADER, LocalSecrets};
pub(crate) use local_secrets::{PROJECT_SECRET_EDIT_VALUE, PROJECT_SECRET_REVEAL};
mod openspec;
pub(crate) mod task_capture;
#[cfg(test)]
mod transfer;
pub use agenda::{
    AgendaCalendar, AgendaDay, AgendaKind, AgendaSettings, Processing, ReserveRoute, Visibility,
};

const BODY_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
    tz: String,
    profile_peer: String,
    secret_scope: Option<LocalSecrets>,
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

#[derive(Debug)]
pub(crate) struct ProfileReset(pub String);

impl std::fmt::Display for ProfileReset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Подключение пространства изменилось")
    }
}

impl std::error::Error for ProfileReset {}

pub(crate) fn check_profile_response(headers: &ureq::http::HeaderMap) -> Result<()> {
    if headers.get("X-Sema-Profile-Reset").is_some_and(|v| v == "1") {
        let peer = headers.get("X-Sema-Profile-Peer").and_then(|v| v.to_str().ok()).unwrap_or("local");
        return Err(ProfileReset(peer.into()).into());
    }
    Ok(())
}

impl Client {
    pub(crate) fn set_profile_peer(&mut self, peer: &str) {
        if self.secret_scope.is_none() {
            self.profile_peer = peer.into();
        }
    }

    pub(crate) fn profile_peer(&self) -> &str {
        &self.profile_peer
    }

    /// Клиент встроенного Сёмы: по порту на петле или через файл-сокет.
    pub fn new(at: &Endpoint, token: impl Into<String>) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build();
        let (base, agent) = match at {
            Endpoint::Port(p) => (format!("http://127.0.0.1:{p}"), ureq::Agent::from(config)),
            // у сокета нет адреса: имя хоста в запросе ничего не решает, а
            // «localhost» сервер принимает как имя этой машины
            #[cfg(unix)]
            Endpoint::Socket(path) => (
                "http://localhost".to_string(),
                ureq::Agent::with_parts(
                    config,
                    unix::UnixConnector(path.clone()),
                    ureq::unversioned::resolver::DefaultResolver::default(),
                ),
            ),
        };
        Client { base, token: token.into(), agent, tz: local_timezone(), profile_peer: "local".into(), secret_scope: None }
    }

    /// Ссылка для браузера на путь Сёмы (`/api/...`): у браузера нет пропуска
    /// приложения, и Сёма открывает для него временную дверь на петле.
    pub fn door(&self, path: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Door {
            url: String,
        }
        let mut resp = self
            .agent
            .post(&format!("{}/api/desk/door", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .send_json(serde_json::json!({ "path": path }))
            .context("Сёма не ответил на просьбу открыть ссылку в браузере")?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(anyhow!("ссылка для браузера: HTTP {status} {}", text.trim()));
        }
        Ok(resp.body_mut().read_json::<Door>()?.url)
    }

    pub(super) fn cached_code<T: serde::de::DeserializeOwned>(
        &self,
        root: &str,
        file: Option<&str>,
    ) -> Result<T> {
        let mut response = self
            .agent
            .post(&format!("{}/api/desk/full-profile/code", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .send_json(serde_json::json!({ "root": root, "file": file }))?;
        if !response.status().is_success() {
            return Err(anyhow!("Локальная копия кода недоступна"));
        }
        let body = response.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
        Ok(serde_json::from_slice(&body)?)
    }

    pub fn health(&self) -> Result<Health> {
        let mut resp = self
            .agent
            .get(&format!("{}/api/health", self.base))
            .config()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .call()?;
        check_profile_response(resp.headers())?;
        if !resp.status().is_success() {
            return Err(anyhow!("health: HTTP {}", resp.status()));
        }
        Ok(resp.body_mut().read_json()?)
    }

    /// Экран по адресу. `etag` — от прошлого ответа: сервер ответит 304,
    /// и перерисовывать нечего.
    pub fn screen(&self, screen: &str, filter: &str, etag: Option<&str>) -> Result<Fetched> {
        self.screen_query(screen, filter, "", etag)
    }

    pub fn screen_query(&self, screen: &str, filter: &str, search: &str, etag: Option<&str>) -> Result<Fetched> {
        if let Some(scope) = &self.secret_scope {
            anyhow::ensure!(scope.allows_screen(screen), "Этот экран не относится к открытому локальному хранилищу.");
        } else if self.profile_peer != "local" {
            anyhow::ensure!(!local_secrets::is_secret_route(screen), "Откройте хранилище на этом Mac.");
        }
        let mut req = self
            .agent
            .get(&format!("{}/api/ui", self.base))
            .query("screen", screen)
            .header("X-Sema-Layout", "desk")
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string());
        if self.secret_scope.is_some() {
            req = req.header(LOCAL_SECRETS_HEADER, "1").config().max_redirects(0).build();
        }
        if !search.is_empty() {
            req = req.query("search", search);
        }
        if !filter.is_empty() {
            req = req.query("filter", filter);
        }
        if !self.tz.is_empty() {
            req = req.header("X-Sema-TZ", &self.tz);
        }
        if let Some(tag) = etag {
            req = req.header("If-None-Match", tag);
        }
        let mut resp = req.call().context("Сёма не ответил на запрос экрана")?;
        self.check_route_response(resp.headers())?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(Fetched::Same);
        }
        let tag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(anyhow!("экран «{screen}»: HTTP {status} {}", text.trim()));
        }
        let mut doc: Document = resp.body_mut().with_config().limit(BODY_LIMIT).read_json()?;
        if let Some(scope) = &self.secret_scope {
            scope.check_document(&doc, Some(screen))?;
            scope.limit_document(&mut doc);
        }
        Ok(Fetched::Changed(doc, tag))
    }

    pub(crate) fn active_profile_peer(&self) -> Result<String> {
        match self.screen("settings:agents~space-profile-peer", "", None)? {
            Fetched::Changed(doc, _) => {
                let state = doc.space_exchange.context("Сёма не сообщил активный профиль")?;
                Ok(if state.profile_peer.is_empty() { "local".into() } else { state.profile_peer })
            }
            Fetched::Same => Err(anyhow!("Сёма не сообщил активный профиль")),
        }
    }

    /// Действие человека. Сервер отвечает готовым документом экрана, на
    /// который действие увело.
    pub fn action(&self, req: &ActionRequest) -> Result<Document> {
        if let Some(scope) = &self.secret_scope {
            anyhow::ensure!(!req.action.starts_with('$') && scope.allows_action(req),
                "Это действие недоступно в локальном хранилище.");
        } else if self.profile_peer != "local" {
            anyhow::ensure!(!local_secrets::is_secret_route(&req.screen)
                && !local_secrets::is_secret_action(&req.action), "Откройте хранилище на этом Mac.");
        }
        self.send_action(req)
    }

    pub fn action_with_files(&self, req: &ActionRequest, files: &[impl Serialize]) -> Result<Document> {
        anyhow::ensure!(self.secret_scope.is_none(), "Прикрепление файлов недоступно в локальном хранилище.");
        #[derive(Serialize)]
        struct WithFiles<'a, F> {
            #[serde(flatten)]
            action: &'a ActionRequest,
            #[serde(rename = "deskFiles")]
            files: &'a [F],
        }
        self.send_action(&WithFiles { action: req, files })
    }

    pub fn attach_chat_file(
        &self,
        mut req: ActionRequest,
        name: &str,
        data: impl Read,
        size: u64,
    ) -> Result<Document> {
        anyhow::ensure!(req.action == "attach_file" && req.target.parse::<i64>().is_ok_and(|id| id > 0),
            "Файл можно прикрепить только в открытом чате");
        let id = self.upload_binary(&req.screen, name, data, size)?;
        req.params.insert("value".into(), id.to_string());
        self.action(&req).context("Файл загружен, сервер не подтвердил его добавление в чат")
    }

    pub fn upload_project_document(&self, screen: &str, name: &str, data: impl Read, size: u64) -> Result<Document> {
        anyhow::ensure!(screen.starts_with("tasks:personal~hub:files") && screen.contains('@'), "Откройте документы проекта");
        let id = self.upload_binary(screen, name, data, size)?;
        self.action(&ActionRequest {
            action: "knowledge_project_file".into(),
            target: id.to_string(),
            screen: screen.into(),
            ..Default::default()
        }).context("Оригинал в хранилище. Не удалось добавить его в проект")
    }

    fn upload_binary(&self, origin: &str, name: &str, data: impl Read, size: u64) -> Result<i64> {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|error| anyhow!("Не удалось подготовить загрузку: {error}"))?;
        let boundary = format!("sema-desk-{:032x}", u128::from_ne_bytes(nonce));
        // The basename is a field value. The server uses it to infer the content type.
        let head = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n{name}\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\n{}\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"upload\"\r\n\r\n",
            origin,
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        let length = size.checked_add((head.len() + tail.len()) as u64)
            .context("Не удалось определить размер файла")?;
        let mut body = head.as_bytes().chain(data.take(size)).chain(tail.as_bytes());
        let mut response = self.agent.post(&format!("{}/api/files", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .header("Content-Length", length.to_string())
            .header("Expect", "100-continue")
            .send(ureq::SendBody::from_reader(&mut body)).context("Хранилище не ответило")?;
        check_profile_response(response.headers())?;
        if !response.status().is_success() {
            let detail = response.body_mut().with_config().limit(4096).read_to_string().unwrap_or_default();
            return Err(anyhow!("Хранилище отклонило файл: HTTP {} {}", response.status(), detail.trim()));
        }
        #[derive(Deserialize)]
        struct Upload { id: i64 }
        let upload: Upload = response.body_mut().with_config().limit(4096).read_json()?;
        anyhow::ensure!(upload.id > 0, "Хранилище не вернуло номер файла");
        Ok(upload.id)
    }

    fn send_action(&self, req: &impl Serialize) -> Result<Document> {
        let mut request = self
            .agent
            .post(&format!("{}/api/action", self.base))
            .header("X-Sema-Layout", "desk")
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string());
        if self.secret_scope.is_some() {
            request = request.header(LOCAL_SECRETS_HEADER, "1").config().max_redirects(0).build();
        }
        let mut resp = request.send_json(req).context("Сёма не ответил на действие")?;
        self.check_route_response(resp.headers())?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let text = resp.body_mut().with_config().limit(BODY_LIMIT).read_to_string()?;
            if status == 409 {
                if let Ok(conflict) = serde_json::from_str::<crate::draft::Conflict>(&text) {
                    return Err(conflict.into());
                }
            }
            return Err(anyhow!("{}", text.trim().trim_start_matches("bad request: ")));
        }
        let mut doc = resp.body_mut().with_config().limit(BODY_LIMIT).read_json()?;
        if let Some(scope) = &self.secret_scope {
            scope.check_document(&doc, None)?;
            scope.limit_document(&mut doc);
        }
        Ok(doc)
    }

    pub fn assist<T: serde::de::DeserializeOwned>(&self, req: &impl Serialize) -> Result<T> {
        let mut response = self.agent.post(&format!("{}/api/desk/assist", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .send_json(req)?;
        check_profile_response(response.headers())?;
        anyhow::ensure!(response.status().is_success(), "Подсказки недоступны");
        Ok(response.body_mut().with_config().limit(2 << 20).read_json()?)
    }

    pub fn mail_part(&self, path: &str) -> Result<Vec<u8>> {
        anyhow::ensure!((path.starts_with("/api/mail-incoming/") || path.starts_with("/api/meeting-file/")) && !path.contains("..")
            && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-?=".contains(&b)), "Некорректное вложение");
        let mut resp = self.agent.get(&format!("{}{path}", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer).call()?;
        check_profile_response(resp.headers())?;
        anyhow::ensure!(resp.status().is_success(), "Вложение недоступно");
        Ok(resp.body_mut().with_config().limit(20 << 20).read_to_vec()?)
    }

    /// Файл Сёмы: байты отдаёт только сервер (`GET /api/files/<id>`).
    pub fn file(&self, id: &str) -> Result<(Vec<u8>, String)> {
        let mut resp = self
            .agent
            .get(&format!("{}/api/files/{}", self.base, id))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .call()?;
        check_profile_response(resp.headers())?;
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
pub(crate) fn local_timezone() -> String {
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

/// HTTP поверх файла-сокета для ureq: та же работа, что у его TCP, только
/// соединение открывается к файлу. Соединения переиспользуются, пока сервер
/// их не закрыл (`is_open`).
#[cfg(unix)]
mod unix {
    use std::io::{self, Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;
    use ureq::unversioned::transport::{
        Buffers, ConnectionDetails, Connector, Either, LazyBuffers, NextTimeout, ShutdownHandle, Transport,
    };
    use ureq::Error;

    #[derive(Debug)]
    pub struct UnixConnector(pub PathBuf);

    impl<In: Transport> Connector<In> for UnixConnector {
        type Out = Either<In, UnixTransport>;

        fn connect(&self, details: &ConnectionDetails, chained: Option<In>) -> Result<Option<Self::Out>, Error> {
            if chained.is_some() {
                return Ok(chained.map(Either::A));
            }
            let stream = Arc::new(Sock(UnixStream::connect(&self.0)?));
            (details.register_shutdown)(Arc::downgrade(&stream) as std::sync::Weak<dyn ShutdownHandle>)?;
            let config = details.config;
            let buffers = LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size());
            Ok(Some(Either::B(UnixTransport { stream, buffers })))
        }
    }

    #[derive(Debug)]
    struct Sock(UnixStream);

    impl ShutdownHandle for Sock {
        fn shutdown(&self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
    }

    #[derive(Debug)]
    pub struct UnixTransport {
        stream: Arc<Sock>,
        buffers: LazyBuffers,
    }

    /// Сколько осталось до срока; срок вышел — ошибка с его причиной.
    fn left(t: NextTimeout) -> Result<Option<Duration>, Error> {
        if t.after.is_not_happening() {
            return Ok(None);
        }
        let d: Duration = *t.after;
        if d.is_zero() {
            return Err(Error::Timeout(t.reason));
        }
        Ok(Some(d))
    }

    /// Срок на чтение или запись. macOS отвечает EINVAL, если сервер уже
    /// закрыл соединение: ответ к этому времени целиком лежит в сокете, и
    /// без срока чтение не зависнет — оно отдаст ответ и конец, а запись
    /// получит EPIPE. Без этого ответ сервера, закрывшего соединение сразу
    /// после ответа, изредка становился ошибкой «Invalid argument».
    pub(super) fn set_timeout(r: io::Result<()>) -> io::Result<()> {
        match r {
            Err(e) if e.raw_os_error() == Some(EINVAL) => Ok(()),
            r => r,
        }
    }

    const EINVAL: i32 = 22; // одинаков на macOS и Linux

    fn io_err(e: io::Error, t: NextTimeout) -> Error {
        match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Error::Timeout(t.reason),
            _ => e.into(),
        }
    }

    impl Transport for UnixTransport {
        fn buffers(&mut self) -> &mut dyn Buffers {
            &mut self.buffers
        }

        fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
            let t = timeout.for_write();
            set_timeout(self.stream.0.set_write_timeout(left(t)?))?;
            let out = &self.buffers.output()[..amount];
            (&self.stream.0).write_all(out).map_err(|e| io_err(e, t))
        }

        fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
            let t = timeout.for_read();
            set_timeout(self.stream.0.set_read_timeout(left(t)?))?;
            let input = self.buffers.input_append_buf();
            let n = loop {
                match (&self.stream.0).read(input) {
                    Ok(n) => break n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(io_err(e, t)),
                }
            };
            self.buffers.input_appended(n);
            Ok(n > 0)
        }

        /// Соединение из запаса годится, только если сервер его не закрыл и
        /// ничего не прислал без спроса — как у TCP в ureq.
        fn is_open(&mut self) -> bool {
            let s = &self.stream.0;
            if s.set_nonblocking(true).is_err() {
                return false;
            }
            let mut buf = [0u8; 1];
            let open = matches!((&*s).read(&mut buf), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
            s.set_nonblocking(false).is_ok() && open
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    /// Клиент через файл-сокет: запрос доходит до сервера, ответ читается,
    /// второй запрос идёт по тому же соединению, а сломанный сервер — ошибка,
    /// а не зависание.
    #[test]
    fn profile_reset_requires_explicit_signal() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert("X-Sema-Profile-Peer", "remote-peer".parse().unwrap());
        assert!(check_profile_response(&headers).is_ok());
        headers.insert("X-Sema-Profile-Reset", "1".parse().unwrap());
        let error = check_profile_response(&headers).unwrap_err();
        assert_eq!(error.downcast_ref::<ProfileReset>().unwrap().0, "remote-peer");
        headers.remove("X-Sema-Profile-Peer");
        let error = check_profile_response(&headers).unwrap_err();
        assert_eq!(error.downcast_ref::<ProfileReset>().unwrap().0, "local");
    }

    #[test]
    fn client_over_socket() {
        let dir = std::env::temp_dir().join(format!("sd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let ln = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (conn, _) = ln.accept().unwrap();
            let mut r = BufReader::new(conn.try_clone().unwrap());
            let mut w = conn;
            let mut seen = Vec::new();
            for _ in 0..2 {
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap() == 0 {
                        return seen;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                seen.push(head);
                let body = r#"{"ok":true,"version":"1.0.99"}"#;
                write!(w, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                    .unwrap();
            }
            seen
        });
        let client = Client::new(&Endpoint::Socket(path.clone()), "sema_d_test");
        for _ in 0..2 {
            let h = client.health().unwrap();
            assert!(h.ok);
            assert_eq!(h.version, "1.0.99");
        }
        let seen = server.join().unwrap();
        assert_eq!(seen.len(), 2, "второй запрос пошёл новым соединением");
        assert!(seen[0].starts_with("GET /api/health HTTP/1.1"));
        assert!(seen[0].to_lowercase().contains("host: localhost"));
        let _ = std::fs::remove_file(&path);
        assert!(client.health().is_err(), "сокета нет, а клиент ответил");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Сервер ответил и закрыл соединение раньше, чем клиент поставил срок
    /// чтения. macOS на такой сокет отвечает EINVAL; ответ при этом цел и
    /// должен быть прочитан. Раньше это роняло `client_over_socket` через
    /// раз и выпуск Sema Desk 20 декабря 2026.
    #[test]
    fn timeout_on_closed_peer_keeps_answer() {
        use std::io::Read;
        use std::os::unix::net::UnixStream;
        let (mut a, mut b) = UnixStream::pair().unwrap();
        b.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        drop(b);
        super::unix::set_timeout(a.set_read_timeout(Some(std::time::Duration::from_secs(2)))).unwrap();
        let mut got = String::new();
        a.read_to_string(&mut got).unwrap();
        assert_eq!(got, "HTTP/1.1 200 OK\r\n\r\n");
        assert!(super::unix::set_timeout(Err(std::io::Error::from_raw_os_error(2))).is_err(), "чужая ошибка проглочена");
    }

    #[test]
    fn chat_attachment_uploads_bytes_then_uses_the_advertised_chat_target() {
        use std::{net::TcpListener, thread};
        struct RefusedFile;

        impl Read for RefusedFile {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                panic!("refused upload must not consume the file");
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, response) in [
                ("200 OK", r#"{"id":42}"#),
                ("200 OK", r#"{"screen":"chat:12"}"#),
                ("403 Forbidden", "загрузка выключена"),
                ("200 OK", r#"{"id":43}"#),
                ("500 Internal Server Error", "сбой добавления"),
                ("200 OK", r#"{"id":44}"#),
                ("200 OK", r#"{"screen":"tasks:personal~hub:files@sample"}"#),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    let n = reader.read_line(&mut line).unwrap();
                    assert!(n > 0);
                    if line == "\r\n" { break; }
                    head.push_str(&line);
                }
                let mut body = Vec::new();
                if status != "403 Forbidden" {
                    let length: u64 = head.lines().find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().unwrap())
                    }).unwrap();
                    if head.to_lowercase().contains("expect: 100-continue") {
                        reader.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
                    }
                    assert_eq!(reader.take(length).read_to_end(&mut body).unwrap() as u64, length);
                }
                requests.push((head, body));
                write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
            }
            requests
        });
        let client = Client::new(&Endpoint::Port(port), "synthetic-attachment");
        let req = ActionRequest {
            action: "attach_file".into(), target: "12".into(), screen: "chat:12".into(), ..Default::default()
        };
        let file = [0, 0xff, 1, 0xfe];
        let size = 21 << 20;
        let data = file.as_slice().chain(std::io::repeat(0xfc));
        assert_eq!(client.attach_chat_file(req.clone(), "план.txt", data, size).unwrap().screen, "chat:12");
        let refusal = client.attach_chat_file(req.clone(), "план.txt", RefusedFile, size).unwrap_err();
        assert!(refusal.to_string().contains("403"));
        assert!(refusal.to_string().contains("загрузка выключена"));
        let failure = client.attach_chat_file(req, "план.txt", file.as_slice(), file.len() as u64).unwrap_err();
        assert!(failure.to_string().contains("сервер не подтвердил его добавление в чат"));
        let project = "tasks:personal~hub:files@sample";
        assert!(client.upload_project_document("files", "план.pdf", RefusedFile, 2).is_err());
        assert_eq!(client.upload_project_document(project, "план.pdf", file.as_slice(), file.len() as u64).unwrap().screen, project);
        let req = server.join().unwrap();
        assert!(req[5].0.starts_with("POST /api/files "));
        assert!(String::from_utf8_lossy(&req[5].1).contains("план.pdf"));
        let link: serde_json::Value = serde_json::from_slice(&req[6].1).unwrap();
        assert_eq!(link["action"], "knowledge_project_file");
        assert_eq!(link["screen"], project);
        assert_eq!(link["target"], "44");
        assert!(req[0].0.starts_with("POST /api/files "));
        assert!(req[0].0.to_lowercase().contains("authorization: bearer synthetic-attachment"));
        let (head, data) = req[0].1.split_at(req[0].1.windows(file.len()).position(|window| window == file).unwrap());
        let head = String::from_utf8_lossy(head);
        assert!(head.contains("план.txt"));
        assert!(!head.contains("application/octet-stream"));
        let (data, tail) = data.split_at(size as usize);
        assert_eq!(&data[..file.len()], file);
        assert!(data[file.len()..].iter().all(|&b| b == 0xfc));
        assert!(tail.starts_with(b"\r\n--sema-desk-"));
        assert!(req[1].0.starts_with("POST /api/action "));
        let attached: serde_json::Value = serde_json::from_slice(&req[1].1).unwrap();
        assert_eq!(attached["action"], "attach_file");
        assert_eq!(attached["target"], "12");
        assert_eq!(attached["params"]["value"], "42");
        assert!(req[2].0.starts_with("POST /api/files "));
        assert!(req[3].0.starts_with("POST /api/files "));
        assert!(req[4].0.starts_with("POST /api/action "));
    }
}

impl Client {
    pub fn vault_field(&self, target: &str) -> Result<String> {
        self.fetch_vault_field(target, None)
    }

    pub(crate) fn project_secret_field(&self, screen: &str, target: &str, editing: bool) -> Result<String> {
        let project = self.secret_scope.as_ref()
            .and_then(|scope| scope.project_field(screen, target, editing))
            .context("Поле не относится к открытой записи проекта.")?;
        self.fetch_vault_field(target, Some(project))
    }

    fn fetch_vault_field(&self, target: &str, project: Option<&str>) -> Result<String> {
        anyhow::ensure!(self.profile_peer == "local", "Поле доступно только на локальном компьютере.");
        let mut request = self.agent.post(&format!("{}/api/desk/vault/field", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Layout", "desk")
            .header("X-Sema-Profile-Peer", &self.profile_peer);
        if self.secret_scope.is_some() {
            request = request.header(LOCAL_SECRETS_HEADER, "1").config().max_redirects(0).build();
        }
        let mut response = request.config().max_redirects(0).timeout_global(Some(Duration::from_secs(8)))
            .build().send_json(match project {
                Some(project) => serde_json::json!({"target":target,"project":project}),
                None => serde_json::json!({"target":target}),
            })?;
        self.check_route_response(response.headers())?;
        if response.status().as_u16() != 200 {
            return Err(anyhow!("Поле недоступно"));
        }
        Ok(response.body_mut().with_config().limit(65536).read_to_string()?)
    }
}
