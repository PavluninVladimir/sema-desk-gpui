// Снимок открытой страницы не зависит от того, успел ли ответить сервер.
use super::{Context, Desk, WikiPage};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn suggested_name(title: &str) -> String {
    let name = title
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_control() || r#"/\:*?"<>|"#.contains(ch) {
                ' '
            } else {
                ch
            }
        })
        .take(60)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() {
        "Страница.md".to_string()
    } else if name.to_ascii_lowercase().ends_with(".md") {
        name.to_owned()
    } else {
        format!("{name}.md")
    }
}

fn save_copy(path: Option<PathBuf>, body: &str) -> io::Result<Option<PathBuf>> {
    let Some(mut path) = path else {
        return Ok(None);
    };
    if path.extension().is_none() {
        path.set_extension("md");
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    write_new(&path, body)?;
    Ok(Some(path))
}

fn write_new(path: &Path, body: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    if let Err(err) = file
        .write_all(body.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(())
}

impl Desk {
    pub(super) fn export_wiki(&mut self, page: WikiPage, cx: &mut Context<Self>) {
        let body = match super::diagrams::portable_markdown(&page.body) {
            Ok(body) => body.unwrap_or(page.body),
            Err(error) => {
                self.error = Some(format!("Не удалось сохранить копию. {error}"));
                cx.notify();
                return;
            }
        };
        let dir = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&dir, Some(&suggested_name(&page.title)));
        cx.spawn(async move |this,cx| {
            let result = match dialog.await {
                Ok(Ok(None)) => return,
                Ok(Ok(path)) => cx.background_executor().spawn(async move {
                    save_copy(path,&body)
                }).await,
                _ => Err(io::ErrorKind::Other.into()),
            };
            let _ = this.update(cx,|this,cx|{
                match result {
                    Ok(Some(path)) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        this.info = Some(format!("Копия сохранена в файле «{name}»"));
                    }
                    Ok(None) => return,
                    Err(error) => {
                        this.error = Some(match error.kind() {
                            io::ErrorKind::AlreadyExists => "Файл уже существует. Выберите другое имя.",
                            io::ErrorKind::InvalidInput => "Укажите имя файла с расширением .md.",
                            _ => "Не удалось сохранить копию. Проверьте права на запись и свободное место.",
                        }.into());
                    }
                }
                cx.notify()
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{save_copy, suggested_name};
    use std::{fs, io};
    #[test]
    fn title_only_suggests_a_single_safe_file_name() {
        assert_eq!(suggested_name("../План: релиза\n2"), "План релиза 2.md");
        assert_eq!(suggested_name("  .. "), "Страница.md");
        assert_eq!(suggested_name("Итог.MD"), "Итог.MD");
        assert!(suggested_name(&"🌟".repeat(90)).len() <= 255);
    }
    #[test]
    fn cancelled_export_does_not_write() {
        assert_eq!(save_copy(None, "Черновик").unwrap(), None);
    }
    #[test]
    fn copy_preserves_frontmatter_and_refuses_overwrite() {
        let path = std::env::temp_dir().join(format!(
            "sema-wiki-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let body = "---\ntags: [план]\n---\n## План\n\n- [ ] Сверить [[Итог]]\n";
        let copy = save_copy(Some(path.clone()), body).unwrap().unwrap();
        assert_eq!(copy, path.with_extension("md"));
        assert_eq!(
            save_copy(Some(copy.clone()), "Другое").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&copy).unwrap(), body);
        fs::remove_file(copy).unwrap();
    }
}
