use super::*;

#[derive(Clone, Deserialize, serde::Serialize)]
pub(super) struct RepoLabel {
    name: String,
    order: u16,
    #[serde(default)]
    pub(super) part: String,
    #[serde(default)]
    kind: String,
}
impl Code {
    pub(super) fn repo_name<'a>(&'a self, path: &'a str) -> &'a str {
        self.labels
            .get(path)
            .map(|r| r.name.as_str())
            .unwrap_or_else(|| leaf(path))
    }
    pub(super) fn repo_label(&self, path: &str) -> String {
        match self.labels.get(path) {
            Some(r) if !r.part.is_empty() => format!("{} · {}", r.name, r.part),
            _ => self.repo_name(path).to_owned(),
        }
    }
    pub(super) fn order(&self, path: &str) -> u16 {
        self.labels.get(path).map_or(u16::MAX, |r| r.order)
    }
    pub(super) fn repo_icon(&self, path: &str) -> &'static str {
        match self.labels.get(path).map(|r| r.kind.as_str()) {
            Some("server") => "icons/server.svg",
            Some("desktop") => "icons/monitor.svg",
            Some("agent") => "icons/bot.svg",
            Some("folder") => "icons/folder.svg",
            Some("wiki") => "icons/book-open.svg",
            _ => "icons/git-branch.svg",
        }
    }

    pub(in crate::view) fn from_space(dir: &std::path::Path) -> Self {
        Self {
            labels: std::fs::read(dir.join("code-labels.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            links: crate::link::read_value(dir, "codeFolderProjects")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            projects: crate::link::read_value(dir, "codeProjects")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            ..Default::default()
        }
    }
    pub(in crate::view) fn all_paths(&self) -> Vec<String> {
        let mut paths: Vec<_> = self
            .projects
            .iter()
            .chain(self.links.keys())
            .cloned()
            .collect();
        paths.sort();
        paths.dedup();
        paths.sort_by_key(|p| {
            (
                self.links.get(p).is_none(),
                self.links.get(p).cloned(),
                self.order(p),
            )
        });
        paths
    }
    pub(in crate::view) fn open_spec_links(&self) -> Vec<(String, String)> {
        let mut paths: Vec<_> = self.links.iter().map(|(path, project)| (path.clone(), project.clone())).collect();
        paths.sort_by_key(|(path, project)| (project.clone(), self.order(path), path.clone()));
        paths
    }

    pub(in crate::view) fn open_spec_repo_label(&self, path: &str) -> String {
        self.repo_label(path)
    }

    pub(in crate::view) fn linked_paths(&self, screen: &str) -> Vec<String> {
        let Some((section, key)) = screen.split_once('@') else {
            return vec![];
        };
        if key.is_empty() || !section.starts_with("tasks:personal") {
            return vec![];
        }
        let mut paths: Vec<_> = self
            .links
            .iter()
            .filter(|(_, target)| target.strip_prefix("tasks:personal@") == Some(key))
            .map(|(path, _)| path.clone())
            .collect();
        paths.sort();
        paths.sort_by_key(|p| self.order(p));
        paths
    }
}
#[cfg(test)]
mod tests {
    use super::Code;
    #[test]
    fn label_edit_keeps_paths_links_and_child() {
        let path = std::env::temp_dir().join(format!("desk-label-test-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let mut v = Code::default();
        for p in ["/demo", "/menu"] {
            v.links.insert(p.into(), "tasks:personal@1".into());
        }
        let file = path.join("code-labels.json");
        std::fs::write(
            &file,
            r#"{"/demo":{"name":"Old","order":1},"/menu":{"name":"Old","part":"Menu","order":2}}"#,
        )
        .unwrap();
        v.save_label(&path, "/demo", "New", "desktop").unwrap();
        v.save_label(&path, "/menu", "Status", "folder").unwrap();
        let read = Code::from_space(&path);
        assert_eq!(read.repo_label("/menu"), "New · Status");
        assert_eq!(read.repo_icon("/demo"), "icons/monitor.svg");
        assert_eq!(
            v.linked_paths("tasks:personal~hub:summary@1"),
            ["/demo", "/menu"]
        );
        std::fs::write(&file, "broken").unwrap();
        assert!(v.save_label(&path, "/demo", "Bad", "agent").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "broken");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
    #[test]
    fn labels_are_scoped_to_exact_paths() {
        let mut v = Code::default();
        v.labels = serde_json::from_str(
            r#"{"/a/menu":{"name":"Сёма Агент","part":"Меню macOS","order":4}}"#,
        )
        .unwrap();
        assert_eq!(v.repo_label("/a/menu"), "Сёма Агент · Меню macOS");
        assert_eq!(v.repo_label("/b/menu"), "menu");
    }
    #[test]
    fn project_views_share_only_their_own_links() {
        let mut v = Code::default();
        for p in ["a", "b", "b/sub"] {
            v.links.insert(p.into(), "tasks:personal@A".into());
        }
        v.links.insert("c".into(), "tasks:personal@AB".into());
        for section in ["wiki", "hub:summary"] {
            assert_eq!(
                v.linked_paths(&format!("tasks:personal~{section}@A")),
                ["a", "b", "b/sub"]
            )
        }
        assert!(v.linked_paths("tasks:personal~wiki").is_empty());
        v.projects = vec!["a".into(), "free".into()];
        assert_eq!(v.all_paths(), ["a", "b", "b/sub", "c", "free"]);
    }
}

pub(super) struct Draft {
    path: String,
    name: Entity<InputState>,
    kind: String,
    error: String,
}
const ICONS: [(&str, &str, &str); 6] = [
    ("git", "Репозиторий", "icons/git-branch.svg"),
    ("server", "Сервер", "icons/server.svg"),
    ("desktop", "Компьютер", "icons/monitor.svg"),
    ("agent", "Агент", "icons/bot.svg"),
    ("folder", "Папка", "icons/folder.svg"),
    ("wiki", "Книга", "icons/book-open.svg"),
];
impl Code {
    fn save_label(
        &mut self,
        dir: &std::path::Path,
        path: &str,
        name: &str,
        kind: &str,
    ) -> std::io::Result<()> {
        use std::fs;
        let file = dir.join("code-labels.json");
        let mut labels: HashMap<String, RepoLabel> = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e),
        };
        let current = labels.entry(path.to_owned()).or_insert_with(|| RepoLabel {
            name: leaf(path).into(),
            part: String::new(),
            kind: String::new(),
            order: u16::MAX,
        });
        current.kind = kind.into();
        if current.part.is_empty() {
            let prev = std::mem::replace(&mut current.name, name.into());
            for (p, l) in &mut labels {
                if !l.part.is_empty() && l.name == prev && self.links.get(p) == self.links.get(path)
                {
                    l.name = name.into();
                }
            }
        } else {
            current.part = name.into();
        }
        let tmp = dir.join(format!(".code-labels-{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec_pretty(&labels)?)?;
        fs::rename(tmp, file)?;
        self.labels = labels;
        Ok(())
    }
}
impl Desk {
    pub(in crate::view) fn repo_settings(
        &self,
        screen: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !screen.starts_with("tasks:personal~hub:summary@") {
            return None;
        }
        let paths = self.code.linked_paths(screen);
        if paths.is_empty() {
            return None;
        }
        let open = self.more.contains("project-icons");
        let mut col = v_flex().gap(px(8.)).child(
            h_flex().child(
                Button::new("repo-settings")
                    .ghost()
                    .icon(Icon::default().path(if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    }))
                    .label("Названия и значки репозиториев")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.more.remove("project-icons") {
                            this.more.insert("project-icons".into());
                        }
                        this.code.draft = None;
                        cx.notify()
                    })),
            ),
        );
        if open {
            col = col.child(text(
                "Только на этом компьютере. Папки и адреса Git останутся прежними.",
                13.,
                pal::MUTED,
            ));
            for (i, p) in paths.into_iter().enumerate() {
                let label = self.code.repo_label(&p);
                let path = p.clone();
                let mut line = h_flex()
                    .gap(px(8.))
                    .child(Icon::default().path(self.code.repo_icon(&p)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(text(&label, 14., pal::TEXT))
                            .child(text(&p, 12., pal::MUTED).truncate()),
                    );
                if let Some(d) = self.code.draft.as_ref().filter(|d| d.path == p) {
                    col = col.child(line).child(Input::new(&d.name));
                    let mut opts = h_flex().flex_wrap().gap(px(5.));
                    for (kind, title, icon) in ICONS {
                        opts = opts.child(
                            Button::new(eid(format!("repo-icon-{kind}")))
                                .ghost()
                                .selected(d.kind == kind)
                                .icon(Icon::default().path(icon))
                                .tooltip(title)
                                .accessibility_label(title)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(d) = this.code.draft.as_mut() {
                                        d.kind = kind.into();
                                    }
                                    cx.notify()
                                })),
                        );
                    }
                    col = col.child(
                        opts.child(Button::new("save-label").label("Сохранить").on_click(
                            cx.listener(|this, _, _, cx| {
                                let Some(d) = this.code.draft.as_ref() else {
                                    return;
                                };
                                let (p, name, k) = (
                                    d.path.clone(),
                                    d.name.read(cx).value().trim().to_owned(),
                                    d.kind.clone(),
                                );
                                let error = if name.is_empty() || name.chars().count() > 80 {
                                    "Введите название от 1 до 80 символов"
                                } else if this
                                    .code
                                    .save_label(&this.profile.data, &p, &name, &k)
                                    .is_err()
                                {
                                    "Не удалось сохранить название и значок"
                                } else {
                                    this.code.draft = None;
                                    cx.notify();
                                    return;
                                };
                                if let Some(d) = this.code.draft.as_mut() {
                                    d.error = error.into();
                                }
                                cx.notify()
                            }),
                        ))
                        .child(
                            Button::new("cancel-label")
                                .ghost()
                                .label("Отменить")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.code.draft = None;
                                    cx.notify()
                                })),
                        ),
                    );
                    if !d.error.is_empty() {
                        col = col.child(text(&d.error, 13., pal::TEXT));
                    }
                } else {
                    line = line.child(
                        Button::new(eid(format!("edit-repo-{i}")))
                            .ghost()
                            .label("Изменить")
                            .accessibility_label(s(&format!("Изменить {label}")))
                            .on_click(cx.listener(move |this, _, win, cx| {
                                let l = this.code.labels.get(&path);
                                let value = l
                                    .map(|r| {
                                        if r.part.is_empty() {
                                            r.name.clone()
                                        } else {
                                            r.part.clone()
                                        }
                                    })
                                    .unwrap_or_else(|| leaf(&path).to_owned());
                                this.code.draft = Some(Draft {
                                    path: path.clone(),
                                    name: cx
                                        .new(|cx| InputState::new(win, cx).default_value(value)),
                                    kind: l.map(|r| r.kind.clone()).unwrap_or_else(|| "git".into()),
                                    error: String::new(),
                                });
                                cx.notify()
                            })),
                    );
                    col = col.child(line);
                }
            }
        }
        Some(col.into_any_element())
    }
}
