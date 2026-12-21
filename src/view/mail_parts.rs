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
impl Desk {
    fn save_mail_part(&mut self, action: dsl::Action, label: String, cx: &mut Context<Self>) {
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
 match result{Ok(())=>this.info=Some("Вложение сохранено".into()),Err(_)=>this.error=Some("Не удалось сохранить вложение. Обновите письмо и выберите свободное имя файла.".into())}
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
                let tip = format!("Сохранить {} {}", name, row.caption);
                files = files.child(
                    h_flex()
                        .id(eid(format!("{}-{i}", cpt.id)))
                        .items_center()
                        .gap(px(6.))
                        .max_w_full()
                        .px(px(9.))
                        .py(px(6.))
                        .rounded_md()
                        .border_1()
                        .border_color(c(pal::BORDER))
                        .bg(c(pal::CARD))
                        .cursor_pointer()
                        .hover(|d| d.bg(c(pal::ACCENT_BG)))
                        .child(Icon::default().path("icons/paperclip.svg").size(px(14.)))
                        .child(
                            div()
                                .max_w(px(218.))
                                .min_w(px(0.))
                                .child(text(&name, 13., pal::TEXT).truncate()),
                        )
                        .when(!row.caption.is_empty(), |el| {
                            el.child(text(&row.caption, 11., pal::MUTED))
                        })
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(s(&tip)).build(win, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_mail_part(a.clone(), name.clone(), cx)
                        })),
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
