// В буфер попадает только описание моделей. Учётные данные, заголовки,
// команды и настройки запуска не читаем из auth.json и не экспортируем.
use serde_json::{Value, json};
use std::path::PathBuf;

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:/+-".contains(&c))
        && (s.as_bytes()[0].is_ascii_alphanumeric() || s.starts_with('_'))
}
fn endpoint(raw: &str) -> Option<String> {
    let uri = raw.parse::<ureq::http::Uri>().ok()?;
    let authority = uri.authority()?.as_str();
    if authority.contains('@')
        || uri.query().is_some()
        || raw.contains('#')
        || !matches!(uri.scheme_str(), Some("https" | "http"))
        || !matches!(uri.path(), "/v1" | "/v1/" | "/" | "/api" | "/api/v1")
    {
        return None;
    }
    Some(raw.to_owned())
}
fn clean(raw: &[u8]) -> Option<String> {
    let input: Value = serde_json::from_slice(raw).ok()?;
    let mut providers = serde_json::Map::new();
    for (name, p) in input.get("providers")?.as_object()? {
        let max_name = if name.starts_with("custom-") { 63 } else { 56 };
        if !identifier(name)
            || name.len() > max_name
            || name.contains(['/', ':', '+'])
            || matches!(name.as_str(), "__proto__" | "constructor")
        {
            continue;
        }
        let Some(url) = p["baseUrl"].as_str().and_then(endpoint) else {
            continue;
        };
        let Some(api) = p["api"].as_str() else {
            continue;
        };
        if !matches!(
            api,
            "openai-completions"
                | "openai-responses"
                | "anthropic-messages"
                | "google-generative-ai"
        ) {
            continue;
        }
        let Some(models) = p["models"].as_array() else {
            continue;
        };
        let list: Vec<_> = models
            .iter()
            .filter_map(|m| {
                let id = m["id"].as_str()?;
                let context = m["contextWindow"].as_u64().unwrap_or(8192);
                let max = m["maxTokens"].as_u64().unwrap_or(context.min(2048));
                if !identifier(id)
                    || !(1..=10_000_000).contains(&context)
                    || !(1..=context).contains(&max)
                {
                    return None;
                }
                Some(json!({
                    "id": id,
                    "contextWindow": context,
                    "maxTokens": max,
                    "reasoning": m["reasoning"].as_bool().unwrap_or(false)
                }))
            })
            .collect();
        if list.len() > 128 {
            return None;
        }
        if !list.is_empty() {
            providers.insert(
                name.to_owned(),
                json!({"api":api,"baseUrl":url,"models":list}),
            );
        }
    }
    if providers.is_empty() || providers.len() > 32 {
        return None;
    }
    let text = json!({"providers":providers}).to_string();
    (text.len() <= 32768).then_some(text)
}
pub(super) fn export() -> Option<String> {
    let path = PathBuf::from(std::env::var_os("HOME")?).join(".pi/agent/models.json");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1048576 {
        return None;
    }
    clean(&std::fs::read(path).ok()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pi_export_respects_server_limits() {
        let provider = json!({
            "api":"openai-completions",
            "baseUrl":"http://localhost:8000/v1",
            "models":[{"id":"small","contextWindow":512},{"id":"bad","maxTokens":0}]
        });
        let input = json!({"providers":{"local":provider,"vendor+invalid":provider}});
        let text = clean(input.to_string().as_bytes()).unwrap();
        let exported: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(exported["providers"].as_object().unwrap().len(), 1);
        let models = exported["providers"]["local"]["models"].as_array().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0]["maxTokens"], 512);
    }
    #[test]
    fn pi_export_omits_secrets() {
        let input = json!({"providers":{"omlx":{"api":"openai-completions","baseUrl":"http://127.0.0.1:8000/v1","apiKey":"PRIVATE","headers":{"Authorization":"PRIVATE"},"models":[{"id":"qwen","headers":{"x":"PRIVATE"}}]},"bad":{"api":"openai-completions","baseUrl":"https://user:PRIVATE@test.org/v1","models":[{"id":"bad"}]}}});
        let result = clean(input.to_string().as_bytes()).unwrap();
        assert!(
            result.contains("qwen")
                && !result.contains("PRIVATE")
                && !result.contains("headers")
                && !result.contains("apiKey")
        );
        for bad in [
            "https://service/v1?key=abc",
            "file:///tmp/secret",
            "https://service/token/secret",
            "https://a/b#key",
        ] {
            assert!(endpoint(bad).is_none());
        }
    }
}
