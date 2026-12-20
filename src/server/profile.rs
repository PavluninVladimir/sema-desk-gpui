use anyhow::{Context, Result, bail};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

/// Отдельный замок родительского приложения. Замок базы берёт само ядро
/// позднее, когда попытка восстановления старого процесса уже произошла.
pub(super) fn acquire(data: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(data.join("desk-profile.lock"))
        .context("Не удалось открыть файл блокировки профиля")?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!(
            "Этот профиль уже открыт. Перейдите в другое окно Сёмы или закройте его и повторите запуск."
        ),
        Err(TryLockError::Error(e)) => Err(e).context("Не удалось заблокировать профиль Сёмы"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, process::Command};

    #[test]
    fn exclusive_profile() -> Result<()> {
        const PROBE: &str = "SEMA_TEST_PROFILE_LOCK_PROBE";
        if let Some(dir) = env::var_os(PROBE) {
            let error =
                acquire(Path::new(&dir)).expect_err("второй процесс получил занятый профиль");
            assert!(error.to_string().contains("уже открыт"));
            return Ok(());
        }
        let dir = env::temp_dir().join(format!("sema-profile-{}", super::super::new_token()?));
        fs::create_dir(&dir)?;
        let other = dir.join("other");
        fs::create_dir(&other)?;
        let first = acquire(&dir)?;
        let second = acquire(&other)?;
        let status = Command::new(env::current_exe()?)
            .args(["--exact", "server::profile::tests::exclusive_profile"])
            .env(PROBE, &dir)
            .status()?;
        assert!(status.success());
        drop(first);
        let reopened = acquire(&dir)?;
        drop((second, reopened));
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
