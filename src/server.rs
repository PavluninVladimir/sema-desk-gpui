//! Встроенный Сёма: Sema Server, собранный из репозитория sema
//! (`scripts/build-server.sh`), живёт дочерним процессом приложения.
//! Слушает файл-сокет в каталоге данных или петлю на свободном порту
//! (`link.rs`), пускает по пропуску, который приложение придумывает при
//! каждом запуске (SEMA_DESK_TOKEN), а данные держит в своём каталоге.

mod processes;
mod profile;

use crate::api::Client;
use crate::keystore;
use crate::link::{self, Endpoint, Link};
use crate::spaces::{self, Profile};
use processes::{Running, SERVERS};
use anyhow::{anyhow, ensure, Context as _, Result};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PID_FILE: &str = "desk-server.pid";
const LOG_FILE: &str = "desk-server.log";
const START_LIMIT: Duration = Duration::from_secs(60);

/// При выходе сначала останавливаем все запущенные нами процессы.
pub fn shutdown() {
    SERVERS.shutdown();
}

pub struct Embedded {
    process: Option<Arc<Mutex<Running>>>,
    profile_lock: Option<fs::File>,
    pub at: Endpoint,
    pub token: String,
    /// Связь вышла не той, что выбрана: почему (показывается в окне).
    pub note: Option<String>,
    pub version: String,
    /// Фраза восстановления, заведённая при этом запуске.
    pub fresh_phrase: Option<String>,
}

