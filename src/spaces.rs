//! Список пространств и переход от прежнего каталога local.

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const LOCAL: &str = "local";
const FILE: &str = "spaces.json";
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Color {
    #[default]
    Lilac,
    Cherry,
    Blue,
    Graphite,
}

impl Color {
    pub const ALL: [Self; 4] = [Self::Lilac, Self::Cherry, Self::Blue, Self::Graphite];

    pub fn swatch(self) -> (&'static str, u32) {
        match self {
            Self::Lilac => ("Сиреневый", 0x6D4BB8),
            Self::Cherry => ("Вишнёвый", 0xA8325A),
            Self::Blue => ("Синий", 0x2F6690),
            Self::Graphite => ("Графитовый", 0x4A4F5C),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub color: Color,
}

impl Space {
    fn local() -> Self {
        Self {
            id: LOCAL.into(),
            name: "Основное".into(),
            color: Color::Graphite,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    version: u32,
    pub current: String,
    pub spaces: Vec<Space>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Space>,
}

impl Default for List {
    fn default() -> Self {
        Self {
            version: VERSION,
            current: LOCAL.into(),
            spaces: vec![Space::local()],
            pending: None,
        }
    }
}

impl List {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == VERSION,
            "Неизвестная версия списка пространств: {}",
            self.version
        );
        ensure!(
            self.spaces.first().is_some_and(|s| s.id == LOCAL),
            "В списке нет основного пространства"
        );
        ensure!(
            self.spaces.iter().any(|s| s.id == self.current),
            "Текущего пространства нет в списке"
        );
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for space in self.spaces.iter().chain(self.pending.iter()) {
            let id = space.id.as_str();
            ensure!(
                id == LOCAL
                    || (id.len() == 8
                        && id
                            .bytes()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())),
                "Некорректный идентификатор пространства"
            );
            ensure!(ids.insert(id), "Повторный идентификатор пространства");
            ensure!(
                name(&space.name)? == space.name,
                "Некорректное название пространства"
            );
            ensure!(
                names.insert(space.name.to_lowercase()),
                "Повторное название пространства"
            );
        }
        Ok(())
    }

    fn unique_name(&self, value: &str, except: &str) -> Result<String> {
        let value = name(value)?;
        let folded = value.to_lowercase();
        ensure!(
            self.spaces
                .iter()
                .chain(self.pending.iter())
                .all(|s| s.id == except || s.name.to_lowercase() != folded),
            "Пространство с таким названием уже есть"
        );
        Ok(value)
    }
}

fn name(value: &str) -> Result<String> {
    let value = value.trim();
    ensure!(!value.is_empty(), "Введите название пространства");
    ensure!(
        !value.chars().any(char::is_control),
        "Уберите из названия управляющие знаки"
    );
    Ok(value.into())
}

#[derive(Clone)]
pub struct Home {
    root: PathBuf,
    single: Option<PathBuf>,
    test_keys: bool,
}

impl Home {
    pub fn locate() -> Result<Self> {
        let single = setting("SEMA_DESK_DATA");
        let root_override = setting("SEMA_DESK_ROOT");
        let test_keys = std::env::var_os("SEMA_DESK_TEST_KEYS").is_some_and(|v| v == "1");
        ensure!(
            !test_keys || single.is_some() || root_override.is_some(),
            "Для тестовых ключей задайте SEMA_DESK_ROOT или SEMA_DESK_DATA"
        );
        let root = if let Some(data) = &single {
            data.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_owned()
        } else if let Some(root) = root_override {
            ensure!(
                test_keys,
                "Для SEMA_DESK_ROOT задайте SEMA_DESK_TEST_KEYS=1"
            );
            root
        } else {
            dirs::data_dir()
                .ok_or_else(|| anyhow!("Не нашёл каталог данных пользователя"))?
                .join("SemaDesk")
        };
        let absolute = |path: PathBuf| std::path::absolute(path).map_err(anyhow::Error::from);
        Ok(Self {
            root: absolute(root)?,
            single: single.map(absolute).transpose()?,
            test_keys,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn single(&self) -> bool {
        self.single.is_some()
    }

    pub fn data(&self, id: &str) -> PathBuf {
        self.single.clone().unwrap_or_else(|| self.root.join(id))
    }

    pub fn profile(&self, id: &str) -> Profile {
        Profile {
            id: id.into(),
            data: self.data(id),
            keys: if self.test_keys {
                crate::keystore::Store::Test(
                    self.single
                        .as_ref()
                        .unwrap_or(&self.root)
                        .join(".test-keys"),
                )
            } else if self.single() {
                crate::keystore::Store::Override
            } else {
                crate::keystore::Store::System
            },
        }
    }

    pub fn read(&self) -> Result<List> {
        if self.single() {
            return Ok(List::default());
        }
        let path = self.root.join(FILE);
        ensure!(
            !path.symlink_metadata().is_ok_and(|m| m.is_symlink()),
            "Список пространств {} должен быть обычным файлом",
            path.display()
        );
        match fs::read(&path) {
            Ok(bytes) => {
                let list: List = serde_json::from_slice(&bytes).with_context(|| {
                    format!("Не удалось прочитать список пространств {}", path.display())
                })?;
                list.validate()
                    .with_context(|| format!("Ошибка списка пространств {}", path.display()))?;
                Ok(list)
            }
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && !path.symlink_metadata().is_ok_and(|m| m.is_symlink()) =>
            {
                Ok(List::default())
            }
            Err(e) => Err(e).with_context(|| {
                format!("Не удалось открыть список пространств {}", path.display())
            }),
        }
    }

    pub fn open(&self) -> Result<List> {
        if self.single() {
            return self.read();
        }
        let _lock = self.lock()?;
        let list = self.read()?;
        if !self.root.join(FILE).exists() {
            self.save(&list)?;
        }
        Ok(list)
    }

    pub fn select(&self, id: &str) -> Result<List> {
        if self.single() {
            return self.read();
        }
        self.edit(|list| {
            ensure!(
                list.spaces.iter().any(|s| s.id == id),
                "Пространство не найдено"
            );
            list.current = id.into();
            Ok(())
        })
    }

    pub fn update_space(&self, id: &str, value: &str, color: Color) -> Result<List> {
        self.edit(|list| {
            let value = list.unique_name(value, id)?;
            let space = list
                .spaces
                .iter_mut()
                .find(|s| s.id == id)
                .context("Пространство не найдено")?;
            space.name = value;
            space.color = color;
            Ok(())
        })
    }

    pub fn create(&self, value: &str, color: Color) -> Result<List> {
        self.create_with(value, color, |profile| {
            crate::keystore::prepare(profile, true).map(drop)
        })
    }

    fn create_with(
        &self,
        value: &str,
        color: Color,
        prepare: impl FnOnce(&Profile) -> Result<()>,
    ) -> Result<List> {
        let _lock = self.lock()?;
        let mut list = self.read()?;
        let id = if let Some(p) = &list.pending {
            p.id.clone()
        } else {
            loop {
                let id = random_id()?;
                if !list.spaces.iter().any(|s| s.id == id) && !self.data(&id).exists() {
                    break id;
                }
            }
        };
        let value = list.unique_name(value, &id)?;
        let space = Space {
            id: id.clone(),
            name: value,
            color,
        };
        let profile = self.profile(&id);
        #[cfg(unix)]
        ensure!(
            crate::link::socket_path(&profile.data).is_some()
                || (crate::link::forced()
                    && crate::link::chosen(&profile.data) == crate::link::Link::Port),
            "Путь к каталогу нового пространства длиннее, чем допускает файл-сокет"
        );
        list.pending = Some(space.clone());
        self.save(&list)?;
        private_dir(&profile.data)?;
        prepare(&profile)?;
        list.pending = None;
        list.spaces.push(space);
        list.current = id;
        self.save(&list)?;
        Ok(list)
    }

    fn edit(&self, change: impl FnOnce(&mut List) -> Result<()>) -> Result<List> {
        let _lock = self.lock()?;
        let mut list = self.read()?;
        change(&mut list)?;
        self.save(&list)?;
        Ok(list)
    }

    fn lock(&self) -> Result<File> {
        ensure!(
            !self.single(),
            "Открыто одно пространство из SEMA_DESK_DATA"
        );
        private_dir(&self.root)?;
        let path = self.root.join("spaces.lock");
        let mut options = OpenOptions::new();
        options.write(true).read(true).create(true);
        restrict(&mut options);
        let file = options
            .open(path)
            .context("Не удалось открыть замок списка пространств")?;
        file.try_lock()
            .context("Список пространств занят другим окном Сёмы. Повторите попытку")?;
        Ok(file)
    }

    fn save(&self, list: &List) -> Result<()> {
        list.validate()?;
        atomic(&self.root.join(FILE), &serde_json::to_vec_pretty(list)?)
    }
}

#[derive(Clone)]
pub struct Profile {
    pub id: String,
    pub data: PathBuf,
    pub keys: crate::keystore::Store,
}

fn setting(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn random_id() -> Result<String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("Нет случайных чисел: {e}"))?;
    Ok(format!("{:08x}", u32::from_be_bytes(bytes)))
}

pub fn private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .with_context(|| format!("Не удалось создать каталог {}", path.display()))?;
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Каталог {} должен быть обычной папкой",
        path.display()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn restrict(_options: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        _options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
}

pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", random_id()?));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    restrict(&mut options);
    let mut file = options.open(&tmp)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let committed = written.and_then(|_| fs::rename(&tmp, path));
    if committed.is_err() {
        let _ = fs::remove_file(tmp);
    }
    committed.with_context(|| format!("Не удалось записать {}", path.display()))?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
