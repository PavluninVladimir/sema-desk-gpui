use super::*;
use serde::Serialize;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::process::{Command, Stdio};

#[derive(Serialize, Default)]
struct Catalog {
    link: String,
    folders: Vec<Folder>,
}

#[derive(Serialize)]
struct Folder {
    path: String,
    name: String,
}

fn confirmed_link(state: &dsl::SpaceExchange) -> Option<String> {
    let addr: SocketAddr = state.listen.parse().ok()?;
    (state.paired && state.connected && addr.ip() == Ipv4Addr::LOCALHOST && addr.port() != 0)
        .then(|| addr.to_string())
}

fn folders(desk: &Desk, projects: &dsl::Document) -> Vec<Folder> {
    linked_folders(
        projects,
        desk.code
            .open_spec_links()
            .into_iter()
            .map(|(path, project)| {
                let label = desk.code.open_spec_repo_label(&path);
                (path, project, label)
            }),
    )
}

fn read_catalog(
    mut read: impl FnMut(&str) -> Result<dsl::Document, ()>,
) -> Result<Option<(String, dsl::Document)>, ()> {
    let status = read("settings:agents~space-profile-state")?;
    let Some(link) = status.space_exchange.as_ref().and_then(confirmed_link) else {
        return Ok(None);
    };
    Ok(Some((link, read("tasks:personal")?)))
}

fn read_profile_catalog(client: &Client) -> Result<Option<(String, dsl::Document)>, ()> {
    read_catalog(|screen| match client.screen(screen, "", None) {
        Ok(Fetched::Changed(doc, _)) => Ok(doc),
        _ => Err(()),
    })
}

fn linked_folders(
    doc: &dsl::Document,
    links: impl IntoIterator<Item = (String, String, String)>,
) -> Vec<Folder> {
    let projects: HashMap<_, _> = today::project_rows(doc)
        .filter_map(|row| row.id.split_once('@').map(|(_, key)| (key, &row.title)))
        .collect();
    links
        .into_iter()
        .filter_map(|(path, project, label)| {
            if !Path::new(&path).is_absolute() {
                return None;
            }
            let key = project.strip_prefix("tasks:personal@")?;
            let title = projects.get(key)?;
            let name = if **title == label {
                label
            } else {
                format!("{title} · {label}")
            };
            Some(Folder { path, name })
        })
        .collect()
}

fn publish(catalog: &Catalog) -> std::io::Result<()> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(());
    };
    let path = std::path::PathBuf::from(home).join(".local/bin/semaagent");
    let payload = serde_json::to_vec(catalog)?;
    let mut child = Command::new(path)
        .arg("-desktop-folders")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let input = child.stdin.take().map(|mut f| f.write_all(&payload));
    child.wait()?;
    input.transpose()?;
    Ok(())
}

