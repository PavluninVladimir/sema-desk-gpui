//! Встроенный Сёма: Sema Server, собранный из репозитория sema
//! (`scripts/build-server.sh`), живёт дочерним процессом приложения.
//! Слушает файл-сокет в каталоге данных или петлю на свободном порту
//! (`link.rs`), пускает по пропуску, который приложение придумывает при
//! каждом запуске (SEMA_DESK_TOKEN), а данные держит в своём каталоге.

mod profile;

use crate::api::Client;
use crate::keystore;
use crate::link::{self, Endpoint, Link};
use anyhow::{anyhow, Context as _, Result};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PID_FILE: &str = "desk-server.pid";
const LOG_FILE: &str = "desk-server.log";
const START_LIMIT: Duration = Duration::from_secs(60);

/// Номер процесса встроенного Сёмы — для остановки по сигналу, когда до
/// окна и его состояния уже не добраться.
static CHILD: AtomicI32 = AtomicI32::new(0);
static PID_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Приложение получило SIGTERM или SIGINT: та же чистая остановка, что при
/// обычном выходе.
#[cfg(unix)]
pub fn stop_on_signal() {
    let pid = CHILD.swap(0, Ordering::SeqCst);
    if pid <= 0 {
        return;
    }
    unsafe {
        libc::kill(pid, libc::SIGTERM);
        let until = Instant::now() + Duration::from_secs(8);
        let mut status = 0;
        while Instant::now() < until {
            if libc::waitpid(pid, &mut status, libc::WNOHANG) == pid {
                if let Some(p) = PID_PATH.lock().ok().and_then(|g| g.clone()) {
                    let _ = fs::remove_file(p);
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        libc::kill(pid, libc::SIGKILL);
    }
}

pub struct Embedded {
    child: Option<Child>,
    profile_lock: Option<fs::File>,
    pub at: Endpoint,
    pub token: String,
    /// Связь вышла не той, что выбрана: почему (показывается в окне).
    pub note: Option<String>,
    pub version: String,
    pub data: PathBuf,
    /// Фраза восстановления, заведённая при этом запуске.
    pub fresh_phrase: Option<String>,
}

/// Каталог данных встроенного Сёмы. SEMA_DESK_DATA — для разработки.
pub fn data_dir() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("SEMA_DESK_DATA") {
        if !v.is_empty() {
            return Ok(PathBuf::from(v));
        }
    }
    let base = dirs::data_dir().ok_or_else(|| anyhow!("не нашёл каталог данных пользователя"))?;
    Ok(base.join("SemaDesk").join("local"))
}

/// Где лежит сервер: рядом с приложением (в сборке .app — Contents/MacOS
/// или Contents/Resources), иначе — там, куда его положил
/// scripts/build-server.sh.
pub fn server_binary() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("SEMA_DESK_SERVER") {
        if !v.is_empty() {
            return Ok(PathBuf::from(v));
        }
    }
    let name = if cfg!(windows) { "sema-server.exe" } else { "sema-server" };
    let mut tried = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            tried.push(dir.join(name));
            tried.push(dir.join("../Resources").join(name));
        }
    }
    tried.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("build/server").join(name));
    tried
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .ok_or_else(|| anyhow!("нет Sema Server рядом с приложением — соберите его: scripts/build-server.sh"))
}

