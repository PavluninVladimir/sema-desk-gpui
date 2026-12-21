//! Файлы существуют только в пределах открытого редактора. Содержимое
//! фиксируем при выборе, абсолютный путь и его последующие изменения не передаём.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::io::Read as _;
use std::path::PathBuf;

const MAX_BYTES: usize = 20 << 20;
const MAX_FILES: usize = 32;

#[derive(Clone, serde::Serialize)]
pub(crate) struct Attachment {
    pub name: String,
    data: String,
    #[serde(skip)]
    size: usize,
}

fn read_files(
    paths: Vec<PathBuf>,
    mut used: usize,
    count: usize,
) -> anyhow::Result<Vec<Attachment>> {
    anyhow::ensure!(
        paths.len() + count <= MAX_FILES,
        "Добавьте не более 32 файлов"
    );
    let mut files = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow::anyhow!("Проверьте имя файла"))?
            .to_owned();
        anyhow::ensure!(path.is_file(), "Выберите обычный файл");
        let file = std::fs::File::open(&path)?;
        let mut bytes = Vec::new();
        file.take((MAX_BYTES - used + 1) as u64)
            .read_to_end(&mut bytes)?;
        used += bytes.len();
        anyhow::ensure!(
            used <= MAX_BYTES,
            "Вложения больше 20 МиБ. Выберите файлы меньшего размера"
        );
        files.push(Attachment {
            name,
            data: STANDARD.encode(&bytes),
            size: bytes.len(),
        });
    }
    Ok(files)
}

impl Desk {
    pub(super) fn choose_files(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Прикрепить".into()),
        });
        let generation = self.request_generation;
        let size = self.attachments.iter().map(|f| f.size).sum();
        let count = self.attachments.len();
        cx.spawn(async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) => {
                    cx.background_executor()
                        .spawn(async move { read_files(paths, size, count) })
                        .await
                }
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => Err(err),
            };
            let _ = this.update(cx, |this, cx| {
                if this.request_generation != generation {
                    return;
                }
                match result {
                    Ok(files) => {
                        this.attachments.extend(files);
                        this.error = None;
                    }
                    Err(err) => this.error = Some(format!("Не удалось прикрепить файл. {err}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn attachment_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut area = v_flex().gap(px(4.)).items_start();
        if self.letter.is_none() {
            area = area.child(
                Button::new("pick-mail-files")
                    .small()
                    .label("Прикрепить файлы…")
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_files(cx))),
            );
        }
        for (i, file) in self.attachments.iter().enumerate() {
            area = area.child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(text(&file.name, 13., pal::TEXT).min_w(px(0.)).truncate())
                    .child(
                        Button::new(eid(format!("remove-file-{i}")))
                            .small()
                            .ghost()
                            .label("Убрать")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if i < this.attachments.len() {
                                    this.attachments.remove(i);
                                    cx.notify()
                                }
                            })),
                    ),
            );
        }
        area.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_BYTES, MAX_FILES, PathBuf, STANDARD, read_files};
    use base64::Engine as _;
    #[test]
    fn only_file_name_and_original_bytes_leave_the_picker() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let files = read_files(vec![path.clone()], 0, 0).unwrap();
        let wire = serde_json::to_value(&files).unwrap();
        assert_eq!(wire[0]["name"], "Cargo.toml");
        assert_eq!(wire[0].as_object().unwrap().len(), 2);
        assert_eq!(
            STANDARD.decode(&files[0].data).unwrap(),
            std::fs::read(&path).unwrap()
        );
        assert!(read_files(vec![path.clone()], MAX_BYTES, 0).is_err());
        assert!(read_files(vec![path], 0, MAX_FILES).is_err());
    }
}
