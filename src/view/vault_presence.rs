#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Granted,
    Cancelled,
    Unavailable,
}

#[cfg(target_os = "macos")]
pub(super) fn confirm(title: &str, target: &str) -> Decision {
    confirm_reason(reason(title, target, Purpose::Copy))
}

#[cfg(target_os = "macos")]
pub(super) fn confirm_project_field(title: &str, target: &str, editing: bool) -> Decision {
    confirm_reason(reason(
        title,
        target,
        if editing {
            Purpose::Edit
        } else {
            Purpose::Reveal
        },
    ))
}

#[cfg(target_os = "macos")]
fn confirm_reason(reason: Option<String>) -> Decision {
    use std::ffi::{CString, c_char};
    unsafe extern "C" {
        fn sema_confirm_vault_copy(reason: *const c_char) -> i32;
    }
    let Some(reason) = reason.and_then(|text| CString::new(text).ok()) else {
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
enum Purpose {
    Copy,
    Reveal,
    Edit,
}

#[cfg(any(test, target_os = "macos"))]
fn reason(title: &str, target: &str, purpose: Purpose) -> Option<String> {
    let (id, field) = target.rsplit_once(':')?;
    if id.is_empty()
        || matches!(purpose, Purpose::Copy) && id.contains(':')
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
    Some(match purpose {
        Purpose::Copy => format!(
            "Скопировать поле «{label}» из записи «{title}» в системный буфер обмена. Значение смогут прочитать другие приложения."
        ),
        Purpose::Reveal => format!("Показать поле «{label}» в локальной записи «{title}»."),
        Purpose::Edit => {
            format!("Открыть поле «{label}» записи «{title}» для редактирования на этом Mac.")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_reason_binds_field_and_rejects_unknown_targets() {
        let prompt = reason("Тестовая запись", "fixture:password", Purpose::Copy).unwrap();
        assert!(prompt.contains("Пароль") && prompt.contains("Тестовая запись"));
        for target in ["fixture", ":login", "fixture:key", "fixture:login:password"] {
            assert!(reason("Тест", target, Purpose::Copy).is_none());
        }
        assert!(reason("Тест\nПодмена", "fixture:login", Purpose::Copy).is_none());
    }
    #[test]
    fn native_prompts_distinguish_revealing_from_editing() {
        assert!(
            reason("Заметка", "_fixture:body", Purpose::Reveal)
                .unwrap()
                .starts_with("Показать")
        );
        assert!(
            reason("Заметка", "_fixture:body", Purpose::Edit)
                .unwrap()
                .contains("редактирования")
        );
    }
}
