//! Разговор с Sema Server: экран (`GET /api/ui`) и действие (`POST /api/action`).
//! Тот же договор, что у браузера: приложение не знает предметной области.

use crate::dsl::{Document, DICTIONARY};
use crate::link::Endpoint;
use anyhow::{anyhow, Context as _, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

mod agenda;
pub(crate) mod transfer;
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
        Client { base, token: token.into(), agent, tz: local_timezone() }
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
            .send_json(serde_json::json!({ "path": path }))
            .context("Сёма не ответил на просьбу открыть ссылку в браузере")?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(anyhow!("ссылка для браузера: HTTP {status} {}", text.trim()));
        }
        Ok(resp.body_mut().read_json::<Door>()?.url)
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
        self.screen_query(screen, filter, "", etag)
    }

    pub fn screen_query(&self, screen: &str, filter: &str, search: &str, etag: Option<&str>) -> Result<Fetched> {
        let mut req = self
            .agent
            .get(&format!("{}/api/ui", self.base))
            .query("screen", screen)
            .header("X-Sema-Layout", "desk")
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string());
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
        self.send_action(req)
    }

    pub fn action_with_files(&self, req: &ActionRequest, files: &[impl Serialize]) -> Result<Document> {
        #[derive(Serialize)]
        struct WithFiles<'a, F> {
            #[serde(flatten)]
            action: &'a ActionRequest,
            #[serde(rename = "deskFiles")]
            files: &'a [F],
        }
        self.send_action(&WithFiles { action: req, files })
    }

    fn send_action(&self, req: &impl Serialize) -> Result<Document> {
        let mut resp = self
            .agent
            .post(&format!("{}/api/action", self.base))
            .header("X-Sema-Layout", "desk")
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-UI", &DICTIONARY.to_string())
            .send_json(req)
            .context("Сёма не ответил на действие")?;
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
        Ok(resp.body_mut().with_config().limit(BODY_LIMIT).read_json()?)
    }

    pub fn assist<T: serde::de::DeserializeOwned>(&self, req: &impl Serialize) -> Result<T> {
        let mut response = self.agent.post(&format!("{}/api/desk/assist", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .send_json(req)?;
        anyhow::ensure!(response.status().is_success(), "Подсказки недоступны");
        Ok(response.body_mut().with_config().limit(2 << 20).read_json()?)
    }

    pub fn mail_part(&self, path: &str) -> Result<Vec<u8>> {
        anyhow::ensure!((path.starts_with("/api/mail-incoming/") || path.starts_with("/api/meeting-file/")) && !path.contains("..")
            && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-?=".contains(&b)), "Некорректное вложение");
        let mut resp = self.agent.get(&format!("{}{path}", self.base))
            .header("Authorization", &format!("Bearer {}", self.token)).call()?;
        anyhow::ensure!(resp.status().is_success(), "Вложение недоступно");
        Ok(resp.body_mut().with_config().limit(20 << 20).read_to_vec()?)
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
}
