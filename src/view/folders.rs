use super::*;
use sha2::{Digest, Sha256};

const KEY: &str = "favoriteMailFolders";

#[derive(Default)]
pub(super) struct Favorites(HashSet<String>);

fn fingerprint(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.as_bytes()))
}

impl Favorites {
    pub(super) fn read(dir: Option<&std::path::Path>) -> Self {
        Self(
            dir.and_then(|d| crate::link::read_value(d, KEY))
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
        )
    }
    pub(super) fn has(&self, id: &str) -> bool {
        id.starts_with("mail-client:folder~")
            && !self.0.is_empty()
            && self.0.contains(&fingerprint(id))
    }
    pub(super) fn toggle(&mut self, dir: &std::path::Path, id: &str) -> anyhow::Result<()> {
        let key = fingerprint(id);
        let mut result = self.0.clone();
        if !result.remove(&key) {
            result.insert(key);
        }
        crate::link::save_value(dir, KEY, serde_json::to_value(&result)?)?;
        self.0 = result;
        Ok(())
    }
}

// Загружаем только значки из комплекта Desk.
pub(super) fn icon(role: &str) -> &'static str {
    match role {
        "inbox" => "icons/inbox.svg",
        "archive" => "icons/archive.svg",
        "file-pen" => "icons/file-pen.svg",
        "send" => "icons/send.svg",
        "clock" => "icons/clock.svg",
        "trash" => reader::TRASH,
        "ban" => "icons/ban.svg",
        "rss" => "icons/rss.svg",
        "message-square" => "icons/message-square.svg",
        _ => "icons/folder.svg",
    }
}
pub(super) fn local_label(id: &str) -> Option<&'static str> {
    match id {
        "mail-client:folders" => Some("Все папки"),
        "mail-client:drafts" => Some("Черновики"),
        "mail-client:sent" => Some("Отправленные"),
        _ => None,
    }
}
pub(super) fn abbreviate(label: &str) -> &str {
    label
        .rsplit('/')
        .next()
        .filter(|v| !v.is_empty())
        .unwrap_or(label)
}

// Меню уже получено от сервера. При смене папки нельзя оставлять
// на экране текст и действия письма из предыдущей папки.
pub(super) fn opening(old: &dsl::Document, target: &str) -> Option<dsl::Document> {
    if !target.starts_with("mail-client:folder~") || target == old.active_tab {
        return None;
    }
    let folder = old
        .screens
        .iter()
        .find(|s| s.id == "inbox")?
        .children
        .iter()
        .flat_map(|account| &account.children)
        .find(|f| f.id == target)?;
    Some(dsl::Document {
        screen: target.into(),
        active: target.into(),
        active_tab: target.into(),
        panel_kind: "mail".into(),
        panel_title: folder.title.clone(),
        screens: old.screens.clone(),
        footer: old.footer.clone(),
        desk_alert: old.desk_alert,
        components: vec![dsl::Component {
            kind: "text".into(),
            style: "mail-empty".into(),
            ..Default::default()
        }],
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::{Favorites, icon};
    #[test]
    fn opening_folder_drops_previous_letter_and_actions() {
        use super::dsl::{Document, Screen};
        let address = "mail-client:folder~id";
        let folder = Screen {
            id: address.into(),
            title: "Архив".into(),
            ..Default::default()
        };
        let account = Screen {
            children: vec![folder],
            ..Default::default()
        };
        let inbox = Screen {
            id: "inbox".into(),
            children: vec![account],
            ..Default::default()
        };
        let old = Document {
            active_tab: "mail-client:folder~previous".into(),
            screens: vec![inbox],
            panel: vec![Default::default()],
            toolbar_menu: vec![Default::default()],
            ..Default::default()
        };
        let shell = super::opening(&old, address).unwrap();
        assert_eq!(shell.panel_title, "Архив");
        assert_eq!(shell.active, address);
        assert!(shell.panel.is_empty() && shell.toolbar_menu.is_empty());
        assert!(super::opening(&shell, address).is_none());
        assert!(super::opening(&old, "mail-client:folder~unknown").is_none());
    }
    #[test]
    fn favorite_round_trip() {
        let dir = std::env::temp_dir().join(format!("desk-favorite-{}", std::process::id()));
        let mut f = Favorites::default();
        let id = "mail-client:folder~sample";
        f.toggle(&dir, id).unwrap();
        let mut f = Favorites::read(Some(&dir));
        assert!(f.has(id));
        assert!(!f.has("mail-client:folder~other"));
        assert!(
            !std::fs::read_to_string(dir.join("desk.json"))
                .unwrap()
                .contains(id)
        );
        f.toggle(&dir, id).unwrap();
        assert!(!Favorites::read(Some(&dir)).has(id));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn folder_icons_are_bundled() {
        use gpui_kit::AssetSource;
        let a = gpui_kit::assets::AllAssets;
        for key in [
            "inbox",
            "archive",
            "file-pen",
            "send",
            "clock",
            "trash",
            "ban",
            "rss",
            "message-square",
            "folder",
        ] {
            assert!(a.load(icon(key)).unwrap().is_some(), "{key}");
        }
        assert_eq!(icon("../custom"), "icons/folder.svg");
    }
}
