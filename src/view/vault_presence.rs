#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Granted,
    Cancelled,
    Unavailable,
}

#[cfg(target_os = "macos")]
pub(super) fn confirm(title: &str, target: &str) -> Decision {
    use std::ffi::{CString, c_char};
    unsafe extern "C" {
        fn sema_confirm_vault_copy(reason: *const c_char) -> i32;
    }
    let Some(reason) = reason(title, target).and_then(|text| CString::new(text).ok()) else {
        return Decision::Unavailable;
    };
    // The string stays alive through the synchronous native call on this worker.
    match unsafe { sema_confirm_vault_copy(reason.as_ptr()) } {
        1 => Decision::Granted,
        0 => Decision::Cancelled,
        _ => Decision::Unavailable,
    }
}

#[cfg(any(test, target_os = "macos"))]
fn reason(title: &str, target: &str) -> Option<String> {
    let (id, field) = target.split_once(':')?;
    if id.is_empty()
        || title.trim().is_empty()
        || title
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let label = match field {
        "login" => "Логин",
        "password" => "Пароль",
        "url" => "Сайт",
        "number" => "Номер карты",
        "holder" => "Имя на карте",
        "expiry" => "Срок действия",
        "name" => "Имя и фамилия",
        "phone" => "Телефон",
        "email" => "Почта",
        "address" => "Адрес",
        "body" => "Текст заметки",
        _ => return None,
    };
    Some(format!(
        "Скопировать поле «{label}» из записи «{title}» в системный буфер обмена. Значение смогут прочитать другие приложения."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_reason_binds_field_and_rejects_unknown_targets() {
        let prompt = reason("Тестовая запись", "fixture:password").unwrap();
        assert!(prompt.contains("Пароль") && prompt.contains("Тестовая запись"));
        for target in ["fixture", ":login", "fixture:key", "fixture:login:password"] {
            assert!(reason("Тест", target).is_none());
        }
        assert!(reason("Тест\nПодмена", "fixture:login").is_none());
    }
}