/// Где лежит сервер: рядом с приложением (в сборке .app — Contents/MacOS
/// или Contents/Resources), иначе — там, куда его положил
/// scripts/build-server.sh.
pub fn server_binary() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("SEMA_DESK_SERVER") {
        if !v.is_empty() {
            return Ok(std::path::absolute(v)?);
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

pub fn start(profile: &Profile, recovery: Option<&str>) -> Result<Embedded> {
    let data = &profile.data;
    spaces::private_dir(data)?;
    let profile_lock = profile::acquire(data)?;
    for name in ["sema.db", "sema.db-wal", "sema.db-shm"] {
        ensure!(!data.join(name).symlink_metadata().is_ok_and(|meta| meta.is_symlink()),
            "Файл {name} должен находиться в каталоге пространства");
    }
    let bin = server_binary()?;
    stop_stale(data, &bin);
    if let Some(value) = recovery {
        check_recovery(&bin, data, value).and_then(|()| keystore::restore(profile, value))
            .map_err(RecoveryError)?;
    }
    let key = keystore::prepare(profile, false)?;
    let fresh = key.fresh.then(|| key.value.clone());
    let want = link::chosen(data);
    let mut note = None;
    let first = match want {
        #[cfg(unix)]
        Link::Socket => match link::socket_path(data) {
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
    let mut emb = match launch(&bin, data, &key.value, first.clone()) {
        Ok(emb) => emb,
        // сервер не поднялся на сокете (например, собран до того, как
        // научился слушать файл) — тот же Сёма по порту, и об этом сказано
        Err(Fail::Exited(e)) if first.link() == Link::Socket => {
            let emb = launch(&bin, data, &key.value, Endpoint::Port(free_port()?)).map_err(|f| match f {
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

fn command(bin: &Path, data: &Path, key: &str) -> Result<Command> {
    let mut cmd = Command::new(std::path::absolute(bin)?);
    cmd.env_clear();
    // Установленные CLI ищут программы и вход по подписке в профиле пользователя.
    // Переменные Сёмы задаём отдельно для пространства. Ключи API из оболочки
    // не наследуются. Для сетевых клиентов сохраняем настройки прокси и доверия.
    for name in [
        "PATH", "LANG", "LC_ALL", "LC_CTYPE", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT",
        "HOME", "USER", "LOGNAME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
        "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "ALL_PROXY",
        "http_proxy", "https_proxy", "no_proxy", "all_proxy", "SSL_CERT_FILE", "SSL_CERT_DIR",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let temp = data.join("tmp");
    spaces::private_dir(&temp)?;
    let zone = crate::api::local_timezone();
    if !zone.is_empty() { cmd.env("TZ", zone); }
    cmd.arg("-config").arg(data.join("config.yaml")).current_dir(data)
        .env("SEMA_DATA", data).env("SEMA_KEY", key).env("SEMA_KEY_ENV", "SEMA_KEY")
        .env("TMPDIR", &temp).env("TEMP", &temp).env("TMP", &temp)
        .stdin(Stdio::null());
    Ok(cmd)
}

#[derive(Debug)]
pub struct RecoveryError(anyhow::Error);
impl std::fmt::Display for RecoveryError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{:#}", self.0)
    }
}
impl std::error::Error for RecoveryError {}

fn check_recovery(bin: &Path, data: &Path, value: &str) -> Result<()> {
    crate::phrase::validate(value)?;
    let status = command(bin, data, value)?.arg("-doctor").args(["-listen", "127.0.0.1:0"]).output()
        .context("Не удалось проверить фразу восстановления")?;
    // Самоосмотр может сообщить и о других настройках. Здесь нужен только его ответ о ключе.
    let text = String::from_utf8_lossy(&status.stdout);
    ensure!(text.lines().filter_map(|line| line.split_once(']'))
        .any(|(_, line)| line.trim().strip_prefix("Ключ шифрования").is_some_and(|s| s.trim() == "подходит")),
        "Не удалось подтвердить фразу восстановления для базы этого пространства");
    Ok(())
}

fn launch(bin: &Path, data: &Path, key: &str, at: Endpoint) -> std::result::Result<Embedded, Fail> {
    let token = new_token()?;
    let log_path = data.join(LOG_FILE);
    let log = OpenOptions::new().create(true).append(true).open(&log_path)?;
    let mut cmd = command(bin, data, key)?;
    cmd.env("SEMA_LISTEN", at.listen()).env("SEMA_DESK_TOKEN", &token)
        .stdout(log.try_clone()?).stderr(log);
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
    #[cfg(target_os = "macos")]
    let vault = {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};
        let (desk, child) = UnixStream::pair()?;
        cmd.stdin(Stdio::from(OwnedFd::from(child))).env("SEMA_VAULT_CHANNEL", "1");
        desk
    };
    let process = SERVERS.spawn(&mut cmd, data.join(PID_FILE))
        .with_context(|| format!("Не запустился {}", bin.display()))?;
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::IntoRawFd;
        unsafe extern "C" { fn sema_vault_watch(fd: std::ffi::c_int); }
        // SAFETY: передаём единственного владельца сокета. Нативный код закрывает его при EOF.
        unsafe { sema_vault_watch(vault.into_raw_fd()) };
    }
    let mut emb = Embedded {
        process: Some(process.clone()),
        profile_lock: None,
        at: at.clone(),
        token: token.clone(),
        note: None,
        version: String::new(),
        fresh_phrase: None,
    };
    let client = Client::new(&at, token);
    let until = Instant::now() + START_LIMIT;
    loop {
        let (status, stopped) = {
            let mut running = process.lock().unwrap();
            (running.status()?, running.stopped())
        };
        if let Some(status) = status {
            return Err(Fail::Exited(anyhow!(
                "Сёма остановился при запуске ({status}).\n{}\nЖурнал: {}",
                log_tail(&log_path), log_path.display()
            )));
        }
        if stopped {
            return Err(Fail::Other(anyhow!("Sema Desk завершает работу")));
        }
        if let Ok(h) = client.health() && h.ok {
            emb.version = h.version;
            return Ok(emb);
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
        // Замок профиля держим до завершения дочернего процесса.
        if let Some(process) = self.process.take() { SERVERS.stop_one(process); }
        self.profile_lock = None;
    }
}

impl Drop for Embedded {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod workspace_launch;

#[cfg(all(test, unix))]
mod spaces_live;

#[cfg(all(test, unix))]
mod environment_tests;
