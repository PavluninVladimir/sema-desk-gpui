//! Ключ шифрования встроенного Сёмы. Он не лежит рядом с базой — иначе
//! шифровать было бы незачем: на macOS и Windows его держит системное
//! хранилище ключей. При первом запуске Sema Desk заводит фразу
//! восстановления в формате сервера и один раз показывает её человеку.
//! SEMA_DESK_KEY в окружении подменяет хранилище — для разработки и
//! проверок, чтобы не трогать настоящую Связку ключей.

use anyhow::Result;

pub struct Key {
    pub value: String,
    /// Ключ заведён только что: человеку надо показать фразу.
    pub fresh: bool,
}

pub fn key() -> Result<Key> {
    if let Ok(v) = std::env::var("SEMA_DESK_KEY") {
        if !v.trim().is_empty() {
            return Ok(Key { value: v, fresh: false });
        }
    }
    platform::get_or_create()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod platform {
    use super::Key;
    use anyhow::{anyhow, Result};

    const SERVICE: &str = "Sema Desk";
    const ACCOUNT: &str = "local";

    pub fn get_or_create() -> Result<Key> {
        #[cfg(target_os = "macos")]
        let _wait = crate::update::KeychainWait::begin();
        let entry = keyring::Entry::new(SERVICE, ACCOUNT)?;
        match entry.get_password() {
            Ok(v) => Ok(Key { value: v, fresh: false }),
            Err(keyring::Error::NoEntry) => {
                let phrase = crate::phrase::new_phrase()?;
                entry
                    .set_password(&phrase)
                    .map_err(|e| anyhow!("не удалось положить ключ Сёмы в хранилище ключей: {e}"))?;
                Ok(Key { value: phrase, fresh: true })
            }
            Err(e) => Err(anyhow!("хранилище ключей не отдало ключ Сёмы: {e}")),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use super::Key;
    use anyhow::{anyhow, Result};

    pub fn get_or_create() -> Result<Key> {
        Err(anyhow!(
            "хранилище ключей этой системы Sema Desk ещё не подключил; задайте ключ переменной SEMA_DESK_KEY"
        ))
    }
}
