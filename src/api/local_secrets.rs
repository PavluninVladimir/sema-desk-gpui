use super::{ActionRequest, Client, Document, check_profile_response};
use anyhow::{Result, ensure};
use ureq::http::HeaderMap;

pub(crate) const LOCAL_SECRETS_HEADER: &str = "X-Sema-Local-Secrets";
const PROJECT_SETTINGS: &str = "tasks:personal~hub:summary";
const PROJECT_SECRETS: &str = "tasks:personal~hub:secrets";
const PROJECT_SECRET_CREATE: &str = "tasks:personal~hub:secrets:create";
const PROJECT_SECRET_VIEW: &str = "tasks:personal~hub:secrets:view:";
const PROJECT_SECRET_EDIT: &str = "tasks:personal~hub:secrets:edit:";
pub(crate) const PROJECT_SECRET_REVEAL: &str = "$project_secret_reveal";
pub(crate) const PROJECT_SECRET_EDIT_VALUE: &str = "$project_secret_edit_value";

pub(super) fn is_secret_route(screen: &str) -> bool {
    let path = screen.split(['@', '^']).next().unwrap_or_default();
    matches!(path.split('~').next(), Some("vault" | "settings:secrets"))
        || (path == PROJECT_SECRETS || path.starts_with("tasks:personal~hub:secrets:"))
}

