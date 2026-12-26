//! Обновление Sema Desk из выпусков GitHub — тем же порядком, что у агента
//! (`internal/update` в sema-agent): номер 1.0.N, к выпуску приложены архив
//! приложения и SHA256SUMS. Встроенный Сёма лежит внутри приложения, поэтому
//! обновляется вместе с ним: строка версий «Desk · Server» меняется разом.
//!
//! Порядок установки на macOS: архив скачивается рядом с приложением (тот
//! же диск — замена одним переименованием), сумма сверяется с SHA256SUMS,
//! подпись — `codesign --verify`, новый бинарник обязан ответить номером
//! на `--version`. Прежнее приложение откладывается, а сторож (короткий
//! sh-процесс, переживающий выход) запускает новое и ждёт отметки «Сёма
//! поднялся». Без ответа за две минуты вне ожидания связки ключей новое уходит
//! в сторону, прежнее возвращается на место и запускается.
//!
//! Ставит сам, если в меню «Сёма» стоит галочка «Обновлять автоматически»
//! (так по умолчанию; как «Обновлять: сам» у агента), иначе — человек
//! кнопкой. Сам ставит только когда окно Сёмы не в фокусе, а новое
//! приложение после такого обновления поднимается в фоне: перезапуск не
//! должен случиться у человека под руками. SEMA_DESK_AUTO_UPDATE=1|0
//! сильнее меню (для разработки и проверок).

use anyhow::{anyhow, bail, Context as _, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Номер этой сборки: его ставит `scripts/bundle-mac.sh` из `version.sh`;
/// сборка разработчика — номер из Cargo.toml с пометкой -dev.
pub const VERSION: &str = match option_env!("SEMA_DESK_VERSION") {
    Some(v) => v,
    None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
};

/// Откуда брать выпуски. Имя репозитория задаёт сборка (SEMA_DESK_REPO),
/// по умолчанию — рабочее имя проекта.
pub const REPO: &str = match option_env!("SEMA_DESK_REPO") {
    Some(v) => v,
    None => "PavluninVladimir/sema-desk-gpui",
};

/// Имя архива приложения в выпуске. Не `sema-desk.zip`: так называется
/// выпуск значка у часов, который ставит агент.
pub fn asset_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "SemaDesk-macos.zip"
    } else if cfg!(target_os = "windows") {
        "SemaDesk-windows-x64.zip"
    } else {
        "SemaDesk-linux-x64.tar.gz"
    }
}

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub page: String,
    archive: Option<String>,
    sums: Option<String>,
}

impl Release {
    /// Можно ли поставить этот выпуск самому, без браузера.
    pub fn installable(&self) -> bool {
        cfg!(target_os = "macos")
            && self.archive.is_some()
            && self.sums.is_some()
            && current_bundle().is_ok_and(|b| !is_translocated(&b))
    }
}

/// Приложение, скачанное браузером и открытое на месте («Загрузки», образ
/// диска), macOS запускает из временной копии только для чтения
/// (App Translocation): рядом с ней не скачать новое, на её место не
/// поставить. Перенос в «Программы» Finder'ом снимает это.
pub fn translocated() -> bool {
    current_bundle().is_ok_and(|b| is_translocated(&b))
}

/// Что сказать человеку про запуск из временной копии.
pub const MOVE_TO_APPLICATIONS: &str =
    "Sema Desk открыт на месте из «Загрузок», и macOS запустил его из копии только для чтения — \
     перенесите SemaDesk.app в «Программы» и откройте оттуда, тогда обновления будут ставиться сами";

