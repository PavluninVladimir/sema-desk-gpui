use super::*;

// Повторяет набор экранов чтения из серверного profile_http_policy.go.
// Это фильтр видимых переходов для совместимости со старым каталогом
// экранов. Проверку доступа по-прежнему выполняет сервер.
fn remote_screen(screen: &str) -> bool {
    if screen.len() > 3072 || screen.contains(['\0', '\r', '\n']) {
        return false;
    }
    let screen = screen
        .rsplit_once('^')
        .filter(|&(_, mark)| {
            ["f:", "r:", "s:"].iter().any(|prefix| {
                mark.strip_prefix(prefix)
                    .is_some_and(|suffix| !suffix.is_empty())
            })
        })
        .map_or(screen, |(route, _)| route);
    let path = screen.split('@').next().unwrap_or_default();
    if path == "tasks:personal~hub:secrets" || path.starts_with("tasks:personal~hub:secrets:") {
        return false;
    }
    let root = screen.split(['@', '~']).next().unwrap_or_default();
    matches!(
        root,
        "" | "ask"
            | "chats"
            | "tasks"
            | "tasks:personal"
            | "inbox"
            | "files"
            | "agenda"
            | "senders"
            | "digest:groups"
            | "notifications"
            | "notify"
            | "settings:agents"
    ) || matches!(
        screen,
        "calendar" | "memory" | "memory:local" | "settings" | "settings:models~control"
    ) || ["chat:", "msg:", "calendar:", "mail-client:"]
        .iter()
        .any(|prefix| screen.starts_with(prefix))
}

impl Desk {
    pub(super) fn can_navigate(&self, screen: &str) -> bool {
        let Some(client) = self.client.as_ref() else {
            return true;
        };
        if let Some(scope) = client.secret_scope() {
            return scope.allows_screen(screen);
        }
        client.profile_peer() == "local" || screen == openspec::ALL || remote_screen(screen)
    }
}

#[cfg(test)]
mod tests {
    use super::remote_screen;

    #[test]
    fn keeps_shared_screens_and_controls_available() {
        for screen in [
            "inbox",
            "calendar:day~2027-01-01",
            "mail-client:folder~inbox",
            "notifications",
            "tasks:personal~hub:summary@Project",
            "tasks:personal~wiki:diagrams",
            "files",
            "ask",
            "memory",
            "memory:local",
            "settings",
            "settings:agents~space-profile-state",
            "settings:models~control^s:model-control",
        ] {
            assert!(remote_screen(screen), "{screen}");
        }
    }

    #[test]
    fn rejects_server_catalog_items_outside_remote_profile() {
        for screen in [
            "health",
            "modules",
            "module:example",
            "scripts",
            "settings:access",
            "settings:models~roles",
            "settings:models~programs@other",
            "settings:secrets",
            "vault",
            "vault@entry",
            "tasks:personal~hub:secrets@Project",
            "tasks:personal~hub:secrets:choose@Project",
            "tasks:personal~hub:secrets:other@Project",
            "tasks:personal~hub:secrets@Project^r:entry",
        ] {
            assert!(!remote_screen(screen), "{screen}");
        }
    }
}
