//! Подписи хранятся у ящика. Ноль в любом из двух списков означает «Без подписи».
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::io::Read as _;

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub(super) struct Signature {
    pub(super) name: String,
    pub text: String,
    format: String,
    logo: String,
}
impl Signature {
    pub(super) fn parse(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_default()
    }
    pub(super) fn preview(&self) -> Option<AnyElement> {
        self.preview_at(48.)
    }
    pub(super) fn preview_at(&self, height_limit: f32) -> Option<AnyElement> {
        if self.logo.is_empty() {
            return None;
        }
        let bytes = STANDARD.decode(&self.logo).ok()?;
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let scale = (150.0 / width as f32)
            .min(height_limit / height as f32)
            .min(1.0);
        let kind = if bytes.starts_with(b"\x89PNG") {
            ImageFormat::Png
        } else {
            ImageFormat::Jpeg
        };
        Some(
            img(Arc::new(Image::from_bytes(kind, bytes)))
                .object_fit(ObjectFit::Contain)
                .w(px(width as f32 * scale))
                .h(px(height as f32 * scale))
                .flex_none()
                .into_any_element(),
        )
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Book {
    items: Vec<Signature>,
    new: usize,
    reply: usize,
    #[serde(skip)]
    selected: usize,
    #[serde(skip)]
    title: Option<Entity<InputState>>,
    #[serde(skip)]
    choosing: Option<bool>,
}
impl Book {
    fn remove(&mut self) {
        if self.selected >= self.items.len() {
            return;
        }
        self.items.remove(self.selected);
        for n in [&mut self.new, &mut self.reply] {
            if *n == self.selected + 1 {
                *n = 0
            } else if *n > self.selected + 1 {
                *n -= 1
            }
        }
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }
    fn new_item(&mut self) {
        let mut n = 1;
        let name = loop {
            let name = match n {
                1 => "Новое письмо".to_owned(),
                2 => "Ответ на письмо".to_owned(),
                _ => format!("Подпись {n}"),
            };
            if !self.items.iter().any(|i| i.name == name) {
                break name;
            }
            n += 1;
        };
        self.selected = self.items.len();
        self.items.push(Signature {
            name,
            ..Default::default()
        });
    }
}
fn read_logo(path: std::path::PathBuf) -> anyhow::Result<String> {
    anyhow::ensure!(path.is_file(), "Выберите файл PNG или JPEG");
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(262145)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= 262144,
        "Размер логотипа не должен превышать 256 КБ"
    );
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?;
    anyhow::ensure!(
        matches!(
            reader.format(),
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
        ),
        "Выберите PNG или JPEG"
    );
    let (w, h) = reader.into_dimensions()?;
    anyhow::ensure!(
        w > 0 && h > 0 && w <= 2048 && h <= 1200,
        "Максимальный размер логотипа 2048 × 1200 пикселей"
    );
    image::load_from_memory(&bytes)?;
    Ok(STANDARD.encode(bytes))
}

impl Desk {
    pub(super) fn init_signatures(
        &mut self,
        comp: &dsl::Component,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.signatures.is_some() {
            return;
        }
        match serde_json::from_str::<Book>(&comp.detail) {
            Ok(book) => {
                self.signatures = Some(book);
                self.open_signature(win, cx);
            }
            Err(_) => self.error = Some("Не удалось открыть подписи ящика".into()),
        }
    }
    fn open_signature(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.letter = None;
        let Some(b) = self.signatures.as_mut() else {
            return;
        };
        b.choosing = None;
        b.title = None;
        if let Some(item) = b.items.get(b.selected) {
            b.title = Some(cx.new(|cx| {
                InputState::new(win, cx)
                    .placeholder("Название подписи")
                    .default_value(item.name.clone())
            }));
            let fields = vec![
                dsl::Field {
                    name: "body".into(),
                    value: item.text.clone(),
                    ..Default::default()
                },
                dsl::Field {
                    name: "format".into(),
                    value: item.format.clone(),
                    ..Default::default()
                },
            ];
            self.init_letter(
                &dsl::Component {
                    id: "signature-editor".into(),
                    fields,
                    ..Default::default()
                },
                win,
                cx,
            );
        }
        cx.notify()
    }
    fn stash_signature(&mut self, cx: &App) {
        if let Some(b) = self.signatures.as_mut()
            && let Some(sig) = b.items.get_mut(b.selected)
            && let (Some(t), Some(l)) = (&b.title, &self.letter)
        {
            sig.name = t.read(cx).value().trim().to_owned();
            (sig.text, sig.format) = l.values(cx);
        }
    }
    fn choose_logo(&mut self, cx: &mut Context<Self>) {
        let Some(title) = self.signatures.as_ref().and_then(|b| b.title.clone()) else {
            return;
        };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Выбрать логотип".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { read_logo(path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(book) = &mut this.signatures
                    && book.title.as_ref() == Some(&title)
                    && let Some(sig) = book.items.get_mut(book.selected)
                {
                    match result {
                        Ok(data) => {
                            sig.logo = data;
                            this.error = None
                        }
                        Err(e) => this.error = Some(format!("Не удалось добавить логотип. {e}")),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(super) fn signature_editor(
        &self,
        comp: &dsl::Component,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (Some(b), Some(save)) = (&self.signatures, comp.submit.clone()) else {
            return div().into_any_element();
        };
        let mut root = v_flex().w_full().max_w(px(840.)).gap(px(12.));
        let mut list = v_flex()
            .id("sig-list")
            .w_full()
            .max_h(px(128.))
            .overflow_y_scroll()
            .gap(px(2.));
        let mut labels = vec!["Без подписи".to_owned()];
        for (i, item) in b.items.iter().enumerate() {
            let active = i == b.selected;
            let label = if active {
                b.title
                    .as_ref()
                    .map(|t| t.read(cx).value().to_string())
                    .unwrap_or_default()
            } else {
                item.name.clone()
            };
            labels.push(label.clone());
            list = list.child(
                div()
                    .id(eid(format!("sig-{i}")))
                    .w_full()
                    .flex_none()
                    .px(px(11.))
                    .py(px(6.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |d| d.bg(c(pal::ACCENT_BG)))
                    .when(!active, |d| d.hover(|d| d.bg(c(pal::SUBTLE))))
                    .child(
                        text(&label, 14., if active { pal::ACCENT } else { pal::TEXT }).truncate(),
                    )
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if active {
                            return;
                        }
                        this.stash_signature(cx);
                        if let Some(b) = &mut this.signatures {
                            b.selected = i;
                        }
                        this.open_signature(win, cx);
                    })),
            );
        }
        if b.items.is_empty() {
            list = list.child(div().p(px(12.)).child(text(
                "Добавьте подпись для этого ящика",
                14.,
                pal::MUTED,
            )))
        }
        let mut bar = h_flex().gap(px(4.)).items_center();
        for (i, icon, hint) in [
            (0, "plus", "Добавить подпись"),
            (1, "minus", "Удалить подпись"),
            (2, "square-pen", "Переименовать подпись"),
        ] {
            bar = bar.child(
                Button::new(eid(format!("sig-action-{i}")))
                    .ghost()
                    .small()
                    .icon(Icon::default().path(s(&format!("icons/{icon}.svg"))))
                    .tooltip(hint)
                    .accessibility_label(hint)
                    .disabled(
                        self.busy
                            || if i == 0 {
                                b.items.len() >= 16
                            } else {
                                b.items.is_empty()
                            },
                    )
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.stash_signature(cx);
                        if let Some(b) = &mut this.signatures {
                            match i {
                                0 => b.new_item(),
                                1 => b.remove(),
                                _ => {
                                    if let Some(t) = &b.title {
                                        t.update(cx, |t, cx| t.focus(win, cx));
                                    }
                                    return;
                                }
                            }
                            this.open_signature(win, cx);
                        }
                    })),
            );
        }
        if let Some(t) = &b.title {
            bar = bar.child(div().flex_1().min_w(px(0.)).child(Input::new(t)))
        }
        let panel = |d: Div| {
            d.bg(c(pal::CARD))
                .border_1()
                .border_color(c(pal::BORDER))
                .rounded_lg()
        };
        let mut card = panel(v_flex()).p(px(8.)).gap(px(6.)).child(list).child(bar);
        if let Some(sig) = b.items.get(b.selected) {
            let mut actions = h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .px(px(17.))
                .pt(px(6.))
                .border_t_1()
                .border_color(c(pal::SUBTLE))
                .child(
                    Button::new("sig-logo")
                        .small()
                        .ghost()
                        .icon(Icon::default().path("icons/paperclip.svg"))
                        .label(if sig.logo.is_empty() {
                            "Добавить логотип"
                        } else {
                            "Заменить логотип"
                        })
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.choose_logo(cx))),
                );
            if !sig.logo.is_empty() {
                actions = actions.child(
                    Button::new("sig-clear-logo")
                        .ghost()
                        .small()
                        .label("Удалить логотип")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(b) = &mut this.signatures
                                && let Some(sig) = b.items.get_mut(b.selected)
                            {
                                sig.logo.clear();
                                cx.notify()
                            }
                        })),
                );
            }
            card = card
                .child(
                    v_flex()
                        .w_full()
                        .flex_none()
                        .border_t_1()
                        .border_color(c(pal::BORDER))
                        .child(self.letter_form(comp, cx)),
                )
                .when_some(sig.preview(), |d, logo| {
                    d.child(
                        h_flex()
                            .w_full()
                            .flex_none()
                            .px(px(26.))
                            .pb(px(8.))
                            .child(logo),
                    )
                })
                .child(actions);
        }
        root = root
            .child(card)
            .child(text("Подписи по умолчанию", 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD));
        let mut choices = panel(v_flex()).px(px(14.));
        for (reply, label, at) in [
            (false, "Для новых писем", b.new),
            (true, "Для ответов и пересылок", b.reply),
        ] {
            let current = labels.get(at).unwrap_or(&labels[0]);
            choices = choices.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .py(px(7.))
                    .when(reply, |d| d.border_t_1().border_color(c(pal::SUBTLE)))
                    .child(text(label, 14., pal::TEXT))
                    .child(
                        Button::new(eid(format!("sig-default-{reply}")))
                            .small()
                            .outline()
                            .label(s(current))
                            .icon(Icon::default().path("icons/chevron-down.svg"))
                            .disabled(self.busy || b.items.is_empty())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(b) = &mut this.signatures {
                                    b.choosing = if b.choosing == Some(reply) {
                                        None
                                    } else {
                                        Some(reply)
                                    };
                                    cx.notify()
                                }
                            })),
                    ),
            );
            if b.choosing == Some(reply) {
                let mut options = v_flex()
                    .id(eid(format!("sig-options-{reply}")))
                    .max_h(px(144.))
                    .overflow_y_scroll();
                for (i, l) in labels.iter().enumerate() {
                    options = options.child(
                        div()
                            .id(eid(format!("sig-option-{reply}-{i}")))
                            .py(px(6.))
                            .px(px(10.))
                            .cursor_pointer()
                            .rounded_md()
                            .flex_none()
                            .hover(|d| d.bg(c(pal::ACCENT_BG)))
                            .child(
                                text(l, 14., if i == at { pal::ACCENT } else { pal::TEXT })
                                    .truncate(),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(b) = &mut this.signatures {
                                    if reply {
                                        b.reply = i
                                    } else {
                                        b.new = i
                                    };
                                    b.choosing = None;
                                    cx.notify()
                                }
                            })),
                    );
                }
                choices = choices.child(options)
            }
        }
        root.child(choices)
            .child(
                h_flex().justify_end().child(
                    Button::new("save-signatures")
                        .primary()
                        .label("Сохранить")
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, win, cx| {
                            this.stash_signature(cx);
                            if let Some(b) = &this.signatures
                                && let Ok(data) = serde_json::to_string(b)
                            {
                                this.run(
                                    save.clone(),
                                    HashMap::from([("book".into(), data)]),
                                    false,
                                    win,
                                    cx,
                                )
                            }
                        })),
                ),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Book;
    #[test]
    fn delete_keeps_the_other_default() {
        let mut b = Book::default();
        b.new_item();
        b.new_item();
        b.new = 1;
        b.reply = 2;
        b.selected = 0;
        b.remove();
        assert_eq!((b.new, b.reply), (0, 1));
        assert_eq!(b.items[0].name, "Ответ на письмо");
        b.remove();
        assert_eq!((b.new, b.reply), (0, 0));
        assert!(b.items.is_empty())
    }
}