pub(super) fn is_secret_action(action: &str) -> bool {
    matches!(
        action,
        "$vault_copy"
            | "vault_add"
            | "vault_delete"
            | "add_secret"
            | "save_secret_value"
            | "replace_secret"
            | "delete_secret"
            | "grant_secret"
            | "revoke_secret"
            | "dismiss_key"
            | "rotate_key"
            | "knowledge_project_secret_link"
            | "knowledge_project_secret_unlink"
            | "knowledge_project_secret_create"
            | "knowledge_project_secret_update"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LocalSecrets {
    Vault,
    Project(String),
}

impl LocalSecrets {
    pub(crate) fn project_from_settings(screen: &str) -> Option<Self> {
        let (base, id) = screen.split_once('@')?;
        (base == PROJECT_SETTINGS).then_some(())?;
        Self::for_project(id)
    }

    pub(crate) fn for_project(id: &str) -> Option<Self> {
        (!id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .then(|| Self::Project(id.into()))
    }

    pub(crate) fn create_password_screen(&self) -> Option<String> {
        let Self::Project(id) = self else { return None };
        Some(format!("{PROJECT_SECRET_CREATE}@{id}"))
    }

    pub(crate) fn entry(&self) -> String {
        match self {
            Self::Vault => "vault".into(),
            Self::Project(id) => format!("{PROJECT_SECRETS}@{id}"),
        }
    }

    pub(crate) fn project_field<'a>(
        &'a self,
        screen: &str,
        target: &str,
        editing: bool,
    ) -> Option<&'a str> {
        let Self::Project(project) = self else {
            return None;
        };
        if !self.allows_screen(screen) {
            return None;
        }
        let (item, field) = target.rsplit_once(':')?;
        let (path, _) = screen.split_once('@')?;
        let prefix = if editing {
            PROJECT_SECRET_EDIT
        } else {
            PROJECT_SECRET_VIEW
        };
        (path.strip_prefix(prefix) == Some(item)
            && matches!(
                field,
                "login"
                    | "password"
                    | "url"
                    | "body"
                    | "number"
                    | "holder"
                    | "expiry"
                    | "name"
                    | "phone"
                    | "email"
                    | "address"
            ))
        .then_some(project)
    }

    pub(crate) fn allows_screen(&self, screen: &str) -> bool {
        if screen.len() > 3072 || screen.contains(['\0', '\r', '\n', '#', '?', '\\']) {
            return false;
        }
        let base = screen.split(['@', '~']).next();
        if matches!(base, Some("vault" | "settings:secrets")) {
            return true;
        }
        let Self::Project(id) = self else {
            return false;
        };
        screen.split_once('@').is_some_and(|(path, project)| {
            project == id
                && (matches!(
                    path,
                    PROJECT_SECRETS | "tasks:personal~hub:secrets:choose" | PROJECT_SECRET_CREATE
                ) || path
                    .strip_prefix(PROJECT_SECRET_VIEW)
                    .or_else(|| path.strip_prefix(PROJECT_SECRET_EDIT))
                    .is_some_and(valid_record_id))
        })
    }

    pub(crate) fn allows_action(&self, req: &ActionRequest) -> bool {
        self.allows_screen(&req.screen)
            && self.allows_action_on(&req.screen, &req.action, &req.target)
    }

    pub(crate) fn allows_action_on(&self, screen: &str, action: &str, target: &str) -> bool {
        if !self.allows_screen(screen) {
            return false;
        }
        match action {
            "$goto" => self.allows_screen(target),
            "$vault_copy" => screen.strip_prefix("vault@").is_some_and(|id| {
                target
                    .split_once(':')
                    .is_some_and(|(record, _)| id == record)
            }),
            "vault_add" => screen
                .strip_prefix("vault@new~")
                .is_some_and(|kind| !kind.is_empty() && kind == target),
            "vault_delete" => screen
                .strip_prefix("vault@")
                .is_some_and(|id| id != "new" && id == target),
            "rotate_key" => screen == "settings:secrets~crypt",
            "add_secret" | "save_secret_value" | "replace_secret" | "delete_secret"
            | "grant_secret" | "revoke_secret" | "dismiss_key" => {
                screen.split(['@', '~']).next() == Some("settings:secrets")
            }
            "knowledge_project_secret_link" => {
                screen.starts_with("tasks:personal~hub:secrets:choose@")
            }
            "knowledge_project_secret_unlink" => screen.starts_with("tasks:personal~hub:secrets@"),
            "knowledge_project_secret_create" => matches!(self, Self::Project(id)
                if target == id && screen.split_once('@') == Some((PROJECT_SECRET_CREATE, id.as_str()))),
            PROJECT_SECRET_REVEAL => self.project_field(screen, target, false).is_some(),
            PROJECT_SECRET_EDIT_VALUE => self.project_field(screen, target, true).is_some(),
            "knowledge_project_secret_update" => matches!(self, Self::Project(_)
                if screen.split_once('@').and_then(|(path, _)| path.strip_prefix(PROJECT_SECRET_EDIT)) == Some(target)),
            _ => false,
        }
    }

    pub(super) fn check_response(&self, headers: &HeaderMap) -> Result<()> {
        ensure!(
            headers
                .get("X-Sema-Profile-Peer")
                .is_some_and(|v| v == "local"),
            "Локальный Сёма не подтвердил, что хранилище открыто на этом компьютере."
        );
        check_profile_response(headers)
    }

    pub(super) fn limit_document(&self, doc: &mut Document) {
        use crate::dsl::Action;
        use crate::dsl::Component;

        fn limit_components(parts: &mut [Component], allowed: &impl Fn(&Action) -> bool) {
            for part in parts {
                for field in &mut part.fields {
                    if matches!(field.kind.as_str(), "secure" | "secure_multiline") {
                        field.value.clear();
                        field.revision.clear();
                    }
                }
                part.actions.retain(allowed);
                part.menu.retain(allowed);
                part.selects.retain(|select| allowed(&select.action));
                if part.submit.as_ref().is_some_and(|submit| !allowed(submit)) {
                    part.submit = None;
                }
                limit_components(&mut part.children, allowed);
            }
        }

        let allowed =
            |action: &Action| self.allows_action_on(&doc.screen, &action.action, &action.target);
        doc.toolbar_actions.retain(allowed);
        doc.toolbar_menu.retain(allowed);
        doc.header_selects.retain(|select| allowed(&select.action));
        limit_components(&mut doc.components, &allowed);
        doc.tabs.retain(|tab| self.allows_screen(&tab.id));
        doc.subtabs.retain(|tab| self.allows_screen(&tab.id));
        doc.panel.clear();
        doc.screens.clear();
    }

    pub(super) fn check_document(&self, doc: &Document, requested: Option<&str>) -> Result<()> {
        ensure!(
            self.allows_screen(&doc.screen) && requested.is_none_or(|addr| addr == doc.screen),
            "Локальный Сёма не подтвердил запрошенный экран хранилища."
        );
        Ok(())
    }
}

fn valid_record_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.'))
}

impl Client {
    pub(crate) fn local_secret_client(&self, scope: LocalSecrets) -> Self {
        let mut client = self.clone();
        client.profile_peer = "local".into();
        client.secret_scope = Some(scope);
        client
    }

    pub(crate) fn secret_scope(&self) -> Option<&LocalSecrets> {
        self.secret_scope.as_ref()
    }

