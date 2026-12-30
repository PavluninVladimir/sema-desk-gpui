//! draw.io edits a private working copy. Only an explicit Apply reads the file;
//! leaving the editor without deciding must not discard unsaved work.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::io::Read;

const FILE_LIMIT: usize = 128 * 1024;
const EXPANDED_LIMIT: usize = 1024 * 1024;
const INVALID: &str = "Некорректная схема draw.io. Проверьте файл и сохраните ещё раз.";
const TOO_BIG: &str = "Схема превышает лимит страницы Вики (128 КиБ).";

fn parse(xml: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 25_000,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID.to_owned())
}

fn inflate(payload: &str, budget: usize) -> Result<String, String> {
    let bytes = STANDARD.decode(payload.trim()).map_err(|_| INVALID)?;
    let mut data = Vec::new();
    flate2::read::DeflateDecoder::new(bytes.as_slice())
        .take(budget as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() > budget {
        return Err("Распакованная схема draw.io слишком велика.".into());
    }
    // draw.io applies encodeURIComponent before raw DEFLATE. '+' is literal.
    let mut decoded = Vec::with_capacity(data.len());
    let mut bytes = data.into_iter();
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let mut hex = || (bytes.next()? as char).to_digit(16).map(|d| d as u8);
            hex().ok_or(INVALID)? * 16 + hex().ok_or(INVALID)?
        } else {
            b
        });
    }
    String::from_utf8(decoded).map_err(|_| INVALID.into())
}

fn model(node: roxmltree::Node<'_, '_>) -> bool {
    node.has_tag_name("mxGraphModel") && node.children().any(|n| n.has_tag_name("root"))
}

// Preserve every page in the saved source. A preview must not merge unrelated
// pages: draw.io reuses cell IDs across them.
fn validate(raw: &str, preview: bool) -> Result<String, String> {
    if raw.len() > FILE_LIMIT {
        return Err(TOO_BIG.into());
    }
    let doc = parse(raw)?;
    let root = doc.root_element();
    if model(root) {
        return Ok(raw.to_owned());
    }
    if !root.has_tag_name("mxfile") {
        return Err(INVALID.into());
    }
    let mut first = None;
    let mut budget = EXPANDED_LIMIT;
    for page in root.children().filter(|n| n.has_tag_name("diagram")) {
        if preview && first.is_some() {
            return Err("Для просмотра нескольких страниц откройте draw.io.".into());
        }
        let xml = if let Some(child) = page.first_element_child() {
            if !model(child) || child.next_sibling_element().is_some() {
                return Err(INVALID.into());
            }
            raw[child.range()].to_owned()
        } else {
            let xml = inflate(page.text().ok_or(INVALID)?, budget)?;
            if !model(parse(&xml)?.root_element()) {
                return Err(INVALID.into());
            }
            budget -= xml.len();
            xml
        };
        first.get_or_insert(xml);
    }
    first.ok_or_else(|| INVALID.into())
}

