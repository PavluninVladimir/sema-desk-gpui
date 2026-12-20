//! Версия принадлежит тому значению, с которого началось редактирование.
use crate::dsl::{Component, Field};
use serde::Deserialize;
use std::{collections::HashMap, fmt};

type Params = HashMap<String, String>;

#[derive(Debug, Deserialize)]
pub struct Conflict {
    conflicts: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    name: String,
    label: String,
    value: String,
    revision: String,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Настройки изменились в другом окне. Проверьте значения.")
    }
}
impl std::error::Error for Conflict {}

impl Conflict {
    pub fn retry(&self, original: &Params) -> Option<(String, Params)> {
        if self.conflicts.is_empty() {
            return None;
        }
        let mut params = original.clone();
        let mut text = String::from("Настройки изменились в другом окне.");
        for field in &self.conflicts {
            let key = format!("_rev.{}", field.name);
            let ours = original.get(&field.name)?;
            let base = original.get(&key)?;
            if field.revision.parse::<u64>().ok()? <= base.parse::<u64>().ok()?
                || params.get(&key)? != base
                || field.value.parse::<i64>().is_err()
                || ours.parse::<i64>().is_err()
            {
                return None;
            }
            text.push_str(&format!(
                " {}. На сервере {}, у вас {}.",
                field.label, field.value, ours
            ));
            params.insert(key, field.revision.clone());
        }
        Some((text, params))
    }
}

pub fn collect(f: &Field, value: String, params: &mut Params) {
    if !f.revision.is_empty() {
        if value == f.value {
            return;
        }
        params.insert(format!("_rev.{}", f.name), f.revision.clone());
    }
    params.insert(f.name.clone(), value);
}

