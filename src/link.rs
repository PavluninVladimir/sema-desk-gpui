//! Как приложение говорит со встроенным Сёмой: через файл-сокет в каталоге
//! данных или через порт на петле (127.0.0.1). К файлу-сокету с правами 0600
//! доходит только владелец, а порт на петле открыт любой программе этой
//! машины, поэтому на macOS и Linux по умолчанию — сокет. На Windows — порт.
//!
//! Выбор — в меню «Сёма» и в `<данные>/desk.json` (там же и другие выборы
//! меню, например «Обновлять автоматически»); переменная
//! SEMA_DESK_LINK=socket|port сильнее файла (для разработки и проверок).
//! Браузеру, которому нужен Сёма (вход в Google, вложения, записи
//! разговоров), сервер открывает временный порт сам (`/api/desk/door`).

use anyhow::{Context as _, Result};
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "desk.json";
const SOCKET: &str = "sema.sock";
/// Предел длины пути сокета: на macOS в адресе 104 байта, на Linux 108.
const SOCKET_PATH_MAX: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Socket,
    Port,
}

impl Link {
    pub fn word(self) -> &'static str {
        match self {
            Link::Socket => "socket",
            Link::Port => "port",
        }
    }

    fn parse(s: &str) -> Option<Link> {
        match s.trim() {
            "socket" => Some(Link::Socket),
            "port" => Some(Link::Port),
            _ => None,
        }
    }

    fn default_for_os() -> Link {
        if cfg!(unix) { Link::Socket } else { Link::Port }
    }
}

/// Куда встроенный Сёма слушает в этом запуске.
#[derive(Clone, Debug)]
pub enum Endpoint {
    Port(u16),
    #[cfg(unix)]
    Socket(PathBuf),
}

impl Endpoint {
    /// Значение SEMA_LISTEN для сервера.
    pub fn listen(&self) -> String {
        match self {
            Endpoint::Port(p) => format!("127.0.0.1:{p}"),
            #[cfg(unix)]
            Endpoint::Socket(p) => format!("unix:{}", p.display()),
        }
    }

    pub fn link(&self) -> Link {
        match self {
            Endpoint::Port(_) => Link::Port,
            #[cfg(unix)]
            Endpoint::Socket(_) => Link::Socket,
        }
    }
}

/// Выбранная связь: переменная, потом файл, потом умолчание системы.
pub fn chosen(data: &Path) -> Link {
    if let Some(l) = std::env::var("SEMA_DESK_LINK").ok().and_then(|v| Link::parse(&v)) {
        return l;
    }
    read(data).unwrap_or_else(Link::default_for_os)
}

/// Связь задана переменной — меню её не переключает.
pub fn forced() -> bool {
    std::env::var("SEMA_DESK_LINK").ok().and_then(|v| Link::parse(&v)).is_some()
}

fn read(data: &Path) -> Option<Link> {
    let text = fs::read_to_string(data.join(FILE)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Link::parse(v.get("link")?.as_str()?)
}

/// Запомнить выбор. Прочие ключи файла остаются как были.
pub fn save(data: &Path, link: Link) -> Result<()> {
    save_value(data, "link", serde_json::Value::String(link.word().into()))
}

/// Да/нет из `desk.json`; ключа нет или файл не читается — None.
pub fn read_flag(data: &Path, key: &str) -> Option<bool> {
    read_value(data, key)?.as_bool()
}

pub fn read_value(data: &Path, key: &str) -> Option<serde_json::Value> {
    let text = fs::read_to_string(data.join(FILE)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get(key).cloned()
}

/// Записать один ключ `desk.json`, не трогая остальные.
pub fn save_value(data: &Path, key: &str, value: serde_json::Value) -> Result<()> {
    fs::create_dir_all(data).with_context(|| format!("каталог данных {}", data.display()))?;
    let path = data.join(FILE);
    let mut v: serde_json::Value = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|v: &serde_json::Value| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    v[key] = value;
    let tmp = data.join(format!("{FILE}.tmp"));
    fs::write(&tmp, serde_json::to_vec_pretty(&v)?)?;
    fs::rename(&tmp, &path).with_context(|| format!("не записался {}", path.display()))?;
    Ok(())
}

/// Путь сокета в каталоге данных; None — путь длиннее, чем допускает
/// система, и тогда связь идёт по порту.
pub fn socket_path(data: &Path) -> Option<PathBuf> {
    let p = data.join(SOCKET);
    (p.as_os_str().len() <= SOCKET_PATH_MAX).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_keeps_other_keys_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("sema-desk-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), r#"{"other": 1}"#).unwrap();
        save(&dir, Link::Port).unwrap();
        assert_eq!(read(&dir), Some(Link::Port));
        save(&dir, Link::Socket).unwrap();
        assert_eq!(read(&dir), Some(Link::Socket));
        save_value(&dir, "auto_update", serde_json::Value::Bool(false)).unwrap();
        assert_eq!(read_flag(&dir, "auto_update"), Some(false));
        assert_eq!(read(&dir), Some(Link::Socket), "выбор связи не стёрт");
        assert_eq!(read_flag(&dir, "nothing"), None);
        let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(v["other"], 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_socket_path_falls_back() {
        assert!(socket_path(Path::new("/tmp/x")).is_some());
        let long = PathBuf::from(format!("/tmp/{}", "d".repeat(120)));
        assert!(socket_path(&long).is_none());
    }
}