fn free_port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn new_token() -> Result<String> {
    let mut raw = [0u8; 24];
    getrandom::fill(&mut raw).map_err(|e| anyhow!("нет случайных чисел: {e}"))?;
    Ok(format!("sema_d_{}", raw.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Сервер прошлого запуска, оставшийся без приложения (оно упало или его
/// убили), держит замок каталога: новый Сёма на том же каталоге не
/// поднимется. Останавливаем его, только если это действительно наш сервер.
#[cfg(unix)]
fn stop_stale(data: &Path, bin: &Path) {
    let pid_path = data.join(PID_FILE);
    let Ok(text) = fs::read_to_string(&pid_path) else { return };
    let Ok(pid) = text.trim().parse::<i32>() else { return };
    if pid <= 1 {
        return;
    }
    // Старый клиент мог не держать замок. Завершать можно только
    // осиротевшее ядро с тем же исполняемым файлом и каталогом.
    let orphan = || {
        let expected = format!("{} -config {}", bin.display(), data.join("config.yaml").display());
        Command::new("ps")
            .args(["-ww", "-p", &pid.to_string(), "-o", "ppid=", "-o", "command="])
            .output()
            .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout)
                .trim().split_once(char::is_whitespace)
                .is_some_and(|(parent, cmd)| parent == "1" && cmd.trim_start() == expected))
    };
    if orphan() {
        // SAFETY: только положительный PID отдельного процесса, указателей нет.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        // SAFETY: сигнал 0 только проверяет существование процесса.
        let running = || unsafe { libc::kill(pid, 0) } == 0;
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until && running() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if running() && orphan() {
            // SAFETY: принадлежность положительного PID проверена повторно.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
    let _ = fs::remove_file(pid_path);
}

#[cfg(not(unix))]
fn stop_stale(_data: &Path, _bin: &Path) {}

fn log_tail(path: &Path) -> String {
    let Ok(mut f) = fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(2000)));
    let mut s = String::new();
    let _ = f.read_to_string(&mut s);
    s.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Запуск не удался: сервер остановился сам или не ответил.
enum Fail {
    Exited(anyhow::Error),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Fail {
    fn from(e: anyhow::Error) -> Self {
        Fail::Other(e)
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::Other(e.into())
    }
}

pub fn start() -> Result<Embedded> {
    let bin = server_binary()?;
    let data = data_dir()?;
    fs::create_dir_all(&data).with_context(|| format!("каталог данных {}", data.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&data, fs::Permissions::from_mode(0o700));
    }
    let profile_lock = profile::acquire(&data)?;
    stop_stale(&data, &bin);
    // ключ берётся один раз: при первом запуске он заводится здесь, и
    // фраза восстановления не должна потеряться на повторной попытке
    let key = keystore::key()?;
    let fresh = key.fresh.then(|| key.value.clone());
    let want = link::chosen(&data);
    let mut note = None;
    let first = match want {
        #[cfg(unix)]
        Link::Socket => match link::socket_path(&data) {
            Some(path) => Endpoint::Socket(path),
            None => {
                note = Some(format!(
                    "Путь к каталогу данных длиннее, чем допускает файл-сокет — связь по порту 127.0.0.1. Каталог: {}",
                    data.display()
                ));
                Endpoint::Port(free_port()?)
            }
        },
        _ => Endpoint::Port(free_port()?),
    };
    let mut emb = match launch(&bin, &data, &key.value, first.clone()) {
        Ok(emb) => emb,
        // сервер не поднялся на сокете (например, собран до того, как
        // научился слушать файл) — тот же Сёма по порту, и об этом сказано
        Err(Fail::Exited(e)) if first.link() == Link::Socket => {
            let emb = launch(&bin, &data, &key.value, Endpoint::Port(free_port()?)).map_err(|f| match f {
                Fail::Exited(e) | Fail::Other(e) => e,
            })?;
            let _ = e;
            note = Some(format!(
                "Сёма не открыл файл-сокет, поэтому связь идёт по порту 127.0.0.1. Подробности — в журнале {}",
                data.join(LOG_FILE).display()
            ));
            emb
        }
        Err(Fail::Exited(e)) | Err(Fail::Other(e)) => return Err(e),
    };
    emb.profile_lock = Some(profile_lock);
    emb.fresh_phrase = fresh;
    emb.note = note;
    Ok(emb)
}

fn launch(bin: &Path, data: &Path, key: &str, at: Endpoint) -> std::result::Result<Embedded, Fail> {
    let token = new_token()?;
    let log_path = data.join(LOG_FILE);
    let log = OpenOptions::new().create(true).append(true).open(&log_path)?;
    let mut cmd = Command::new(bin);
    // На macOS и Linux Go иначе называет локальную зону «Local».
    // Календарю для сохранения встреч нужно переносимое имя IANA.
    let zone = crate::api::local_timezone();
    if !zone.is_empty() {
        cmd.env("TZ", zone);
    }
    cmd.arg("-config")
        .arg(data.join("config.yaml"))
        .current_dir(data)
        .env("SEMA_DATA", data)
        .env("SEMA_LISTEN", at.listen())
        .env("SEMA_KEY", key)
        .env("SEMA_DESK_TOKEN", &token)
        .env_remove("SEMA_KEY_ENV")
        .env_remove("SEMA_TLS_LISTEN")
        .env_remove("SEMA_TLS_CERT")
        .env_remove("SEMA_TLS_KEY")
        .env_remove("SEMA_HOST_ALIAS")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        // приложение держит сигналы заблокированными (main::watch_signals),
        // а маска наследуется: без этого Сёма не услышал бы SIGTERM
        cmd.pre_exec(|| {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::pthread_sigmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
            Ok(())
        });
    }
    let child = cmd.spawn().with_context(|| format!("не запустился {}", bin.display()))?;
    CHILD.store(child.id() as i32, Ordering::SeqCst);
    let _ = fs::write(data.join(PID_FILE), child.id().to_string());
    if let Ok(mut g) = PID_PATH.lock() {
        *g = Some(data.join(PID_FILE));
    }
    let mut emb = Embedded {
        child: Some(child),
        profile_lock: None,
        at: at.clone(),
        token: token.clone(),
        note: None,
        version: String::new(),
        data: data.to_path_buf(),
        fresh_phrase: None,
    };
    let client = Client::new(&at, token);
    let until = Instant::now() + START_LIMIT;
    loop {
        if let Some(child) = emb.child.as_mut() {
            if let Some(status) = child.try_wait()? {
                // try_wait уже забрал процесс. В stop больше
                // нечего ждать, поэтому очищаем его PID до запасного запуска.
                emb.child = None;
                CHILD.store(0, Ordering::SeqCst);
                let _ = fs::remove_file(data.join(PID_FILE));
                return Err(Fail::Exited(anyhow!(
                    "Сёма остановился при запуске ({status}).\n{}\nЖурнал: {}",
                    log_tail(&log_path),
                    log_path.display()
                )));
            }
        }
        if let Ok(h) = client.health() {
            if h.ok {
                emb.version = h.version;
                return Ok(emb);
            }
        }
        if Instant::now() > until {
            return Err(Fail::Other(anyhow!("Сёма не ответил за минуту. Журнал: {}", log_path.display())));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl Embedded {
    /// Чистая остановка: сначала просьба (SIGTERM — сервер закрывает базу),
    /// через восемь секунд — принудительно.
    pub fn stop(&mut self) {
        // Оставляем файл на месте. Дескриптор освободится после остановки ядра.
        let _profile_lock = self.profile_lock.take();
        let Some(mut child) = self.child.take() else { return };
        CHILD.store(0, Ordering::SeqCst);
        #[cfg(unix)]
        unsafe {
            libc::kill(child.id() as i32, libc::SIGTERM);
        }
        let until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < until {
            if let Ok(Some(_)) = child.try_wait() {
                let _ = fs::remove_file(self.data.join(PID_FILE));
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_file(self.data.join(PID_FILE));
    }
}

impl Drop for Embedded {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod workspace_launch;
