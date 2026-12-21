use crate::{
    dsl::{Action, Document, Screen},
    link,
};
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

fn is_new(action: &Action) -> bool {
    action.action == "$goto"
        && (action.target == "mail-client:new" || action.target.starts_with("mail-client:new~"))
}

// У входящих выбранного ящика свой адрес создания письма. На других
// экранах используем действие Почты, а не первую кнопку текущего экрана.
pub(super) fn compose<'a>(doc: &'a Document, mail: &'a Screen) -> Option<&'a Action> {
    if doc.panel_kind == "mail" {
        if let Some(action) = doc.toolbar_actions.iter().find(|action| is_new(action)) {
            return Some(action);
        }
    }
    mail.add.as_ref().filter(|a| is_new(a))
}

pub(super) fn in_sidebar(doc: &Document, action: &Action) -> bool {
    is_new(action)
        && doc
            .screens
            .iter()
            .find(|s| s.id == "inbox")
            .and_then(|mail| compose(doc, mail))
            .is_some_and(|shown| shown.target == action.target)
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
    fn button_does_not_change_with_calendar_or_tracker() {
        let mut doc = Document::default();
        doc.screens.push(Screen {
            id: "inbox".into(),
            add: Some(go("mail-client:new")),
            ..Default::default()
        });
        for target in ["calendar:new", "tasks:personal~new", "mail-client:reply~17"] {
            doc.toolbar_actions = vec![go(target)];
            assert_eq!(
                compose(&doc, &doc.screens[0]).unwrap().target,
                "mail-client:new"
            );
            assert!(!in_sidebar(&doc, &doc.toolbar_actions[0]));
        }
        doc.panel_kind = "mail".into();
        doc.toolbar_actions = vec![go("mail-client:new~Личный")];
        assert_eq!(
            compose(&doc, &doc.screens[0]).unwrap().target,
            "mail-client:new~Личный"
        );
        assert!(in_sidebar(&doc, &doc.toolbar_actions[0]));
        assert!(compose(&Document::default(), &Screen::default()).is_none());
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
