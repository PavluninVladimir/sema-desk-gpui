//! Exchange photos are requested for opened letters only. The opaque key
//! binds the mailbox connection to the exact SMTP address.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Contact {
    name: String,
    job: String,
    department: String,
    company: String,
    phone: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    photo: String,
    status: String,
    contact: Option<Contact>,
}
#[derive(Default)]
pub(super) struct State {
    photos: HashMap<String, (Instant, Option<Arc<Image>>)>,
    pending: HashSet<String>,
    opened: Option<(String, String, Answer)>,
}
impl State {
    pub(super) fn avatar(&self, key: &str, initials: &str, ink: u32) -> AnyElement {
        if let Some((_, Some(photo))) = self.photos.get(key) {
            return img(photo.clone())
                .size(px(32.))
                .object_fit(ObjectFit::Cover)
                .into_any_element();
        }
        text(initials, 12., ink)
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element()
    }
    fn store(&mut self, key: String, photo: Option<Arc<Image>>) {
        if self.photos.len() >= 64
            && let Some(old) = self
                .photos
                .iter()
                .min_by_key(|(_, p)| p.0)
                .map(|(k, _)| k.clone())
        {
            self.photos.remove(&old);
        }
        self.photos.insert(key, (Instant::now(), photo));
    }
    fn card(&self, screen: &str, key: &str) -> Option<&Answer> {
        let (s, k, answer) = self.opened.as_ref()?;
        (screen == s && key == k).then_some(answer)
    }
}
impl Desk {
    pub(super) fn refresh_sender(&mut self, cx: &mut Context<Self>) {
        let sender = self.doc.as_ref().and_then(|d| d.mail_sender.as_ref());
        if !sender.is_some_and(|s| self.sender.card(&self.screen, &s.key).is_some()) {
            self.sender.opened = None;
        }
        let Some(s) = sender.filter(|s| s.exchange && !s.key.is_empty()) else {
            return;
        };
        let key = s.key.clone();
        if self.sender.photos.get(&key).is_some_and(|(t, p)| {
            t.elapsed() < Duration::from_secs(if p.is_some() { 1800 } else { 120 })
        }) || self.sender.pending.len() >= 6
            || !self.sender.pending.insert(key.clone())
        {
            return;
        }
        self.request_sender(key, true, cx);
    }
    pub(super) fn toggle_sender(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.doc.as_ref().and_then(|d| d.mail_sender.as_ref()) else {
            return;
        };
        if self.sender.card(&self.screen, &s.key).is_some() {
            self.sender.opened = None;
        } else {
            let key = s.key.clone();
            let status = if s.exchange {
                "Поиск в Exchange…"
            } else {
                ""
            };
            self.sender.opened = Some((
                self.screen.clone(),
                key.clone(),
                Answer {
                    status: status.into(),
                    ..Default::default()
                },
            ));
            if s.exchange {
                self.request_sender(key, false, cx);
            }
        }
        cx.notify();
    }
    fn request_sender(&mut self, key: String, photo: bool, cx: &mut Context<Self>) {
        let screen = self.screen.clone();
        let client = self.client.clone();
        let req = serde_json::json!({"op":if photo{"sender_photo"}else{"sender_contact"},"screen":screen,"query":key});
        let job = cx.background_executor().spawn(async move {
            let response = client
                .and_then(|client| client.assist::<Answer>(&req).ok())
                .unwrap_or_else(|| Answer {
                    status: "Справочник Exchange недоступен".into(),
                    ..Default::default()
                });
            let image =
                if photo && !response.photo.is_empty() && response.photo.len() <= 1024 * 1024 {
                    STANDARD
                        .decode(&response.photo)
                        .ok()
                        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
                } else {
                    None
                };
            (response, image)
        });
        cx.spawn(async move |this, cx| {
            let (answer, image) = job.await;
            let _ = this.update(cx, |this, cx| {
                if photo {
                    this.sender.pending.remove(&key);
                    this.sender.store(key, image);
                    this.refresh_sender(cx);
                } else if this.screen == screen && this.sender.card(&screen, &key).is_some() {
                    this.sender.opened = Some((screen, key, answer));
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn sender_card(
        &self,
        doc: &dsl::Document,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = doc.mail_sender.as_ref()?;
        let answer = self.sender.card(&self.screen, &s.key)?;
        let cinfo = answer.contact.as_ref();
        let name = cinfo
            .map(|c| &c.name)
            .filter(|n| !n.is_empty())
            .unwrap_or(&s.name);
        let mut info = v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(3.))
            .when(!name.is_empty() && name != &s.email, |r| {
                r.child(text(name, 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            })
            .child(text(&s.email, 13., pal::TEXT));
        if let Some(contact) = cinfo {
            for value in [
                &contact.job,
                &contact.department,
                &contact.company,
                &contact.phone,
            ] {
                if !value.is_empty() {
                    info = info.child(text(value, 13., pal::MUTED));
                }
            }
        }
        if !answer.status.is_empty() {
            info = info.child(text(&answer.status, 12., pal::MUTED));
        }
        Some(
            h_flex()
                .items_start()
                .w_full()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(9.))
                .border_1()
                .border_color(c(pal::BORDER))
                .bg(c(pal::CARD))
                .child(info)
                .child(
                    Button::new("sender-close")
                        .ghost()
                        .small()
                        .icon(Icon::default().path("icons/x.svg"))
                        .tooltip("Закрыть карточку")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_sender(cx))),
                )
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Answer, State};
    #[test]
    fn response_is_bound_to_sender_and_open_message() {
        let mut s = State {
            opened: Some(("one".into(), "office".into(), Answer::default())),
            ..Default::default()
        };
        assert!(s.card("one", "office").is_some());
        assert!(s.card("two", "office").is_none());
        assert!(s.card("one", "home").is_none());
        for i in 0..250 {
            s.store(i.to_string(), None);
        }
        assert_eq!(s.photos.len(), 64);
    }
}