pub(super) fn expanded(raw: &str) -> Result<String, String> {
    validate(raw, true)
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::{
        fs::{self, DirBuilder, OpenOptions},
        io::Write,
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        path::{Path, PathBuf},
        process::Command,
    };

    const FILE: &str = "diagram.drawio";
    const UNSAFE: &str = "Рабочая копия draw.io была подменена или недоступна.";

    pub struct DrawApp {
        dir: PathBuf,
        identity: (u64, u64, u32),
    }

    fn identity(path: &Path) -> Result<(u64, u64, u32), String> {
        let m = fs::symlink_metadata(path).map_err(|_| UNSAFE)?;
        if !m.is_dir() || m.mode() & 0o077 != 0 {
            return Err(UNSAFE.into());
        }
        Ok((m.dev(), m.ino(), m.uid()))
    }

    impl DrawApp {
        pub(super) fn create(raw: &str) -> Result<Self, String> {
            validate(raw, false)?;
            let mut nonce = [0; 16];
            getrandom::fill(&mut nonce).map_err(|_| "Нет источника случайных чисел.")?;
            let dir =
                std::env::temp_dir().join(format!("sema-draw-{:032x}", u128::from_le_bytes(nonce)));
            DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|e| format!("Не удалось создать папку draw.io: {e}"))?;
            let draft = Self {
                identity: identity(&dir)?,
                dir,
            };
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(draft.dir.join(FILE))
                .map_err(|e| {
                    let _ = fs::remove_dir(&draft.dir);
                    format!("Не удалось создать копию draw.io: {e}")
                })?;
            if let Err(e) = file.write_all(raw.as_bytes()) {
                draft.cleanup();
                return Err(format!("Не удалось записать копию draw.io: {e}"));
            }
            Ok(draft)
        }

        pub fn read(&self) -> Result<String, String> {
            if identity(&self.dir)? != self.identity {
                return Err(UNSAFE.into());
            }
            // Native saves can atomically replace the file. Reopen it without
            // following symlinks, and reject FIFOs, hard links and devices.
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(self.dir.join(FILE))
                .map_err(|_| UNSAFE)?;
            let meta = file.metadata().map_err(|_| UNSAFE)?;
            if !meta.is_file() || meta.nlink() != 1 || meta.uid() != self.identity.2 {
                return Err(UNSAFE.into());
            }
            let mut raw = String::new();
            file.take(FILE_LIMIT as u64 + 1)
                .read_to_string(&mut raw)
                .map_err(|_| INVALID)?;
            validate(&raw, false)?;
            Ok(raw)
        }

        pub fn cleanup(self) {
            if identity(&self.dir).ok() != Some(self.identity) {
                return;
            }
            // Never recurse: another user-created file may share this folder.
            for name in [FILE, ".$diagram.drawio.bkp", ".$diagram.drawio.dtmp"] {
                let path = self.dir.join(name);
                if fs::symlink_metadata(&path)
                    .is_ok_and(|m| m.is_file() && m.nlink() == 1 && m.uid() == self.identity.2)
                {
                    let _ = fs::remove_file(path);
                }
            }
            let _ = fs::remove_dir(self.dir);
        }

        #[cfg(target_os = "macos")]
        fn launch(&self) -> bool {
            Command::new("/usr/bin/open")
                .args(["-a", "/Applications/draw.io.app"])
                .arg(self.dir.join(FILE))
                .status()
                .is_ok_and(|s| s.success())
        }

        #[cfg(not(target_os = "macos"))]
        fn launch(&self) -> bool {
            let Ok(mut app) = Command::new("drawio").arg(self.dir.join(FILE)).spawn() else {
                return false;
            };
            std::thread::spawn(move || {
                let _ = app.wait();
            });
            true
        }
    }

    pub fn open(raw: &str) -> Result<DrawApp, String> {
        let draft = DrawApp::create(raw)?;
        if !draft.launch() {
            draft.cleanup();
            return Err("Не удалось открыть приложение draw.io. Проверьте установку.".into());
        }
        Ok(draft)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn private_copy_survives_atomic_saves_and_respects_other_files() {
            let xml = "<mxGraphModel><root/></mxGraphModel>";
            let draft = DrawApp::create(xml).unwrap();
            let folder = draft.dir.clone();
            let path = folder.join(FILE);
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
            let other = folder.join("other");
            fs::write(&other, "safe").unwrap();
            let tmp = folder.join("atomic");
            let saved =
                format!("<mxfile><diagram>{xml}</diagram><diagram>{xml}</diagram></mxfile>");
            fs::write(&tmp, &saved).unwrap();
            fs::rename(&tmp, &path).unwrap();
            assert_eq!(draft.read().unwrap(), saved);
            assert!(expanded(&saved).is_err());
            fs::write(&path, "<mxfile>").unwrap();
            assert!(draft.read().is_err());
            fs::write(&path, " ".repeat(FILE_LIMIT + 1)).unwrap();
            assert_eq!(draft.read().unwrap_err(), TOO_BIG);
            draft.cleanup();
            assert!(!path.exists());
            assert_eq!(fs::read_to_string(&other).unwrap(), "safe");
            fs::remove_file(other).unwrap();
            fs::remove_dir(folder).unwrap();
        }

        #[test]
        fn refuses_symlink_substitution() {
            let draft = DrawApp::create("<mxGraphModel><root/></mxGraphModel>").unwrap();
            let folder = draft.dir.clone();
            let path = folder.join(FILE);
            let original = folder.join("original");
            fs::rename(&path, &original).unwrap();
            std::os::unix::fs::symlink(&original, &path).unwrap();
            assert!(draft.read().is_err());
            draft.cleanup();
            assert!(original.exists());
            fs::remove_file(path).unwrap();
            fs::remove_file(original).unwrap();
            fs::remove_dir(folder).unwrap();
        }
    }
}

#[cfg(not(unix))]
mod native {
    pub struct DrawApp;
    const ERROR: &str = "Открытие draw.io доступно на macOS и Linux.";
    pub fn open(_: &str) -> Result<DrawApp, String> {
        Err(ERROR.into())
    }
    impl DrawApp {
        pub fn read(&self) -> Result<String, String> {
            Err(ERROR.into())
        }
        pub fn cleanup(self) {}
    }
}

pub(super) use native::{DrawApp, open};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn packed(data: &str) -> String {
        let mut zip = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        zip.write_all(data.as_bytes()).unwrap();
        format!(
            "<mxfile><diagram>{}</diagram></mxfile>",
            STANDARD.encode(zip.finish().unwrap())
        )
    }

    #[test]
    fn preview_recovers_unicode_and_literal_percent_and_plus() {
        let xml = r#"<mxGraphModel><root label="Я+%"/></mxGraphModel>"#;
        assert_eq!(expanded(xml).unwrap(), xml);
        assert_eq!(
            expanded(&format!("<mxfile><diagram>{xml}</diagram></mxfile>")).unwrap(),
            xml
        );
        assert_eq!(
            expanded(&packed(
                "%3CmxGraphModel%3E%3Croot%20label%3D%22%D0%AF+%25%22%2F%3E%3C%2FmxGraphModel%3E"
            ))
            .unwrap(),
            xml
        );
        assert!(expanded(&packed("%GG")).is_err());
        assert!(expanded(&packed(&"a".repeat(EXPANDED_LIMIT + 1))).is_err());
        assert!(expanded("<mxfile><diagram>not-a-page</diagram></mxfile>").is_err());
    }
}
