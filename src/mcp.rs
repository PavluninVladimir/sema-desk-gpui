//! Локальная точка входа для клиентов MCP. Ни сетевого слушателя, ни API ядра.
//! Единственный эффект вызова — предложить владельцу переход в самом Desk.
use crate::api::LocalSecrets;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const KEY: &str = "desk_mcp";
const INBOX: &str = "navigation-request";
const PROJECT_PASSWORD: &str = "project-password";
const REQUEST_LIMIT: u64 = 8192;

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    View(&'static str, &'static str),
    ProjectPassword(PathBuf),
}

pub fn project_scope(dir: &Path, root: &Path) -> Option<LocalSecrets> {
    if !root.is_absolute() || root.canonicalize().ok()?.as_path() != root || git_root(root)? != root
    {
        return None;
    }
    let links = crate::link::read_value(dir, "codeFolderProjects")?;
    let links = links.as_object()?;
    let root_key = root.to_str()?;
    let target = links.get(root_key)?.as_str()?;
    let project = target.strip_prefix("tasks:personal@")?;
    // An alternate spelling of the same root must not select a different project.
    if links.iter().any(|(path, other)| {
        path != root_key
            && other.as_str() != Some(target)
            && Path::new(path).canonicalize().ok().as_deref() == Some(root)
    }) {
        return None;
    }
    LocalSecrets::for_project(project)
}

fn git_root(cwd: &Path) -> Option<PathBuf> {
    let output = std::process::Command::new("/usr/bin/git")
        .env_clear()
        .current_dir(cwd)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    let root = output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())??;
    let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
    root.is_absolute().then(|| root.canonicalize().ok())?
}

