//! Ключ хранится в системной связке под идентификатором пространства.

use crate::spaces::{self, Profile};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{fs, io, path::PathBuf};

const SERVICE: &str = "Sema Desk";
const STATE: &str = "desk-key-state";

#[derive(Clone)]
pub enum Store {
    System,
    Test(PathBuf),
    Override,
}

#[derive(Debug)]
pub struct MissingKey;
impl std::fmt::Display for MissingKey {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Хранилище ключей не отдало ключ пространства")
    }
}
impl std::error::Error for MissingKey {}

pub struct Key {
    pub value: String,
    pub fresh: bool,
}

pub fn prepare(profile: &Profile, provision: bool) -> Result<Key> {
    if matches!(profile.keys, Store::Override) {
        let value = std::env::var("SEMA_DESK_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .context(
                "Для SEMA_DESK_DATA задайте SEMA_DESK_KEY или включите тестовое хранилище ключей",
            )?;
        return Ok(Key {
            value,
            fresh: false,
        });
    }
    let state = profile.data.join(STATE);
    let status = match fs::read_to_string(&state) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("Не удалось прочитать состояние ключа"),
    };
    if let Some(value) = profile.keys.get(&profile.id)? {
        if status.is_none() {
            spaces::atomic(&state, b"ready")?;
        }
        return Ok(Key {
            value,
            fresh: status.as_deref() == Some("pending"),
        });
    }
    if (provision || profile.id == spaces::LOCAL)
        && status.as_deref() != Some("ready")
        && !profile.data.join("sema.db").try_exists()?
    {
        let value = crate::phrase::new_phrase()?;
        spaces::atomic(&state, b"pending")?;
        profile.keys.put(&profile.id, &value)?;
        Ok(Key { value, fresh: true })
    } else {
        Err(MissingKey.into())
    }
}

pub fn confirm(profile: &Profile) -> Result<()> {
    spaces::atomic(&profile.data.join(STATE), b"ready")
}

pub fn restore(profile: &Profile, value: &str) -> Result<()> {
    ensure!(
        profile.keys.get(&profile.id)?.is_none(),
        "Ключ уже доступен. Попробуйте снова открыть пространство"
    );
    profile.keys.put(&profile.id, value)?;
    confirm(profile)
}

impl Store {
    fn get(&self, account: &str) -> Result<Option<String>> {
        let value = match self {
            Self::System => platform::get(account),
            Self::Test(dir) => match fs::read_to_string(dir.join(account)) {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e).context("Тестовое хранилище не отдало ключ"),
            },
            Self::Override => bail!("Для отдельного каталога задайте ключ через SEMA_DESK_KEY"),
        }?;
        Ok(value.filter(|v| !v.trim().is_empty()))
    }

    fn put(&self, account: &str, value: &str) -> Result<()> {
        match self {
            Self::System => platform::put(account, value),
            Self::Test(dir) => {
                spaces::private_dir(dir)?;
                spaces::atomic(&dir.join(account), value.as_bytes())
            }
            Self::Override => bail!("Для отдельного каталога задайте ключ через SEMA_DESK_KEY"),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod platform {
    use super::*;

    pub fn get(account: &str) -> Result<Option<String>> {
        #[cfg(target_os = "macos")]
        let _wait = crate::update::KeychainWait::begin();
        let entry = keyring::Entry::new(SERVICE, account)?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(MissingKey.into()),
        }
    }

    pub fn put(account: &str, value: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        let _wait = crate::update::KeychainWait::begin();
        keyring::Entry::new(SERVICE, account)?
            .set_password(value)
            .map_err(|_| anyhow!("Не удалось сохранить ключ Сёмы в системном хранилище"))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    pub fn get(account: &str) -> Result<Option<String>> {
        let output = Command::new("secret-tool")
            .args(["lookup", "service", SERVICE, "account", account])
            .output()
            .context("Для хранилища ключей нужен secret-tool (Secret Service)")?;
        if output.status.success() {
            Ok(Some(
                String::from_utf8(output.stdout)?
                    .trim_end_matches(['\n', '\r'])
                    .into(),
            ))
        } else if output.status.code() == Some(1) && output.stderr.is_empty() {
            Ok(None)
        } else {
            Err(MissingKey.into())
        }
    }

    pub fn put(account: &str, value: &str) -> Result<()> {
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=Sema Desk",
                "service",
                SERVICE,
                "account",
                account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Для хранилища ключей нужен secret-tool (Secret Service)")?;
        let written = child
            .stdin
            .take()
            .context("Хранилище ключей не открыло ввод")?
            .write_all(value.as_bytes());
        let status = child.wait()?;
        written?;
        ensure!(
            status.success(),
            "Не удалось сохранить ключ Сёмы в системном хранилище"
        );
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    use super::*;
    pub fn get(_: &str) -> Result<Option<String>> {
        bail!("Системное хранилище ключей недоступно")
    }
    pub fn put(_: &str, _: &str) -> Result<()> {
        bail!("Системное хранилище ключей недоступно")
    }
}