impl Workspace {
    pub(super) fn watch_desktop_folders(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last_route = None;
            loop {
                let Ok((active, client, server)) = this.read_with(cx, |workspace, cx| {
                    let desk = workspace.active.clone();
                    let client = desk.as_ref().and_then(|desk| desk.read(cx).client.clone());
                    let server = desk.as_ref().and_then(|desk| desk.read(cx).server.clone());
                    (desk, client, server)
                }) else {
                    break;
                };
                let peer = client
                    .as_ref()
                    .map(|client| client.profile_peer().to_owned());
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        client
                            .as_ref()
                            .map(read_profile_catalog)
                            .unwrap_or(Ok(None))
                    })
                    .await;
                let Ok(current) = this.read_with(cx, |workspace, cx| {
                    if workspace.active != active {
                        return None;
                    }
                    let desk = workspace.active.as_ref().map(|desk| desk.read(cx));
                    let current_server = desk.and_then(|desk| desk.server.as_ref());
                    let same_server = match (server.as_ref(), current_server) {
                        (Some(expected), Some(current)) => Arc::ptr_eq(expected, current),
                        (None, None) => true,
                        _ => false,
                    };
                    let current_peer =
                        desk.and_then(|desk| desk.client.as_ref().map(Client::profile_peer));
                    if !same_server || current_peer != peer.as_deref() {
                        return None;
                    }
                    Some(match (result, desk) {
                        (Ok(Some((link, projects))), Some(desk)) => Some(Catalog {
                            link,
                            folders: folders(desk, &projects),
                        }),
                        (Err(()), _) => {
                            let route = active
                                .as_ref()
                                .map(|entity| (entity.entity_id(), peer.clone()));
                            (route != last_route).then(Catalog::default)
                        }
                        _ => Some(Catalog::default()),
                    })
                }) else {
                    break;
                };
                let Some(catalog) = current else {
                    continue;
                };
                let Some(catalog) = catalog else {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    continue;
                };
                last_route = active.as_ref().map(|entity| (entity.entity_id(), peer));
                // Один издатель последовательно обновляет каталог активного пространства.
                // Повтор восстанавливает каталог после перезапуска локального агента.
                cx.background_executor()
                    .spawn(async move {
                        let _ = publish(&catalog);
                    })
                    .await;
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, confirmed_link, linked_folders, read_catalog};
    use crate::dsl;

    #[test]
    fn folders_require_connected_loopback_and_empty_catalog_clears() {
        let doc: dsl::Document = serde_json::from_str(
            r#"{
            "spaceExchange": {"listen": "127.0.0.1:1234", "paired": true, "connected": true}
        }"#,
        )
        .unwrap();
        let mut state = doc.space_exchange.unwrap();
        assert_eq!(confirmed_link(&state).as_deref(), Some("127.0.0.1:1234"));
        state.listen = "0.0.0.0:1234".into();
        assert_eq!(confirmed_link(&state), None);
        state.listen = "127.0.0.1:1234".into();
        state.connected = false;
        assert_eq!(confirmed_link(&state), None);
        assert_eq!(
            serde_json::to_value(Catalog::default()).unwrap(),
            serde_json::json!({"link": "", "folders": []})
        );
    }
    #[test]
    fn catalog_lists_only_bound_folders_of_visible_projects() {
        let doc = dsl::Document {
            panel: vec![dsl::PanelItem {
                id: "tasks:personal@A".into(),
                title: "Сёма".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let links = [
            ("/repo/agent", "tasks:personal@A", "Сёма Агент"),
            ("/repo/other", "tasks:personal@AB", "Чужой проект"),
            ("relative", "tasks:personal@A", "Относительная папка"),
        ]
        .map(|(p, k, n)| (p.into(), k.into(), n.into()));
        let folders = linked_folders(&doc, links);
        assert_eq!(folders.len(), 1);
        assert_eq!(
            (&*folders[0].path, &*folders[0].name),
            ("/repo/agent", "Сёма · Сёма Агент")
        );
    }
    #[test]
    fn catalog_reads_projects_independently_of_the_open_screen() {
        let mut requested = Vec::new();
        let (_, projects) = read_catalog(|screen| {
            requested.push(screen.to_owned());
            match screen {
                "settings:agents~space-profile-state" => Ok(serde_json::from_str(
                    r#"{
                    "spaceExchange": {"listen": "127.0.0.1:7777", "paired": true, "connected": true}
                }"#,
                )
                .unwrap()),
                "tasks:personal" => Ok(dsl::Document {
                    panel: vec![dsl::PanelItem {
                        id: "tasks:personal@project".into(),
                        title: "Сёма".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                _ => Err(()),
            }
        })
        .unwrap()
        .unwrap();
        assert_eq!(
            requested,
            ["settings:agents~space-profile-state", "tasks:personal"]
        );
        assert_eq!(
            linked_folders(
                &projects,
                [(
                    "/repo".into(),
                    "tasks:personal@project".into(),
                    "Агент".into()
                )]
            )
            .len(),
            1
        );
    }
}
