//! Переход «В календарь» → «Исходное письмо». Серверная ссылка msg:<id>
//! не содержит ящика и страницы списка. Храним адрес только для своей формы.
#[derive(Default)]
pub(super) struct MailReturn(Option<String>);

impl MailReturn {
    pub(super) fn navigate(&mut self, current: &str, target: String) -> String {
        if let Some(id) = current.strip_prefix("calendar:from-mail~") {
            if target == current {
                return target;
            }
            if let Some(origin) = self.0.take() {
                if target.strip_prefix("msg:") == Some(id) && selected_id(&origin) == Some(id) {
                    return origin;
                }
            }
        }
        self.0 = target
            .strip_prefix("calendar:from-mail~")
            .filter(|id| selected_id(current) == Some(*id))
            .map(|_| current.to_owned());
        target
    }

    pub(super) fn keep_search(&self, screen: &str) -> bool {
        screen.starts_with("mail-client:received~")
            || screen.starts_with("mail-client:reply~")
            || (self.0.is_some() && screen.starts_with("calendar:from-mail~"))
    }
}

pub(super) fn selected_id(screen: &str) -> Option<&str> {
    let (_, rest) = screen
        .strip_prefix("mail-client:received~")?
        .split_once('~')?;
    let (id, _) = rest.split_once('~')?;
    id.parse::<i64>().ok().filter(|n| *n > 0).map(|_| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "mail-client:received~50~37~team@example.org";
    const FORM: &str = "calendar:from-mail~37";

    #[test]
    fn original_letter_restores_page_mailbox_and_search() {
        let mut path = MailReturn::default();
        assert_eq!(path.navigate(MAIL, FORM.into()), FORM);
        assert!(path.keep_search(FORM));
        assert_eq!(path.navigate(FORM, FORM.into()), FORM);
        assert_eq!(path.navigate(FORM, "msg:37".into()), MAIL);
        assert!(path.keep_search(MAIL));
        assert!(!path.keep_search("inbox@other@example.org"));
    }

    #[test]
    fn never_redirect_another_letter_or_reuse_an_old_origin() {
        let mut path = MailReturn::default();
        path.navigate(MAIL, FORM.into());
        assert_eq!(path.navigate(FORM, "msg:9".into()), "msg:9");
        path.navigate(MAIL, FORM.into());
        assert_eq!(path.navigate(FORM, "calendar".into()), "calendar");
        assert!(!path.keep_search("calendar"));
        path.navigate("calendar", FORM.into());
        assert_eq!(path.navigate(FORM, "msg:37".into()), "msg:37");
        assert!(selected_id("mail-client:received~0~0~").is_none());
    }
}
