//! Локальная точка входа для клиентов MCP. Ни сетевого слушателя, ни API ядра.
//! Единственный эффект вызова — предложить владельцу переход в самом Desk.
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::time::Duration;

pub const KEY: &str = "desk_mcp";
const INBOX: &str = "navigation-request";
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
        && meta.len() <= 32
        && meta
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(60))
}
pub fn clear(dir: &Path) {
    let _ = fs::remove_file(dir.join(INBOX));
}
fn submit(dir: &Path, name: &str) -> Result<(), &'static str> {
    if !enabled(dir) {
        return Err("Управление по MCP выключено в настройках Desk.");
    }
    if lookup(name).is_none() {
        return Err("Раздел недоступен.");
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
        .write_all(name.as_bytes())
        .and_then(|_| fs::hard_link(&tmp, &pending));
    drop(file);
    let _ = fs::remove_file(tmp);
    result.map_err(|_| "Не удалось передать запрос в Desk.")
}

pub fn take(dir: &Path) -> Option<(&'static str, &'static str)> {
    let path = dir.join(INBOX);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !fresh(&meta) || !enabled(dir) {
        clear(dir);
        return None;
    }
    let name = fs::read_to_string(&path).ok()?;
    fs::remove_file(path).ok()?;
    lookup(&name)
}

fn dispatch(req: &Value, dir: &Path, initialized: &mut bool) -> Option<Value> {
    let id = req.get("id")?;
    let err = |code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if req["jsonrpc"] != "2.0" {
        return Some(err(-32600, "Invalid request"));
    }
    let views = || VIEWS.iter().map(|r| r.0).collect::<Vec<_>>();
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
            json!({"tools":[{"name":"desk_open","description":"Предложить владельцу открыть раздел Сёмы. Содержимое не возвращается. Требует подтверждения в запущенном Desk.","inputSchema":{"type":"object","properties":{"view":{"type":"string","enum":views()}},"required":["view"],"additionalProperties":false}}]})
        }
        "tools/call" => {
            let args = &req["params"]["arguments"];
            if req["params"]["name"] != "desk_open" || args.as_object().map(|o| o.len()) != Some(1)
            {
                return Some(err(-32602, "Invalid tool or arguments"));
            }
            let Some(view) = args["view"].as_str().filter(|v| lookup(v).is_some()) else {
                return Some(err(-32602, "Invalid view"));
            };
            let answer = submit(dir, view);
            json!({"isError":answer.is_err(),"content":[{"type":"text","text":answer.err().unwrap_or("Запрос передан. Откройте Desk в течение минуты и подтвердите переход.")}]})
        }
        _ => return Some(err(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve(requested: Option<&str>) -> anyhow::Result<()> {
    let home = crate::spaces::Home::locate()?;
    let id = requested.unwrap_or(crate::spaces::LOCAL);
    anyhow::ensure!(home.read()?.spaces.iter().any(|space| space.id == id), "Пространство MCP не найдено");
    let dir = home.data(id);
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
            Ok(req) => dispatch(&req, &dir, &mut initialized),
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
        assert!(submit(&dir, "calendar").is_err());
        crate::link::save_value(&dir, KEY, json!(true)).unwrap();
        assert!(submit(&dir, "file:///etc").is_err());
        let mut init = false;
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"desk_open","arguments":{"view":"calendar"}}});
        assert!(dispatch(&call, &dir, &mut init).unwrap()["error"].is_object());
        dispatch(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
            &dir,
            &mut init,
        );
        assert_eq!(
            dispatch(&call, &dir, &mut init).unwrap()["result"]["isError"],
            false
        );
        assert!(submit(&dir, "health").is_err());
        assert_eq!(take(&dir), Some(("Календарь", "calendar:week")));
        assert!(take(&dir).is_none());
        submit(&dir, "models").unwrap();
        crate::link::save_value(&dir, KEY, json!(false)).unwrap();
        assert_eq!(take(&dir), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