// Сверка выполняется и после ожидания HTTP. За это время человек мог начать ввод.
pub fn numbers(comps: &[Component], cb: &mut impl FnMut(&str, &Field)) {
    for c in comps {
        if !c.id.is_empty() {
            for f in &c.fields {
                if !f.revision.is_empty() {
                    cb(&format!("{}/{}", c.id, f.name), f)
                }
            }
        }
        numbers(&c.children, cb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sends_only_changed_versioned_numbers() {
        let mut params = Params::new();
        let mut f = Field {
            name: "x".into(),
            value: "7".into(),
            revision: "2".into(),
            ..Default::default()
        };
        collect(&f, "7".into(), &mut params);
        assert!(params.is_empty());
        collect(&f, "9".into(), &mut params);
        assert_eq!(params["_rev.x"], "2");
        f.revision.clear();
        params.clear();
        collect(&f, "7".into(), &mut params);
        assert_eq!(params.len(), 1);
    }
    #[test]
    fn retry_preserves_draft_and_checks_scope() {
        let p = Params::from([("x".into(), "9".into()), ("_rev.x".into(), "2".into())]);
        let mut c: Conflict = serde_json::from_str(
            r#"{"conflicts":[{"name":"x","label":"Лимит","value":"7","revision":"3"}]}"#,
        )
        .unwrap();
        let (msg, retry) = c.retry(&p).unwrap();
        assert!(msg.contains("На сервере 7, у вас 9"));
        assert_eq!(retry["x"], "9");
        assert_eq!(retry["_rev.x"], "3");
        assert_eq!(p["_rev.x"], "2");
        assert!(c.retry(&retry).is_none());
        c.conflicts[0].name = "y".into();
        assert!(c.retry(&p).is_none());
    }
}

/// Возвращает список полей для перерисовки и расхождения с сервером.
/// Основание активного ввода останется прежним до явного принятия конфликта.
pub fn sync(
    old: &[Component],
    new: &mut [Component],
    mut read: impl FnMut(&str) -> Option<String>,
) -> (Vec<String>, Option<String>) {
    let mut previous = HashMap::new();
    numbers(old, &mut |key, field| {
        if let Some(value) = read(key) {
            previous.insert(key.to_owned(), (field.clone(), value));
        }
    });
    let mut changes = Vec::new();
    numbers(new, &mut |key, remote| {
        if let Some((base, typed)) = previous.get(key) {
            if base.revision != remote.revision && typed != &base.value && typed != &remote.value {
                changes.push(format!("{} — {}", remote.label, remote.value));
            }
        }
    });
    let reset = reconcile(
        old,
        new,
        |key| previous.get(key).map(|(_, v)| v.clone()),
        &Params::new(),
    );
    let note = (!changes.is_empty()).then(|| format!(
        "На сервере изменились настройки. {}. Ваш ввод сохранён в окне. При сохранении сравните значения.",
        changes.join(", ")
    ));
    (reset, note)
}

// Значение, от которого начали ввод, и его версия меняются вместе.
// Другой ответ той же страницы мог сохранить только соседнее поле.
pub fn reconcile(
    old: &[Component],
    new: &mut [Component],
    mut read: impl FnMut(&str) -> Option<String>,
    posted: &Params,
) -> Vec<String> {
    let mut previous = HashMap::new();
    numbers(old, &mut |key, f| {
        if let Some(value) = read(key) {
            previous.insert(key.to_owned(), (f.clone(), value));
        }
    });
    let mut reset = Vec::new();
    fn visit(
        comps: &mut [Component],
        previous: &HashMap<String, (Field, String)>,
        posted: &Params,
        reset: &mut Vec<String>,
    ) {
        for c in comps {
            for f in &mut c.fields {
                let key = format!("{}/{}", c.id, f.name);
                let Some((base, value)) = previous.get(&key) else {
                    continue;
                };
                if value == &f.value {
                    continue;
                }
                if value == &base.value || posted.get(&f.name) == Some(value) {
                    reset.push(key);
                } else if !f.revision.is_empty() {
                    f.value.clone_from(&base.value);
                    f.revision.clone_from(&base.revision);
                }
            }
            visit(&mut c.children, previous, posted, reset);
        }
    }
    visit(new, &previous, posted, &mut reset);
    reset
}
#[test]
fn post_does_not_rebase_another_draft() {
    let page = |v: &str, r: &str| {
        vec![Component {
            id: "form".into(),
            fields: ["x", "y", "z"]
                .into_iter()
                .map(|name| Field {
                    name: name.into(),
                    value: v.into(),
                    revision: r.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }]
    };
    let mut new = page("7", "2");
    let reset = reconcile(
        &page("3", "1"),
        &mut new,
        |key| {
            Some(
                match key {
                    "form/x" => "7",
                    "form/y" => "9",
                    _ => "3",
                }
                .into(),
            )
        },
        &Params::from([("x".into(), "7".into())]),
    );
    assert_eq!(reset, ["form/z"]);
    assert_eq!(new[0].fields[0].revision, "2");
    assert_eq!(new[0].fields[1].revision, "1");
    assert_eq!(new[0].fields[1].value, "3");
}

#[test]
fn reconnect_preserves_dirty_base_and_updates_neighbour() {
    let form = |a: &str, b: &str, rev: &str| {
        vec![Component {
            id: "test".into(),
            fields: [("a", a), ("b", b)]
                .into_iter()
                .map(|(name, val)| Field {
                    name: name.into(),
                    label: name.into(),
                    value: val.into(),
                    revision: rev.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }]
    };
    let old = form("3", "5", "1");
    let mut new = form("13", "19", "2");
    let (reset, notice) = sync(&old, &mut new, |key| {
        Some(if key == "test/a" { "11" } else { "5" }.into())
    });
    assert_eq!(reset, ["test/b"]);
    assert!(notice.unwrap().contains("a — 13"));
    assert_eq!(new[0].fields[0].revision, "1");
    assert_eq!(new[0].fields[1].value, "19");
    let mut next = form("11", "19", "3");
    let (reset, notice) = sync(&new, &mut next, |key| {
        Some(if key == "test/a" { "11" } else { "19" }.into())
    });
    assert!(reset.is_empty() && notice.is_none());
    assert_eq!(next[0].fields[0].revision, "3");
}
