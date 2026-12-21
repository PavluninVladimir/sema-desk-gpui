use crate::{dsl::Action, link};
use std::path::Path;

const KEY: &str = "mailExpanded";

pub(super) fn expanded(profile: Option<&Path>) -> bool {
    profile
        .and_then(|dir| link::read_flag(dir, KEY))
        .unwrap_or(true)
}

pub(super) fn save(profile: &Path, expanded: bool) -> anyhow::Result<()> {
    link::save_value(profile, KEY, expanded.into())
}

pub(super) fn is_new(action: &Action) -> bool {
    action.action == "$goto"
        && (action.target == "mail-client:new" || action.target.starts_with("mail-client:new~"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn go(target: &str) -> Action {
        Action {
            action: "$goto".into(),
            target: target.into(),
            ..Default::default()
        }
    }
    #[test]
    fn compose_only_for_mail_actions() {
        assert!(!is_new(&go("calendar:new")));
        assert!(!is_new(&go("mail-client:reply~17")));
        assert!(is_new(&go("mail-client:new~Рабочий")));
        assert!(is_new(&go("mail-client:new")));
    }
    #[test]
    fn remember_only_explicit_choice_per_profile() {
        let profile = std::env::temp_dir().join(format!("desk-menu-{}", std::process::id()));
        std::fs::create_dir(&profile).unwrap();
        assert!(expanded(None));
        assert!(expanded(Some(&profile)));
        link::save_value(&profile, "autoUpdate", true.into()).unwrap();
        for open in [false, true] {
            save(&profile, open).unwrap();
            assert_eq!(expanded(Some(&profile)), open);
            assert_eq!(link::read_flag(&profile, "autoUpdate"), Some(true));
        }
        std::fs::remove_dir_all(profile).unwrap();
    }
}
