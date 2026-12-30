// Локальный черновик страницы привязан к профилю, ID и версии.
// На открытии только предлагаем восстановление, без фоновой перезаписи сервера.
use super::WikiPage;
use std::path::{Path, PathBuf};

fn path(data: &Path, id: &str) -> Option<PathBuf> {
    if id.len() != 26
        || !id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || matches!(b, b'2'..=b'7'))
    {
        return None;
    }
    Some(data.join("wiki-drafts").join(format!("{id}.json")))
}
pub(super) fn save(data: &Path, p: &WikiPage, screen: &str) -> anyhow::Result<()> {
    if p.version == 0 && p.title.trim().is_empty() && p.body.trim().is_empty() {
        clear(data, p);
        return Ok(());
    }
    let file = path(data, &p.id).ok_or_else(|| anyhow::anyhow!("Проверьте номер страницы"))?;
    crate::spaces::private_dir(file.parent().unwrap())?;
    let json = serde_json::json!({"Screen":screen,"ID":p.id,"Version":p.version,"Title":p.title,"Body":p.body,"Project":p.project,"Parent":p.parent,"Favorite":p.favorite});
    crate::spaces::atomic(&file, &serde_json::to_vec(&json)?)
}
pub(super) fn load(
    data: &Path,
    p: &WikiPage,
    screen: &str,
    pages: &[WikiPage],
) -> Option<WikiPage> {
    if p.version > 0 {
        let draft: WikiPage =
            serde_json::from_slice(&std::fs::read(path(data, &p.id)?).ok()?).ok()?;
        return (draft.id == p.id && super::params(&draft) != super::params(p)).then_some(draft);
    }
    // Сервер выдаёт новый ID на каждом открытии формы. После потери ответа
    // уже созданная страница присутствует в дереве и не должна создаваться снова.
    std::fs::read_dir(data.join("wiki-drafts"))
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let file = entry.path();
            if !entry.file_type().ok()?.is_file() || file.extension()?.to_str()? != "json" {
                return None;
            }
            let raw: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
            if raw.get("Screen")?.as_str()? != screen {
                return None;
            }
            let d: WikiPage = serde_json::from_value(raw).ok()?;
            if path(data, &d.id)? != file
                || d.version != 0
                || pages.iter().any(|page| page.id == d.id)
            {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, d))
        })
        .max_by_key(|(stamp, _)| *stamp)
        .map(|(_, d)| d)
}
pub(super) fn clear(data: &Path, p: &WikiPage) {
    if let Some(file) = path(data, &p.id) {
        let _ = std::fs::remove_file(file);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_bound_to_revision() {
        let dir = std::env::temp_dir().join(format!("sema-check-wiki-{}", std::process::id()));
        let mut p = WikiPage {
            id: "A".repeat(26),
            version: 1,
            body: "Пример".into(),
            ..Default::default()
        };
        save(&dir, &p, "edit").unwrap();
        p.body.clear();
        assert_eq!(load(&dir, &p, "edit", &[]).unwrap().body, "Пример");
        p.version += 1;
        assert_eq!(load(&dir, &p, "edit", &[]).unwrap().version, 1);
        clear(&dir, &p);
        p.version -= 1;
        assert!(load(&dir, &p, "edit", &[]).is_none());
        p.version = 0;
        p.body = "Ещё не сохранено".into();
        save(&dir, &p, "new:task:1").unwrap();
        let fresh = WikiPage {
            id: "B".repeat(26),
            ..Default::default()
        };
        assert_eq!(load(&dir, &fresh, "new:task:1", &[]).unwrap().id, p.id);
        assert!(load(&dir, &fresh, "new:task:2", &[]).is_none());
        assert!(load(&dir, &fresh, "new:task:1", std::slice::from_ref(&p)).is_none());
        clear(&dir, &p);
        let _ = std::fs::remove_dir(dir.join("wiki-drafts"));
        let _ = std::fs::remove_dir(dir);
    }
}
