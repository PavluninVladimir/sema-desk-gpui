use super::*;
use std::io::Write as _;

fn safe_name(name: &str) -> String {
    let leaf: String = name
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '/' | '\\' | ':' | '\u{202e}' | '\u{202d}'))
        .take(150)
        .collect();
    let leaf = leaf.trim().trim_start_matches('.');
    if leaf.is_empty() {
        "Вложение".to_string()
    } else {
        leaf.to_owned()
    }
}
#[cfg(target_os = "macos")]
fn preview_meeting_file(name: &str, data: &[u8]) -> std::io::Result<()> {
    use std::{fs, os::unix::fs::DirBuilderExt, process::Command, time::SystemTime};
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sema-preview-{}-{now}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let path = dir.join(safe_name(name));
    let preview = (|| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?
            .write_all(data)?;
        let status = Command::new("/usr/bin/qlmanage")
            .arg("-p")
            .arg(&path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other("Quick Look"));
        }
        Ok(())
    })();
    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
    preview
}
impl Desk {
    #[cfg(target_os = "macos")]
    fn preview_meeting_part(&mut self, action: dsl::Action, label: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        self.info = Some("Загружаем файл для просмотра…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { client.mail_part(&action.target) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.info = None;
                cx.notify()
            });
            let ok = if let Ok(bytes) = result {
                cx.background_executor()
                    .spawn(async move { preview_meeting_file(&label, &bytes).is_ok() })
                    .await
            } else {
                false
            };
            if !ok {
                let _ = this.update(cx, |this, cx| {
                    this.error =
                        Some("Не удалось открыть файл встречи. Попробуйте сохранить его.".into());
                    cx.notify()
                });
            }
        })
        .detach();
    }

    pub(super) fn save_mail_part(&mut self, action: dsl::Action, label: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        let prompt = cx.prompt_for_new_path(&dir, Some(&safe_name(&label)));
        cx.spawn(async move|this,cx|{
 let Ok(Ok(Some(path)))=prompt.await else{return};
 let _=this.update(cx,|this,cx|{this.info=Some("Загружаю вложение…".into());cx.notify()});
 let result=cx.background_executor().spawn(async move{
 let data=match action.action.as_str(){
 "$open"=>client.mail_part(&action.target)?,
 "$file" if !action.target.is_empty()&&action.target.bytes().all(|b|b.is_ascii_digit())=>client.file(&action.target)?.0,
 _=>anyhow::bail!("Вложение недоступно")
 };
 let mut output=std::fs::OpenOptions::new().create_new(true).write(true).open(&path)?;
 if let Err(e)=output.write_all(&data).and_then(|_|output.sync_all()){drop(output);let _=std::fs::remove_file(&path);return Err(e.into())}
 anyhow::Ok(())
 }).await;
 let _=this.update(cx,|this,cx|{
 this.info=None;
 match result{Ok(())=>this.info=Some("Вложение сохранено".into()),Err(_)=>this.error=Some("Не удалось сохранить вложение. Обновите данные и выберите свободное имя файла.".into())}
 cx.notify()
 });
 }).detach();
    }
    pub(super) fn mail_parts(&self, cpt: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let key = cpt.id.clone();
        let open = cpt.expanded != self.more.contains(&key);
        let mut col = v_flex()
            .w_full()
            .min_w(px(0.))
            .border_t_1()
            .border_color(c(pal::SUBTLE))
            .pt(px(3.));
        col = col.child(
            h_flex()
                .items_center()
                .gap(px(7.))
                .id(eid(key.clone()))
                .cursor_pointer()
                .py(px(6.))
                .hover(|d| d.bg(c(pal::SUBTLE)))
                .child(
                    Icon::default()
                        .path(if open {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        })
                        .size(px(14.)),
                )
                .child(text(&cpt.title, 13., pal::MUTED).font_weight(FontWeight::SEMIBOLD))
                .child(text(&cpt.children.len().to_string(), 12., pal::MUTED))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.more.remove(&key) {
                        this.more.insert(key.clone());
                    }
                    cx.notify()
                })),
        );
        if open {
            let mut files = h_flex().flex_wrap().gap(px(6.)).min_w(px(0.)).py(px(4.));
            for (i, row) in cpt.children.iter().enumerate() {
                let Some(a) = row.actions.first().cloned() else {
                    continue;
                };
                let name = row.subtitle.clone();
                #[cfg(target_os = "macos")]
                if a.target.starts_with("/api/meeting-file/") {
                    let (preview, preview_name) = (a.clone(), name.clone());
                    let row = h_flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w(px(0.))
                        .w_full()
                        .py(px(4.))
                        .child(Icon::default().path("icons/paperclip.svg").size(px(15.)))
                        .child(
                            text(&name, 13., pal::TEXT)
                                .flex_1()
                                .min_w(px(0.))
                                .truncate(),
                        )
                        .child(text(&row.caption, 12., pal::MUTED))
                        .child(
                            Button::new(eid(format!("preview-{i}")))
                                .outline()
                                .small()
                                .label("Открыть")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.preview_meeting_part(
                                        preview.clone(),
                                        preview_name.clone(),
                                        cx,
                                    )
                                })),
                        )
                        .child(
                            Button::new(eid(format!("download-{i}")))
                                .outline()
                                .small()
                                .label("Сохранить…")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_mail_part(a.clone(), name.clone(), cx)
                                })),
                        );
                    files = files.child(row);
                    continue;
                }
                let tip = format!("Сохранить {} {}", name, row.caption);
                let label = format!("Сохранить {}", name);
                let (row_action, row_name) = (a.clone(), name.clone());
                files = files.child(
                    h_flex()
                        .id(eid(format!("{}-{i}", cpt.id)))
                        .w_full()
                        .cursor_pointer()
                        .hover(|el| el.bg(c(pal::ACCENT_BG)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_mail_part(row_action.clone(), row_name.clone(), cx)
                        }))
                        .min_w_0()
                        .items_center()
                        .gap(px(12.))
                        .py(px(8.))
                        .border_b_1()
                        .border_color(c(pal::SUBTLE))
                        .child(super::project_library::mark(&name))
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .gap(px(3.))
                                .child(text(&name, 14., pal::TEXT).font_weight(FontWeight::MEDIUM).truncate())
                                .when(!row.caption.is_empty(), |el| {
                                    el.child(text(&row.caption, 12., pal::MUTED).truncate())
                                }),
                        )
                        .child(
                            Button::new(eid(format!("{}-save-{i}", cpt.id)))
                                .ghost()
                                .label("↓")
                                .tooltip(s(&tip))
                                .accessibility_label(s(&label))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.save_mail_part(a.clone(), name.clone(), cx)
                                })),
                        ),
                );
            }
            col = col.child(files)
        }
        col.into_any_element()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn no_directory_from_mail() {
        assert_eq!(super::safe_name("../../пример.pdf"), "пример.pdf");
        assert_eq!(super::safe_name(".."), "Вложение");
    }
}