const VIEWS: &[(&str, &str, &str)] = &[
    ("calendar", "Календарь", "calendar:week"),
    ("mail", "Почта", "inbox"),
    ("health", "Здоровье", "health"),
    ("models", "Модели и роли", "settings:models"),
    ("clients", "Клиенты ИИ", "settings:models~clients"),
    ("settings", "Настройки", "settings"),
];
pub fn enabled(dir: &Path) -> bool {
    crate::link::read_value(dir, KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
pub fn valid_target(screen: &str) -> bool {
    VIEWS.iter().any(|r| r.2 == screen)
}
fn lookup(name: &str) -> Option<(&'static str, &'static str)> {
    VIEWS
        .iter()
        .find(|row| row.0 == name)
        .map(|row| (row.1, row.2))
}
fn fresh(meta: &fs::Metadata) -> bool {
    meta.file_type().is_file()
        && meta.len() <= REQUEST_LIMIT
        && meta
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(60))
}
pub fn clear(dir: &Path) {
    let _ = fs::remove_file(dir.join(INBOX));
}
fn submit(dir: &Path, name: &str, cwd: &Path) -> Result<(), &'static str> {
    if !enabled(dir) {
        return Err("Управление по MCP выключено в настройках Desk.");
    }
    let body = if name == PROJECT_PASSWORD {
        let root =
            git_root(cwd).ok_or("Откройте сеанс MCP в зарегистрированном репозитории проекта.")?;
        project_scope(dir, &root)
            .ok_or("Рабочая папка не привязана однозначно к проекту этого пространства.")?;
        serde_json::to_string(root.as_path()).map_err(|_| "Папка проекта недоступна.")?
    } else {
        lookup(name).ok_or("Раздел недоступен.")?;
        name.to_owned()
    };
    if body.len() as u64 > REQUEST_LIMIT {
        return Err("Папка проекта недоступна.");
    }
    let pending = dir.join(INBOX);
    if let Ok(meta) = fs::symlink_metadata(&pending) {
        if fresh(&meta) {
            return Err("В Desk уже есть запрос перехода.");
        }
        clear(dir);
    }
    let tmp = dir.join(format!("navigation-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|_| "Не удалось создать запрос.")?;
    let result = file
        .write_all(body.as_bytes())
        .and_then(|_| fs::hard_link(&tmp, &pending));
    drop(file);
    let _ = fs::remove_file(tmp);
    result.map_err(|_| "Не удалось передать запрос в Desk.")
}

pub fn take(dir: &Path) -> Option<Request> {
    let path = dir.join(INBOX);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !fresh(&meta) || !enabled(dir) {
        clear(dir);
        return None;
    }
    let name = fs::read_to_string(&path).ok()?;
    fs::remove_file(path).ok()?;
    if let Some((title, screen)) = lookup(&name) {
        return Some(Request::View(title, screen));
    }
    serde_json::from_str::<PathBuf>(&name)
        .ok()
        .map(Request::ProjectPassword)
}

fn dispatch(req: &Value, dir: &Path, cwd: &Path, initialized: &mut bool) -> Option<Value> {
    let id = req.get("id")?;
    let err = |code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if req["jsonrpc"] != "2.0" {
        return Some(err(-32600, "Invalid request"));
    }
    let views = || {
        VIEWS
            .iter()
            .map(|r| r.0)
            .chain([PROJECT_PASSWORD])
            .collect::<Vec<_>>()
    };
    let result = match req["method"].as_str()? {
        "initialize" => {
            *initialized = true;
            let protocol = match req["params"]["protocolVersion"].as_str() {
                Some(v @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => v,
                _ => "2025-06-18",
            };
            json!({"protocolVersion":protocol,"capabilities":{"tools":{}},"serverInfo":{"name":"sema-desk","version":crate::update::VERSION}})
        }
        "ping" => json!({}),
        _ if !*initialized => return Some(err(-32002, "Initialize first")),
        "tools/list" => {
            json!({"tools":[{"name":"desk_open","description":"Предложить владельцу открыть раздел Сёмы. project-password открывает защищённую форму для проекта текущего зарегистрированного репозитория. Пароль вводит владелец в Сёме на Mac. Требует его подтверждения. Содержимое формы не возвращается.","inputSchema":{"type":"object","properties":{"view":{"type":"string","enum":views()}},"required":["view"],"additionalProperties":false}}]})
        }
        "tools/call" => {
            let args = &req["params"]["arguments"];
            if req["params"]["name"] != "desk_open" || args.as_object().map(|o| o.len()) != Some(1)
            {
                return Some(err(-32602, "Invalid tool or arguments"));
            }
            let Some(view) = args["view"]
                .as_str()
                .filter(|v| *v == PROJECT_PASSWORD || lookup(v).is_some())
            else {
                return Some(err(-32602, "Invalid view"));
            };
            let answer = submit(dir, view, cwd);
            json!({"isError":answer.is_err(),"content":[{"type":"text","text":answer.err().unwrap_or("Запрос передан. Откройте Desk в течение минуты и подтвердите переход.")}]})
        }
        _ => return Some(err(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve(requested: Option<&str>) -> anyhow::Result<()> {
    let home = crate::spaces::Home::locate()?;
    let id = requested.unwrap_or(crate::spaces::LOCAL);
    anyhow::ensure!(
        home.read()?.spaces.iter().any(|space| space.id == id),
        "Пространство MCP не найдено"
    );
    let dir = home.data(id);
    let cwd = std::env::current_dir()?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut initialized = false;
    loop {
        let mut line = Vec::new();
        let n = (&mut input).take(65537).read_until(b'\n', &mut line)?;
        if n == 0 || n > 65536 {
            break;
        }
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(req) => dispatch(&req, &dir, &cwd, &mut initialized),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(value) = response {
            serde_json::to_writer(&mut out, &value)?;
            writeln!(out)?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mcp_is_opt_in_and_only_routes_known_views() {
        let dir = std::env::temp_dir().join(format!("desk-mcp-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert!(submit(&dir, "calendar", &dir).is_err());
        crate::link::save_value(&dir, KEY, json!(true)).unwrap();
        assert!(submit(&dir, "file:///etc", &dir).is_err());
        let mut init = false;
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"desk_open","arguments":{"view":"calendar"}}});
        assert!(dispatch(&call, &dir, &dir, &mut init).unwrap()["error"].is_object());
        dispatch(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
            &dir,
            &dir,
            &mut init,
        );
        assert_eq!(
            dispatch(&call, &dir, &dir, &mut init).unwrap()["result"]["isError"],
            false
        );
        assert!(submit(&dir, "health", &dir).is_err());
        assert_eq!(
            take(&dir),
            Some(Request::View("Календарь", "calendar:week"))
        );
        assert!(take(&dir).is_none());
        submit(&dir, "models", &dir).unwrap();
        crate::link::save_value(&dir, KEY, json!(false)).unwrap();
        assert_eq!(take(&dir), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn project_password_uses_only_the_registered_working_repository() {
        let temp = std::env::temp_dir().join(format!("desk-mcp-project-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let data = temp.join("data");
        let root = temp.join("repo");
        let cwd = root.join("sub");
        fs::create_dir(&data).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        let root = root.canonicalize().unwrap();
        assert!(
            std::process::Command::new("/usr/bin/git")
                .current_dir(&root)
                .args(["init", "-q"])
                .status()
                .unwrap()
                .success()
        );
        crate::link::save_value(&data, KEY, json!(true)).unwrap();
        assert!(submit(&data, PROJECT_PASSWORD, &cwd).is_err());
        let target = "tasks:personal@fixture-project";
        crate::link::save_value(
            &data,
            "codeFolderProjects",
            json!({
                (root.to_str().unwrap()): target
            }),
        )
        .unwrap();
        let scope = LocalSecrets::for_project("fixture-project");
        assert_eq!(project_scope(&data, &root), scope);
        let mut initialized = true;
        let req = json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
            "params":{"name":"desk_open","arguments":{"view":PROJECT_PASSWORD,"project":"not-the-project"}}});
        assert!(dispatch(&req, &data, &cwd, &mut initialized).unwrap()["error"].is_object());
        assert!(take(&data).is_none());
        submit(&data, PROJECT_PASSWORD, &cwd).unwrap();
        assert_eq!(take(&data), Some(Request::ProjectPassword(root.clone())));
        assert!(take(&data).is_none());
        assert!(submit(&data, PROJECT_PASSWORD, &data).is_err());
        #[cfg(unix)]
        {
            let alias = temp.join("alias");
            std::os::unix::fs::symlink(&root, &alias).unwrap();
            crate::link::save_value(
                &data,
                "codeFolderProjects",
                json!({
                    (root.to_str().unwrap()): target,
                    (alias.to_str().unwrap()): "tasks:personal@another-project",
                }),
            )
            .unwrap();
            assert!(project_scope(&data, &root).is_none());
        }
        fs::remove_dir_all(&temp).unwrap();
    }
}
