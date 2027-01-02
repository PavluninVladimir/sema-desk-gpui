use super::*;
use gpui_kit::component::input::InputEvent;
use std::path::PathBuf;
mod branches;
mod editor;
mod network;
mod profiles;
mod projects;
mod sidebar;
use sidebar::entry;
mod usage;
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Code {
    pub(super) open: bool,
    pub(super) all_projects: bool,
    projects: Vec<String>,
    draft: Option<projects::Draft>,
    labels: HashMap<String, projects::RepoLabel>,
    map: Map,
    focus: usize,
    folder: String,
    search: Option<Entity<InputState>>,
    busy: bool,
    error: String,
    ticket: u64,
    profiles: bool,
    pending_profiles: Option<Vec<String>>,
    pending_primary_profile: Option<String>,
    pending_history_import: Option<bool>,
    source: Option<editor::Source>,
    reading_source: bool,

    offset: usize,
    net: network::Network,
    links: HashMap<String, String>,
    bind: bool,
    targets: Vec<(String, String)>,
    local: bool,
    usage: Option<Result<usage::Usage, String>>,
    show_usage: bool,
    branches_open: bool,
    cached: bool,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Map {
    #[serde(default)]
    git: branches::Branches,
    #[serde(default)]
    root: String,
    #[serde(default)]
    direct: String,
    #[serde(default)]
    effective: String,
    #[serde(default)]
    selection_supported: bool,
    #[serde(default)]
    history_import: bool,
    direct_profiles: Option<Vec<String>>,
    effective_profiles: Option<Vec<String>>,
    name: String,
    #[serde(default)]
    choices: Vec<Choice>,
    files: Vec<String>,
    nodes: Vec<Node>,
    limited: bool,
    #[serde(skip)]
    incoming: Vec<Vec<usize>>,
}
#[derive(Deserialize)]
struct Choice {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Local", default)]
    local: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Node {
    name: String,
    file: String,
    line: usize,
    out: Vec<usize>,
}

struct ProfileUpdate {
    route: String,
    history_import: Option<bool>,
}

fn agent(root: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    agent_with_input(root, args, None)
}

fn agent_with_input(root: &str, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use std::{io::Write, process::Stdio};

    let exe = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".local/bin/semaagent");
    let mut child = std::process::Command::new(exe)
        .arg("-code-project")
        .arg(root)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Установите Сёма Агент для работы с кодом".to_owned())?;
    let written = input.map(|bytes| child.stdin.take().unwrap().write_all(bytes));
    let output = child
        .wait_with_output()
        .map_err(|_| "Не удалось получить ответ Сёма Агента".to_owned())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()
            .unwrap_or("Не удалось открыть проект")
            .chars()
            .take(240)
            .collect());
    }
    if written.is_some_and(|result| result.is_err()) {
        return Err("Не удалось передать изменения Сёма Агенту".into());
    }
    Ok(output.stdout)
}
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn caption(label: &str) -> Div {
    text(label, 12., pal::MUTED).font_weight(FontWeight::SEMIBOLD)
}
fn row(id: String, label: &str, selected: bool) -> Button {
    Button::new(eid(id))
        .ghost()
        .w_full()
        .h(px(31.))
        .justify_start()
        .selected(selected)
        .tooltip(s(label))
        .accessibility_label(s(label))
        .child(
            text(label, 13., if selected { pal::ACCENT } else { pal::TEXT })
                .min_w_0()
                .truncate(),
        )
}
impl Map {
    fn card(&self, i: usize) -> Option<String> {
        let node = self.nodes.get(i)?;
        let mut body = format!("Символ в коде «{}»\n{}:{}", node.name, node.file, node.line);
        if body.len() > 1200 {
            let mut end = 1197;
            while !body.is_char_boundary(end) {
                end -= 1
            }
            body.truncate(end);
            body.push_str("…");
            return Some(body);
        }
        let mut seen = HashSet::from([i]);
        for (dir, edges) in [
            ("Возможные ссылки из этого фрагмента", &node.out),
            ("Где может упоминаться этот символ", &self.incoming[i]),
        ] {
            let mut first = true;
            for &j in edges.iter().take(8) {
                if !seen.insert(j) {
                    continue;
                }
                let n = &self.nodes[j];
                let heading = if first {
                    format!("\n{dir}")
                } else {
                    String::new()
                };
                let line = format!("{heading}\n• {} {}:{}", n.name, n.file, n.line);
                if body.len() + line.len() <= 1200 {
                    first = false;
                    body.push_str(&line)
                }
            }
        }
        Some(body)
    }
    fn prepare(&mut self) -> usize {
        self.incoming = vec![vec![]; self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            for &j in &n.out {
                if let Some(v) = self.incoming.get_mut(j) {
                    v.push(i)
                }
            }
        }
        (0..self.nodes.len())
            .max_by_key(|&i| {
                let a = self.incoming[i].len().min(5);
                let b = self.nodes[i].out.len().min(5);
                (
                    a.min(b),
                    a + b,
                    !self.nodes[i].file.contains("test"),
                    usize::MAX - i,
                )
            })
            .unwrap_or(0)
    }
}
impl Desk {
    pub(super) fn open_project_code(
        &mut self,
        path: Option<String>,
        all_projects: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_local_secrets(cx);
        self.openspec.open = false;
        self.code.open = true;
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        if self.code_preserve_source(cx) {
            self.code.bind = false;
            self.code.profiles = false;
            return;
        }
        self.code.all_projects = all_projects;
        self.code.bind = false;
        self.code.profiles = false;
        self.code.source = None;
        if self.code.open {
            self.code_targets(cx);
            if self.code.search.is_none() {
                let input =
                    cx.new(|cx| InputState::new(win, cx).placeholder("Символ, файл или /путь"));
                cx.subscribe(&input, |this, field, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        let path = field.read(cx).value().trim().to_owned();
                        if PathBuf::from(&path).is_absolute() {
                            this.load_code(path, None, cx)
                        }
                    }
                    if matches!(ev, InputEvent::Change) {
                        this.code.offset = 0;
                        cx.notify()
                    }
                })
                .detach();
                self.code.search = Some(input);
            }
        }
        self.code.branches_open = false;
        self.code.reading_source = false;
        self.code.ticket += 1;
        self.code.map = Map::default();
        self.code.net = Default::default();
        self.code.folder.clear();
        self.code.show_usage = false;
        self.code.busy = false;
        self.code.error.clear();
        if let Some(input) = self.code.search.clone() {
            input.update(cx, |field, cx| field.set_value("", win, cx));
        }
        if let Some(path) = path {
            self.load_code(path, None, cx)
        }
        cx.notify()
    }
    fn pick_code(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Открыть проект".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut p))) = pick.await
                && let Some(path) = p.pop()
            {
                let _ = this.update(cx, |v, cx| {
                    v.load_code(path.to_string_lossy().to_string(), None, cx)
                });
            }
        })
        .detach()
    }
    fn load_code(&mut self, path: String, choice: Option<ProfileUpdate>, cx: &mut Context<Self>) {
        if self.code_preserve_source(cx) {
            return;
        }
        self.code.branches_open = false;
        self.code.reading_source = false;
        self.code.ticket += 1;
        let ticket = self.code.ticket;
        self.code.bind = false;
        self.code.profiles = false;
        self.code.busy = true;
        self.code.pending_profiles = None;
        self.code.pending_primary_profile = None;
        self.code.pending_history_import = None;
        self.code.error.clear();
        let old = self.code.map.direct.clone();
        let client = self.client.clone();
        let job = cx.background_executor().spawn(async move {
            if let Some(update) = &choice {
                let mut args = vec![
                    "-code-profile",
                    update.route.as_str(),
                    "-code-expected",
                    &old,
                ];
                if let Some(import) = update.history_import {
                    args.push(if import {
                        "-code-history=import"
                    } else {
                        "-code-history=off"
                    });
                }
                agent(&path, &args)?;
            }
            let (mut map, cached): (Map, bool) = match agent(&path, &["-code-map"]) {
                Ok(raw) => (
                    serde_json::from_slice(&raw)
                        .map_err(|_| "Обновите Сёма Агент для просмотра графа".to_owned())?,
                    false,
                ),
                Err(error) if choice.is_none() => {
                    let mut map: Map = client
                        .ok_or_else(|| error.clone())?
                        .cached_code(&path, None)
                        .map_err(|_| error)?;
                    map.root = path.clone();
                    (map, true)
                }
                Err(error) => return Err(error),
            };
            let focus = map.prepare();
            let folder = std::fs::canonicalize(&path)
                .ok()
                .and_then(|p| {
                    p.strip_prefix(&map.root)
                        .ok()
                        .map(|x| x.to_string_lossy().to_string())
                })
                .unwrap_or_default();
            Ok::<_, String>((map, focus, folder, cached))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let v = &mut desk.code;
                if v.ticket != ticket {
                    return;
                }
                v.busy = false;
                match result {
                    Err(e) => v.error = e,
                    Ok((map, focus, folder, cached)) => {
                        v.cached = cached;
                        if !cached {
                            v.projects.retain(|p| p != &map.root);
                            v.projects.insert(0, map.root.clone());
                            if crate::link::save_value(
                                &desk.profile.data,
                                "codeProjects",
                                serde_json::json!(&v.projects),
                            )
                            .is_err()
                            {
                                v.error = "Не удалось сохранить список проектов".into()
                            }
                        }
                        v.show_usage = false;
                        v.usage = None;
                        v.map = map;
                        v.focus = focus;
                        v.net.reset(&v.map, focus, v.local);
                        v.source = None;

                        v.offset = 0;
                        if !folder.is_empty() {
                            desk.code_folder(folder, cx)
                        } else {
                            v.folder.clear()
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn code_focus(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.code_preserve_source(cx) {
            return;
        }
        self.code_cancel_read();
        let v = &mut self.code;
        if i >= v.map.nodes.len() {
            return;
        }
        v.bind = false;
        v.focus = i;
        v.offset = 0;
        if v.local || !v.net.contains(i) {
            v.net.reset(&v.map, i, v.local)
        };
        v.source = None;
        v.profiles = false;
        cx.notify()
    }
    fn code_targets(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let job = cx
            .background_executor()
            .spawn(async move { client.screen("tasks:personal", "", None) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(Fetched::Changed(doc, _)) => {
                        v.code.targets = today::project_rows(&doc)
                            .map(|p| (p.id.clone(), p.title.clone()))
                            .collect()
                    }
                    _ => v.code.error = "Проекты Сёмы недоступны. Проверьте подключение.".into(),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn code_bind(&mut self, key: String, target: Option<String>, cx: &mut Context<Self>) {
        let v = &mut self.code;
        let mut next = v.links.clone();
        if let Some(id) = target {
            next.insert(key, id);
        } else {
            next.remove(&key);
        }
        if crate::link::save_value(
            &self.profile.data,
            "codeFolderProjects",
            serde_json::json!(&next),
        )
        .is_ok()
        {
            v.links = next;
            v.bind = false;
            v.error.clear()
        } else {
            v.error = "Не удалось сохранить привязку".into()
        }
        cx.notify()
    }
    fn code_folder(&mut self, path: String, cx: &mut Context<Self>) {
        if self.code_preserve_source(cx) {
            return;
        }
        self.code_cancel_read();
        let v = &mut self.code;
        v.folder = path;
        v.bind = false;
        v.source = None;
        v.profiles = false;
        v.offset = 0;
        let prefix = v.prefix();
        if let Some(i) = v
            .map
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.file.starts_with(&prefix))
            .max_by_key(|(i, n)| n.out.len().min(10) + v.map.incoming[*i].len().min(10))
            .map(|(i, _)| i)
        {
            v.focus = i;
            v.net.reset(&v.map, i, v.local);
        } else {
            v.focus = v.map.nodes.len();
            v.net.reset(&v.map, v.focus, v.local)
        }
        cx.notify()
    }
    fn code_side(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let mut list = v_flex()
            .id("code-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(2.));
        let side = v_flex()
            .h_full()
            .flex_none()
            .w(px(250.))
            .p(px(12.))
            .gap(px(12.))
            .border_r_1()
            .border_color(c(pal::BORDER))
            .child(self.code_tree_top(cx));
        if v.map.root.is_empty() {
            return side.into_any_element();
        }
        let side = if v.cached {
            side.child(caption("Локальная копия").px(px(10.)).py(px(6.)))
        } else {
            side.child(self.branch_control(cx))
        };
        if v.branches_open {
            return side
                .child(self.branch_list())
                .child(self.code_tree_settings(cx))
                .into_any_element();
        }
        let side = side.when_some(v.search.as_ref(), |d, input| d.child(Input::new(input)));
        let prefix = v.prefix();
        let depth = v.folder.split('/').filter(|x| !x.is_empty()).count();
        let inset = depth.min(4) as f32 * 13.;
        list = list.child(caption("ФАЙЛЫ").mb(px(5.)).ml(px(8.)));
        if depth > 0 {
            list = list.child(
                entry(
                    "repo-root".into(),
                    &v.repo_label(&v.map.root),
                    "icons/arrow-up.svg",
                    false,
                    0.,
                )
                .on_click(cx.listener(|this, _, _, cx| this.code_folder(String::new(), cx))),
            );
            let mut path = String::new();
            for (i, name) in v.folder.split('/').enumerate() {
                if i > 0 {
                    path.push('/')
                }
                path.push_str(name);
                let dir = path.clone();
                list = list.child(
                    entry(
                        format!("parent-{i}"),
                        name,
                        "icons/folder-open.svg",
                        i + 1 == depth,
                        i.min(4) as f32 * 13.,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.code_folder(dir.clone(), cx))),
                );
            }
        }
        let query = v
            .search
            .as_ref()
            .map(|q| q.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let query = if query.starts_with('/') {
            String::new()
        } else {
            query
        };
        if !query.is_empty() {
            list = list.child(caption("СИМВОЛЫ"));
            for (i, n) in v
                .map
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.name.to_lowercase().contains(&query))
                .take(40)
            {
                list = list.child(
                    entry(
                        format!("symbol-{i}"),
                        &n.name,
                        "icons/braces.svg",
                        i == v.focus,
                        0.,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.code_focus(i, cx))),
                );
            }
        } else {
            let folders: std::collections::BTreeSet<_> = v
                .map
                .files
                .iter()
                .filter_map(|f| f.strip_prefix(&prefix)?.split_once('/').map(|p| p.0))
                .collect();
            for (i, name) in folders.iter().enumerate() {
                let path = format!("{prefix}{name}");
                let linked = v.links.contains_key(&format!("{}/{}", v.map.root, path));
                list = list.child(
                    entry(
                        format!("folder-{i}"),
                        name,
                        if linked {
                            "icons/folder-git.svg"
                        } else {
                            "icons/folder.svg"
                        },
                        false,
                        inset,
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.code_folder(path.clone(), cx)),
                    ),
                );
            }
        }
        if !query.is_empty() {
            list = list.child(caption("ФАЙЛЫ").mt(px(8.)));
        }
        let files: Vec<_> = v
            .map
            .files
            .iter()
            .filter(|f| {
                if query.is_empty() {
                    f.strip_prefix(&prefix).is_some_and(|p| !p.contains('/'))
                } else {
                    f.to_lowercase().contains(&query)
                }
            })
            .collect();
        for (i, file) in files.iter().skip(v.offset).take(100).enumerate() {
            let path = (*file).clone();
            list = list.child(
                entry(
                    format!("file-{i}"),
                    leaf(file),
                    if editor::is_markdown(file) {
                        "icons/file-text.svg"
                    } else {
                        "icons/file-code.svg"
                    },
                    v.source.as_ref().is_some_and(|x| x.file == path),
                    inset,
                )
                .on_click(
                    cx.listener(move |this, _, win, cx| this.read_code(path.clone(), 1, win, cx)),
                ),
            );
        }
        if v.offset > 0 {
            list = list.child(
                row("prev-files".into(), "← Назад", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.code.offset = this.code.offset.saturating_sub(100);
                        cx.notify()
                    },
                )),
            )
        }
        if files.len() > v.offset + 100 {
            list = list.child(
                row("more-files".into(), "Дальше →", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.code.offset += 100;
                        cx.notify()
                    },
                )),
            )
        }
        side.child(list)
            .child(self.code_tree_settings(cx))
            .into_any_element()
    }
    fn code_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let mut body = v_flex()
            .id("code-panel")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(20.))
            .gap(px(8.));
        if v.bind {
            let key = v.key();
            body = body
                .child(caption("ПРОЕКТ СЁМЫ"))
                .child(text(&key, 15., pal::TEXT))
                .child(caption(
                    "Привязка действует только для этой папки. Права агента не меняются.",
                ));
            for (i, (id, name)) in v.targets.iter().enumerate() {
                let key = key.clone();
                let id = id.clone();
                body = body.child(
                    row(format!("target-{i}"), name, v.links.get(&key) == Some(&id)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.code_bind(key.clone(), Some(id.clone()), cx)
                        }),
                    ),
                );
            }
            if let Some(id) = v.links.get(&key) {
                let id = id.clone();
                body = body
                    .child(
                        row("open-target".into(), "Открыть проект", false).on_click(
                            cx.listener(move |this, _, _, cx| this.navigate(id.clone(), cx)),
                        ),
                    )
                    .child(row("unbind".into(), "Снять привязку", false).on_click(
                        cx.listener(move |this, _, _, cx| this.code_bind(key.clone(), None, cx)),
                    ));
            }
            return body
                .child(
                    row("new-target".into(), "+ Создать проект", false).on_click(cx.listener(
                        |this, _, _, cx| this.navigate("tasks:personal~project".into(), cx),
                    )),
                )
                .into_any_element();
        }
        if v.profiles {
            return self.profile_picker(cx);
        }
        if let Some(src) = &v.source {
            return self.code_editor(src, cx);
        }
        if v.map.root.is_empty() {
            return body
                .child(text("Откройте локальный Git-репозиторий", 20., pal::TEXT))
                .child(caption(
                    "Выберите папку, чтобы увидеть файлы и связи между символами.",
                ))
                .child(
                    Button::new("pick-root")
                        .label("Выбрать папку")
                        .on_click(cx.listener(|this, _, _, cx| this.pick_code(cx))),
                )
                .into_any_element();
        }
        let Some(n) = v.map.nodes.get(v.focus) else {
            return body
                .child(caption("Символы не найдены. Файлы доступны слева."))
                .into_any_element();
        };
        let file = n.file.clone();
        let line = n.line;
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.graph_surface(cx))
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(c(pal::BORDER))
                    .p(px(14.))
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(text(&format!("Символ «{}»", n.name), 16., pal::TEXT).truncate())
                            .child(
                                caption(&format!(
                                    "{}:{}  ·  Возможные связи · исходящих {} · входящих {}",
                                    n.file,
                                    line,
                                    n.out.len(),
                                    v.map.incoming[v.focus].len()
                                ))
                                .truncate(),
                            ),
                    )
                    .child(
                        Button::new("compact-code")
                            .ghost()
                            .label("Копировать связи")
                            .tooltip("Скопировать адрес и ближайшие упоминания до 1 200 байт")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(card) = this.code.map.card(this.code.focus) {
                                    cx.write_to_clipboard(ClipboardItem::new_string(card))
                                }
                            })),
                    )
                    .child(
                        Button::new("open-symbol")
                            .label("Открыть файл")
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.read_code(file.clone(), line, win, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
    fn code_back_to_graph(&self, cx: &mut Context<Self>) -> Button {
        Button::new("back-graph")
            .small()
            .ghost()
            .icon(Icon::default().path("icons/arrow-left.svg"))
            .tooltip("К графу кода")
            .accessibility_label("К графу кода")
            .on_click(cx.listener(|this, _, _, cx| {
                if this.code_preserve_source(cx) {
                    return;
                }
                this.code_cancel_read();
                let v = &mut this.code;
                v.source = None;
                v.bind = false;
                v.profiles = false;
                cx.notify()
            }))
    }

    pub(super) fn code_view(
        &self,
        doc: &dsl::Document,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let v = &self.code;
        let mut bar = h_flex()
            .gap(px(6.))
            .p(px(12.))
            .border_b_1()
            .border_color(c(pal::BORDER));
        if v.profiles || v.bind {
            bar = bar.child(self.code_back_to_graph(cx));
        } else {
            bar = bar.child(
                text(
                    if v.map.root.is_empty() {
                        "Граф кода"
                    } else {
                        v.repo_name(&v.map.root)
                    },
                    17.,
                    pal::TEXT,
                )
                .font_weight(FontWeight::SEMIBOLD),
            );
            if !v.map.root.is_empty() {
                let path = v.map.root.clone();
                bar = bar
                    .child(
                        caption(&format!(
                            "{} символов{}",
                            v.map.nodes.len(),
                            if v.map.limited {
                                " · частично"
                            } else {
                                ""
                            }
                        ))
                        .flex_1()
                        .truncate(),
                    )
                    .child(
                        Button::new("code-usage")
                            .label("Расход")
                            .ghost()
                            .selected(v.show_usage)
                            .tooltip("Расход и экономия токенов")
                            .on_click(cx.listener(|this, _, _, cx| this.usage_toggle(cx))),
                    )
                    .child(
                        Button::new("scope")
                            .ghost()
                            .label(if v.local {
                                "Все связи"
                            } else {
                                "Соседи"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let v = &mut this.code;
                                v.local = !v.local;
                                v.net.reset(&v.map, v.focus, v.local);
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("fit")
                            .ghost()
                            .label("В центр")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let v = &mut this.code;
                                v.net.reset(&v.map, v.focus, v.local);
                                cx.notify()
                            })),
                    )
                    .child(Button::new("rescan").ghost().label("Обновить").on_click(
                        cx.listener(move |this, _, _, cx| this.load_code(path.clone(), None, cx)),
                    ));
            }
        }
        let menu = (width >= px(1160.)).then_some(self.sidebar_visible);
        let tabs = if v.all_projects {
            None
        } else {
            self.workspace_tabs(doc, cx)
        };
        h_flex()
            .size_full()
            .child(self.rail(doc, menu, false, cx))
            .when(menu == Some(true), |d| {
                d.child(self.workspace_navigation(doc, cx))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when_some(tabs, |el, tabs| {
                        el.child(div().flex_none().px(px(24.)).pt(px(12.)).child(tabs))
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(self.code_side(cx))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .when(v.source.is_none() || v.profiles || v.bind, |d| {
                                        d.child(bar)
                                    })
                                    .when(v.show_usage && !v.profiles && !v.bind, |d| {
                                        d.child(self.usage_panel())
                                    })
                                    .when(v.busy, |d| d.child(caption("Загрузка…").m(px(10.))))
                                    .when(!v.error.is_empty(), |d| {
                                        d.child(text(&v.error, 14., pal::TEXT).m(px(10.)))
                                    })
                                    .child(self.code_body(cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}
impl Code {
    fn prefix(&self) -> String {
        if self.folder.is_empty() {
            String::new()
        } else {
            format!("{}/", self.folder)
        }
    }
    fn key(&self) -> String {
        if self.folder.is_empty() {
            self.map.root.clone()
        } else {
            format!("{}/{}", self.map.root, self.folder)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Code, Map, Node, network};
    #[test]
    fn nested_links_are_distinct_and_persistent() {
        let mut v = Code::default();
        v.map.root = "/repo".into();
        let root = v.key();
        v.folder = "src/a".into();
        let key = v.key();
        v.links.insert(key.clone(), "tasks:personal@1".into());
        v.folder = "src/ab".into();
        assert!(!v.links.contains_key(&root));
        assert!(!v.links.contains_key(&v.key()));
        assert_eq!(v.prefix(), "src/ab/");
        let temp = std::env::temp_dir().join(format!("sema-links-{}", std::process::id()));
        crate::link::save_value(&temp, "codeFolderProjects", serde_json::json!(&v.links)).unwrap();
        assert_eq!(
            crate::link::read_value(&temp, "codeFolderProjects").unwrap()[&key],
            "tasks:personal@1"
        );
        std::fs::remove_file(temp.join("desk.json")).unwrap();
        std::fs::remove_dir(temp).unwrap();
    }
    #[test]
    fn graph_resets_and_local_view_excludes_distant_nodes() {
        let mut map = Map::default();
        for i in 0..5 {
            map.nodes.push(Node {
                name: i.to_string(),
                file: "main.go".into(),
                line: i + 1,
                out: if i < 4 { vec![i + 1] } else { vec![] },
            })
        }
        map.prepare();
        assert!(map.card(1).unwrap().contains("main.go:3"));
        map.nodes[1].name = "unavailable".into();
        let card = map.card(1).unwrap();
        assert!(card.starts_with("Символ в коде «unavailable»"));
        assert!(card.contains("Где может упоминаться") && card.len() <= 1200);
        let mut net = network::Network::default();
        net.reset(&map, 1, false);
        assert!(net.contains(4));
        net.reset(&map, 1, true);
        assert!(!net.contains(4));
        assert!(net.contains(0) && net.contains(2));
        net.reset(&Map::default(), 0, true);
        assert!(!net.contains(1));
    }
}