fn is_translocated(bundle: &Path) -> bool {
    bundle.components().any(|c| c.as_os_str() == "AppTranslocation")
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(45)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Адрес описания последнего выпуска. SEMA_DESK_UPDATE_URL подменяет его —
/// для проверки установки на своём сервере, без GitHub.
fn feed() -> String {
    std::env::var("SEMA_DESK_UPDATE_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

fn numbers(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

/// Выпуск новее этой сборки? Сборка разработчика с тем же номером новее
/// выпуска не считается — иначе она просила бы обновиться сама на себя.
pub fn newer(release: &str, current: &str) -> bool {
    numbers(release) > numbers(current)
}

/// Спросить GitHub о последнем выпуске. Нет выпусков — не ошибка.
pub fn check() -> Result<Option<Release>> {
    let mut resp = agent()
        .get(&feed())
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("SemaDesk/{VERSION}"))
        .call()
        .context("GitHub не ответил")?;
    match resp.status().as_u16() {
        404 => return Ok(None),
        s if !(200..300).contains(&s) => bail!("GitHub ответил {s}"),
        _ => {}
    }
    let r: GhRelease = resp.body_mut().read_json()?;
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let version = r.tag_name.trim_start_matches('v').to_string();
    if !newer(&version, VERSION) {
        return Ok(None);
    }
    let find = |name: &str| r.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
    Ok(Some(Release {
        version,
        page: release_page(&r.html_url, &r.tag_name),
        archive: find(asset_name()),
        sums: find("SHA256SUMS"),
    }))
}

fn release_page(url: &str, tag: &str) -> String {
    if url.starts_with("https://") {
        url.to_owned()
    } else {
        format!("https://github.com/{REPO}/releases/tag/{tag}")
    }
}

/// Где лежит запущенное приложение: …/SemaDesk.app/Contents/MacOS/sema-desk.
fn current_bundle() -> Result<PathBuf> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let bundle = exe
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or_else(|| anyhow!("эта сборка запущена не из SemaDesk.app — обновление ставится только в собранное приложение"))?;
    Ok(bundle.to_path_buf())
}

/// Отметки обновления лежат рядом с каталогом данных встроенного Сёмы
/// (…/SemaDesk), а при SEMA_DESK_DATA — рядом с ним: проверка на
/// своём каталоге не трогает настоящий.
fn state_dir() -> Result<PathBuf> {
    let d = crate::spaces::Home::locate()?.root().to_owned();
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Progress {
    #[default]
    Preparing,
    Download { received: u64, total: Option<u64> },
    Verifying,
    Unpacking,
    CheckingApp,
}

impl Progress {
    pub fn volume(self) -> Option<String> {
        let Self::Download { received, total } = self else { return None };
        let mib = |n: u64| format!("{:.1}", n as f64 / 1_048_576.).replace('.', ",");
        let done = mib(received);
        Some(match total.filter(|&n| n > 0 && received <= n) {
            Some(size) => format!("Загружено {done} из {} МиБ", mib(size)),
            None => format!("Загружено {done} МиБ"),
        })
    }

    pub fn display(self) -> (String, Option<f32>) {
        match self {
            Self::Preparing => ("Подготовка загрузки…".into(), None),
            Self::Download { received, total: Some(size) } if size > 0 && received <= size => {
                let percent = u128::from(received) * 100 / u128::from(size);
                (format!("Загрузка… {percent}%"), Some(received as f32 / size as f32))
            }
            Self::Download { .. } => (self.volume().unwrap_or_default(), None),
            Self::Verifying => ("Проверка целостности архива…".into(), Some(1.)),
            Self::Unpacking => ("Распаковка обновления…".into(), Some(1.)),
            Self::CheckingApp => ("Проверка подписи и версии…".into(), Some(1.)),
        }
    }
}

mod transfer;
use transfer::download;
pub use transfer::InterruptedDownload;

fn sha256(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn run(cmd: &mut Command, what: &str) -> Result<String> {
    let out = cmd.output().with_context(|| format!("{what}: не запустилось"))?;
    if !out.status.success() {
        bail!("{what}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Готовое к установке приложение: скачано, сумма и подпись сошлись,
/// бинарник назвал свой номер.
pub struct Staged {
    new_app: PathBuf,
    bundle: PathBuf,
    stage: PathBuf,
    pub version: String,
}

/// Скачать и проверить выпуск. Ничего не меняет на месте: работающее
/// приложение остаётся как было, пока не вызван `install_and_restart`.
pub fn stage(r: &Release, mut report: impl FnMut(Progress)) -> Result<Staged> {
    if !cfg!(target_os = "macos") {
        bail!("на этой системе Sema Desk пока обновляется вручную — со страницы выпуска");
    }
    let (Some(archive), Some(sums)) = (&r.archive, &r.sums) else {
        bail!("в выпуске {} нет {} или SHA256SUMS", r.version, asset_name());
    };
    let bundle = current_bundle()?;
    if is_translocated(&bundle) {
        bail!("{MOVE_TO_APPLICATIONS}");
    }
    let parent = bundle.parent().ok_or_else(|| anyhow!("у приложения нет папки"))?;
    let stage = parent.join(".SemaDesk-update");
    if stage.exists() {
        std::fs::remove_dir_all(&stage).with_context(|| format!("не убрал прошлую попытку {}", stage.display()))?;
    }
    std::fs::create_dir_all(&stage).with_context(|| {
        format!("в папку {} нельзя писать — переложите SemaDesk.app туда, где можно, или обновите вручную", parent.display())
    })?;
    let zip = stage.join(asset_name());
    let sums_file = stage.join("SHA256SUMS");
    download(sums, &sums_file, |_| {})?;
    download(archive, &zip, &mut report)?;
    report(Progress::Verifying);
    let want = std::fs::read_to_string(&sums_file)?
        .lines()
        .find_map(|l| {
            let mut it = l.split_whitespace();
            let sum = it.next()?;
            let name = it.next()?.trim_start_matches('*');
            (name == asset_name()).then(|| sum.to_lowercase())
        })
        .ok_or_else(|| anyhow!("в SHA256SUMS нет строки для {}", asset_name()))?;
    let got = sha256(&zip)?;
    if got != want {
        bail!("сумма архива не сошлась с SHA256SUMS — архив испорчен или подменён, ставить не буду");
    }
    report(Progress::Unpacking);
    let unpacked = stage.join("unpacked");
    run(Command::new("ditto").arg("-x").arg("-k").arg(&zip).arg(&unpacked), "распаковка")?;
    let new_app = unpacked.join("SemaDesk.app");
    if !new_app.is_dir() {
        bail!("в архиве нет SemaDesk.app");
    }
    report(Progress::CheckingApp);
    // Сверяем издателя до первого запуска, даже до запроса --version.
    let requirement = include_str!("../macos.requirement").trim();
    run(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(format!("-R={requirement}"))
            .arg(&new_app),
        "проверка подписи издателя Sema Desk",
    )?;
    let said = run(Command::new(new_app.join("Contents/MacOS/sema-desk")).arg("--version"), "проверка нового приложения")?;
    if said != r.version {
        bail!("новое приложение называет себя {said}, а выпуск — {}", r.version);
    }
    Ok(Staged { new_app, bundle, stage, version: r.version.clone() })
}

/// Поставить на место и передать сторожу перезапуск. После этого
/// приложение должно выйти (`cx.quit()`): сторож ждёт его выхода.
/// `quiet` — обновление поставлено без кнопки: новое приложение поднимется в
/// фоне и само скажет, что обновилось.
pub fn install_and_restart(s: &Staged, quiet: bool) -> Result<()> {
    let prev = s.stage.join("SemaDesk.prev.app");
    let state = state_dir()?;
    let ok = state.join("update-ok");
    let _ = std::fs::remove_file(&ok);
    let _ = std::fs::remove_file(state.join("update-keychain"));
    std::fs::rename(&s.bundle, &prev).context("не смог отложить прежнее приложение")?;
    if let Err(e) = std::fs::rename(&s.new_app, &s.bundle) {
        let _ = std::fs::rename(&prev, &s.bundle);
        return Err(e).context("не смог поставить новое приложение");
    }
    std::fs::write(state.join("update-pending"), &s.version)?;
    if quiet {
        std::fs::write(state.join("update-quiet"), &s.version)?;
    }
    // Сторож — scripts/update-watch.sh (вшит в приложение). Значения идут
    // ему аргументами, а не вклеиваются в текст: путь с кавычкой или
    // пробелом не станет командой.
    const WATCH: &str = include_str!("../scripts/update-watch.sh");
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(WATCH)
        .arg("sema-desk-update")
        .arg(std::process::id().to_string())
        .arg(&s.bundle)
        .arg(&prev)
        .arg(&ok)
        .arg(&s.stage)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn().context("сторож обновления не запустился")?;
    Ok(())
}

/// Ключ выбора в `desk.json`.
const AUTO_KEY: &str = "auto_update";

/// Выбор из `desk.json`, прочитанный один раз: окно спрашивает его при
/// каждой перерисовке. 0 — ещё не читали, 1 — да, 2 — нет.
static AUTO_CHOICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Ставить ли найденный выпуск без кнопки: переменная, потом выбор в меню,
/// потом умолчание — да.
pub fn auto() -> bool {
    use std::sync::atomic::Ordering;
    let file = match AUTO_CHOICE.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => {
            let v = auto_from(None, crate::spaces::Home::locate().ok().and_then(|home| {
                crate::link::read_flag(home.root(), AUTO_KEY)
                    .filter(|_| !home.single())
                    .or_else(|| crate::link::read_flag(&home.data(crate::spaces::LOCAL), AUTO_KEY))
            }));
            AUTO_CHOICE.store(if v { 1 } else { 2 }, Ordering::Relaxed);
            Some(v)
        }
    };
    auto_from(auto_forced(), file)
}

fn auto_from(forced: Option<bool>, file: Option<bool>) -> bool {
    forced.or(file).unwrap_or(true)
}

/// SEMA_DESK_AUTO_UPDATE=1|0 — выбор задан переменной, и меню его не
/// переключает.
pub fn auto_forced() -> Option<bool> {
    match std::env::var("SEMA_DESK_AUTO_UPDATE").ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Запомнить выбор «Обновлять автоматически».
pub fn set_auto(on: bool) -> Result<()> {
    let home = crate::spaces::Home::locate()?;
    let path = if home.single() { home.data(crate::spaces::LOCAL) } else { home.root().to_owned() };
    crate::link::save_value(&path, AUTO_KEY, serde_json::Value::Bool(on))?;
    AUTO_CHOICE.store(if on { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Это приложение запустил сторож после обновления, поставленного без
/// кнопки: не выходить на передний план. Отметка снимается при чтении и
/// действует только для той версии, на которую обновлялись: прежнюю,
/// которую сторож вернул, человек должен увидеть.
pub fn take_quiet_start() -> bool {
    let Ok(state) = state_dir() else { return false };
    let path = state.join("update-quiet");
    let said = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    said.trim() == VERSION
}

/// Итог первой успешной загрузки приложения после установки.
#[derive(Debug, PartialEq, Eq)]
pub enum StartOutcome {
    Installed,
    RolledBack(String),
}

pub fn mark_started() -> Option<StartOutcome> {
    record_start(&state_dir().ok()?, VERSION)
}

fn record_start(state: &Path, current: &str) -> Option<StartOutcome> {
    let pending = state.join("update-pending");
    let want = std::fs::read_to_string(&pending).ok()?;
    let want = want.trim();
    let failed = state.join("update-failed");
    if want == current {
        std::fs::write(state.join("update-ok"), current).ok()?;
        let _ = std::fs::remove_file(failed);
    } else if newer(want, current) {
        let _ = std::fs::write(failed, want);
    }
    let _ = std::fs::remove_file(pending);
    if want == current {
        Some(StartOutcome::Installed)
    } else {
        newer(want, current).then(|| StartOutcome::RolledBack(want.to_owned()))
    }
}

pub fn last_rollback() -> Option<String> {
    let failed = std::fs::read_to_string(state_dir().ok()?.join("update-failed")).ok()?;
    newer(failed.trim(), VERSION).then(|| failed.trim().to_owned())
}

/// Пока система решает вопрос доступа, в отметке только PID этой копии.
/// Снятие отметки не заменяет проверку готовности сервера.
#[cfg(target_os = "macos")]
pub struct KeychainWait(PathBuf);

#[cfg(target_os = "macos")]
impl KeychainWait {
    pub fn begin() -> Option<Self> {
        let state = state_dir().ok()?;
        if std::fs::read_to_string(state.join("update-pending")).ok()?.trim() != VERSION {
            return None;
        }
        let marker = state.join("update-keychain");
        std::fs::write(&marker, std::process::id().to_string()).ok()?;
        Some(Self(marker))
    }
}

#[cfg(target_os = "macos")]
impl Drop for KeychainWait {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_is_reported_once_and_remembered_until_success() {
        let dir = std::env::temp_dir().join(format!("sema-desk-rollback-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let pending = dir.join("update-pending");
        std::fs::write(&pending,"1.0.14").unwrap();
        assert_eq!(record_start(&dir, "1.0.13"), Some(super::StartOutcome::RolledBack("1.0.14".into())));
        assert_eq!(record_start(&dir,"1.0.13"),None);
        assert!(dir.join("update-failed").is_file() && !dir.join("update-ok").exists());
        std::fs::write(&pending,"1.0.15").unwrap();
        assert_eq!(record_start(&dir, "1.0.15"), Some(super::StartOutcome::Installed));
        assert_eq!(record_start(&dir, "1.0.15"), None);
        assert!(dir.join("update-ok").is_file() && !dir.join("update-failed").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn newer_compares_numbers_not_text() {
        assert!(newer("1.0.10", "1.0.9"));
        assert!(newer("v1.1.0", "1.0.99"));
        assert!(!newer("1.0.9", "1.0.9"));
        assert!(!newer("1.0.9", "1.0.9-dev"));
        assert!(newer("1.0.10", "1.0.9-dev"));
        assert!(!newer("1.0.8", "1.0.9"));
    }

    #[test]
    fn archive_is_not_the_menubar_release() {
        assert_ne!(asset_name(), "sema-desk.zip");
    }

    #[test]
    fn auto_update_is_on_unless_turned_off() {
        assert!(auto_from(None, None), "по умолчанию — само");
        assert!(!auto_from(None, Some(false)));
        assert!(auto_from(Some(true), Some(false)), "переменная сильнее меню");
        assert!(!auto_from(Some(false), None));
    }

    #[test]
    fn translocated_copy_is_recognized() {
        assert!(is_translocated(Path::new(
            "/private/var/folders/q7/x/T/AppTranslocation/E504C339/d/SemaDesk.app"
        )));
        assert!(!is_translocated(Path::new("/Applications/SemaDesk.app")));
        assert!(!is_translocated(Path::new("/Users/me/Downloads/SemaDesk.app")));
    }
}

#[cfg(test)]
mod download_tests {
    use super::{Progress, transfer::copy_archive};

    #[test]
    fn bytes_are_reported_only_after_writing() {
        let data = vec![1u8; 131072];
        let mut saved = Vec::new();
        let mut progress = Vec::new();
        copy_archive(&data[..], &mut saved, 0, Some(131072), 150000, |p| progress.push(p.display().1)).unwrap();
        assert_eq!(saved, data);
        assert_eq!(progress, [Some(0.), Some(0.5), Some(1.)]);
        assert!(copy_archive(&data[..], std::io::sink(), 0, Some(131073), 150000, |_| {}).is_err());
    }

    #[test]
    fn download_status_and_release_link_match_the_installation() {
        let p = Progress::Download { received: 7 * 1_048_576, total: Some(25 * 1_048_576) };
        assert_eq!(p.display(), ("Загрузка… 28%".into(), Some(0.28)));
        assert_eq!(p.volume().as_deref(), Some("Загружено 7,0 из 25,0 МиБ"));
        let page = "https://github.com/example/desk/releases/tag/v1.0.25";
        assert_eq!(super::release_page(page, "v1.0.25"), page);
        assert!(super::release_page("", "v1.0.25").ends_with("/releases/tag/v1.0.25"));
        assert!(super::release_page("file:///bad", "v2").starts_with("https://github.com/"));
    }

    #[test]
    fn missing_length_does_not_invent_a_percentage() {
        for total in [None, Some(0), Some(1)] {
            let (label, fraction) = Progress::Download { received: 200, total }.display();
            assert_eq!(label, "Загружено 0,0 МиБ");
            assert_eq!(fraction, None);
        }
    }
}