    pub(super) fn check_route_response(&self, headers: &HeaderMap) -> Result<()> {
        match &self.secret_scope {
            Some(scope) => scope.check_response(headers),
            None => check_profile_response(headers),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Endpoint, dsl::Document};

    #[test]
    fn protected_project_record_access_is_bound_to_mode_project_and_item() {
        let scope = LocalSecrets::for_project("Example").unwrap();
        let view = "tasks:personal~hub:secrets:view:_fixture@Example";
        let edit = "tasks:personal~hub:secrets:edit:_fixture@Example";
        assert_eq!(
            scope.project_field(view, "_fixture:password", false),
            Some("Example")
        );
        assert_eq!(
            scope.project_field(edit, "_fixture:body", true),
            Some("Example")
        );
        assert!(scope.allows_action_on(edit, "knowledge_project_secret_update", "_fixture"));
        assert!(!scope.allows_action_on(view, "knowledge_project_secret_update", "_fixture"));
        assert!(!scope.allows_action_on(edit, "knowledge_project_secret_update", "_other"));
        assert!(scope.project_field(view, "_fixture:body", true).is_none());
        assert!(scope.project_field(edit, "_fixture:body", false).is_none());
        assert!(scope.project_field(edit, "_other:body", true).is_none());
        assert!(
            scope
                .project_field(edit, "_fixture:unknown", true)
                .is_none()
        );
        assert!(!scope.allows_screen("tasks:personal~hub:secrets:edit:_fixture@Other"));
        assert!(!scope.allows_screen("tasks:personal~hub:secrets:edit:@Example"));
        assert!(!LocalSecrets::Vault.allows_screen(view));
    }

    #[test]
    fn protected_inputs_never_keep_server_defaults_or_draft_revisions() {
        let scope = LocalSecrets::for_project("Example").unwrap();
        let mut doc: Document = serde_json::from_value(serde_json::json!({
            "screen": "tasks:personal~hub:secrets:edit:_fixture@Example",
            "components": [{ "kind": "form", "fields": [
              {"type":"secure_multiline", "name":"body", "value":"fixture text", "revision":"fixture rev"},
              {"type":"secure", "name":"password", "value":"fixture password"},
              {"type":"hidden", "name":"version", "value":"3"}
            ] }]
        })).unwrap();
        scope.limit_document(&mut doc);
        let fields = &doc.components[0].fields;
        assert!(fields[0].value.is_empty() && fields[0].revision.is_empty());
        assert!(fields[1].value.is_empty());
        assert_eq!(fields[2].value, "3");
    }

    #[test]
    fn project_password_form_and_submit_cannot_change_project() {
        let scope = LocalSecrets::for_project("Case-42").unwrap();
        let screen = scope.create_password_screen().unwrap();
        let action = "knowledge_project_secret_create";
        assert!(scope.allows_screen(&screen));
        assert!(scope.allows_action_on(&screen, action, "Case-42"));
        assert!(!scope.allows_action_on(&screen, action, "another"));
        assert!(!scope.allows_action_on(&scope.entry(), action, "Case-42"));
        assert!(!LocalSecrets::Vault.allows_screen(&screen));
        assert!(!scope.allows_screen("tasks:personal~hub:secrets:create@another"));
        assert!(is_secret_route(&screen));
        assert!(is_secret_action(action));
    }

    #[test]
    fn project_requires_exact_matching_id_and_explicit_settings_route() {
        let scope =
            LocalSecrets::project_from_settings("tasks:personal~hub:summary@Case-42").unwrap();
        assert_eq!(scope.entry(), "tasks:personal~hub:secrets@Case-42");
        for bad in [
            "tasks:personal~hub:summary",
            "tasks:personal~hub:summary@a@b",
            "tasks:personal~hub:summary@a#b",
            "tasks:personal~hub:secrets@Case-42",
            "tasks:personal~hub:summary@x/y",
        ] {
            assert!(LocalSecrets::project_from_settings(bad).is_none());
        }
        assert!(scope.allows_screen("tasks:personal~hub:secrets:choose@Case-42"));
        assert!(!scope.allows_screen("tasks:personal~hub:secrets@case-42"));
        assert!(!scope.allows_screen("tasks:personal~hub:summary@Case-42"));
        assert!(!LocalSecrets::Vault.allows_screen("tasks:personal~hub:secrets@Case-42"));
    }

    #[test]
    fn local_scope_is_minted_only_for_local_client_and_never_uses_remote_reply() {
        let mut regular = Client::new(&Endpoint::Port(1), "fixture");
        regular.set_profile_peer("remote-server");
        assert_eq!(regular.secret_scope(), None);
        let scope = LocalSecrets::Vault;
        let scoped = regular.local_secret_client(scope.clone());
        assert_eq!(regular.profile_peer(), "remote-server");
        assert_eq!(scoped.profile_peer(), "local");
        let mut headers = HeaderMap::new();
        assert!(scope.check_response(&headers).is_err());
        headers.insert("X-Sema-Profile-Peer", "remote-server".parse().unwrap());
        assert!(scope.check_response(&headers).is_err());
        headers.insert("X-Sema-Profile-Peer", "local".parse().unwrap());
        assert!(scope.check_response(&headers).is_ok());
        headers.insert("X-Sema-Profile-Reset", "1".parse().unwrap());
        assert!(scope.check_response(&headers).is_err());
        let doc = Document {
            screen: "vault@entry".into(),
            ..Default::default()
        };
        assert!(scope.check_document(&doc, Some("vault")).is_err());
        assert!(scope.check_document(&doc, Some("vault@entry")).is_ok());
    }

    #[test]
    fn scoped_http_stays_on_mac_and_sends_only_marked_requests() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            time::Duration,
        };

        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (method, body) in [
                ("GET /api/ui?", r#"{"screen":"vault"}"#),
                (
                    "POST /api/action",
                    r#"{"screen":"tasks:personal~hub:secrets@ABC"}"#,
                ),
                ("POST /api/desk/vault/field", "local-field"),
                ("POST /api/desk/vault/field", "synthetic note\nsecond line"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                let mut line = String::new();
                let mut length = 0;
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    request.push_str(&line);
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse::<usize>().unwrap();
                    }
                }
                let mut payload = vec![0; length];
                reader.read_exact(&mut payload).unwrap();
                assert!(request.starts_with(method), "{request}");
                let headers = request.to_ascii_lowercase();
                assert!(headers.contains("x-sema-local-secrets: 1\r\n"));
                assert!(headers.contains("x-sema-profile-peer: local\r\n"));
                assert!(headers.contains("x-sema-layout: desk\r\n"));
                assert!(!headers.contains("remote-peer"));
                assert!(!String::from_utf8_lossy(&payload).contains("remote-only-value"));
                if body.starts_with("synthetic note") {
                    let request: serde_json::Value = serde_json::from_slice(&payload).unwrap();
                    assert_eq!(request["target"], "_fixture:body");
                    assert_eq!(request["project"], "ABC");
                }
                drop(reader);
                write!(stream, "HTTP/1.1 200 OK\r\nX-Sema-Profile-Peer: local\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let mut client = Client::new(&Endpoint::Port(addr.port()), "fixture");
        client.set_profile_peer("remote-peer");
        assert!(client.screen("vault", "", None).is_err());
        assert!(
            client
                .action(&ActionRequest {
                    action: "vault_add".into(),
                    screen: "vault@new~note".into(),
                    params: [("value".into(), "remote-only-value".into())].into(),
                    ..Default::default()
                })
                .is_err()
        );

        let vault = client.local_secret_client(LocalSecrets::Vault);
        assert!(vault.screen("vault", "", None).is_ok());
        let project = client.local_secret_client(LocalSecrets::Project("ABC".into()));
        let action = ActionRequest {
            action: "knowledge_project_secret_link".into(),
            screen: "tasks:personal~hub:secrets:choose@ABC".into(),
            target: "fixture".into(),
            ..Default::default()
        };
        assert_eq!(
            project.action(&action).unwrap().screen,
            "tasks:personal~hub:secrets@ABC"
        );
        assert_eq!(vault.vault_field("record:login").unwrap(), "local-field");
        let edit = "tasks:personal~hub:secrets:edit:_fixture@ABC";
        assert!(
            client
                .project_secret_field(edit, "_fixture:body", true)
                .is_err()
        );
        assert!(
            project
                .project_secret_field(edit, "_another:body", true)
                .is_err()
        );
        assert_eq!(
            project
                .project_secret_field(edit, "_fixture:body", true)
                .unwrap(),
            "synthetic note\nsecond line"
        );
        assert_eq!(client.profile_peer(), "remote-peer");
        server.join().unwrap();
    }

    #[test]
    fn local_context_cannot_post_or_navigate_outside_approved_scope() {
        let scope = LocalSecrets::Project("ABC".into());
        let current = "tasks:personal~hub:secrets@ABC";
        assert!(scope.allows_action_on(current, "knowledge_project_secret_unlink", "secret"));
        assert!(!scope.allows_action_on(current, "knowledge_project_secret_link", "secret"));
        assert!(!scope.allows_action_on(current, "$goto", "tasks:personal~hub:secrets@OTHER"));
        assert!(!scope.allows_action_on(current, "send_message", "remote"));
        assert!(!scope.allows_action_on("vault@entry", "$vault_copy", "other:login"));
        assert!(scope.allows_action_on("vault@entry", "$vault_copy", "entry:login"));
    }
}
