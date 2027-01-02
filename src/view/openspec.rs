use super::*;

mod batch;
mod board;
mod board_filters;
mod board_moves;
mod create;
mod location;
mod review;
use gpui_kit::component::input::InputEvent;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) const PROJECT_TAB: &str = "local:project-openspec";
pub(super) const ALL: &str = "local:openspec";
const PAGE: usize = 50;
type RowKey = (String, String, String, String);

fn page_offset(len: usize, offset: usize) -> usize {
    offset.min(len.saturating_sub(1) / PAGE * PAGE)
}

#[derive(Default)]
pub(super) struct OpenSpec {
    pub(super) open: bool,
    pub(super) all_projects: bool,
    ticket: u64,
    busy: bool,
    board: board::State,
    board_filters: board_filters::State,
    move_confirmation: Option<board_moves::PendingMove>,
    batch_selection: HashSet<RowKey>,
    batch_confirmation: Option<batch::Confirmation>,
    batch_feedback: Option<Entity<TextareaState>>,
    batch_report: Option<batch::Report>,
    batch_progress: Option<batch::Progress>,
    filter: Filter,
    selected: Option<RowKey>,
    selected_task: Option<String>,
    items: Vec<Row>,
    problems: Vec<String>,
    no_paths: bool,
    feedback: Option<Entity<InputState>>,
    confirm_stop: bool,
    walkthrough: Option<(RowKey, usize)>,
    history: Option<RowKey>,
    file_error: Option<(RowKey, &'static str)>,
    search: Option<Entity<InputState>>,
    offset: usize,
    available: Vec<Source>,
    draft: Option<create::Draft>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    Decisions,
    Working,
    Review,
    Archive,
    All,
}

impl Filter {
    fn shows(self, item: &Item) -> bool {
        self == Self::All
            || match item.status {
                Status::Open => self == Self::Decisions,
                Status::Queued | Status::Running => self == Self::Working,
                Status::Review => self == Self::Review,
                Status::Done => self == Self::Archive,
            }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Open,
    Queued,
    Running,
    Review,
    Done,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Ждёт решения",
            Self::Queued => "Ждёт исполнителя",
            Self::Running => "В работе",
            Self::Review => "На проверке",
            Self::Done => "Готово",
        }
    }
}

pub(super) fn service_wording(value: &str) -> String {
    use std::sync::LazyLock;
    static DEVICE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(жителями|жителям|жителях|жителей|жителем|жители|жителю|жителя|жителе|житель)\b(?:[ 	]+машины\b)?")
            .unwrap()
    });
    static MAC: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:sema desk|desktop|desk|деск)\b").unwrap());

    let value = value
        .replace("Mac-Desktop", "Сёма на этом Mac")
        .replace("Сёма Деск", "Сёма на Mac")
        .replace("Сёме Деск", "Сёме на Mac")
        .replace("Сёмы Деск", "Сёмы на Mac")
        .replace("Сёмой Деск", "Сёмой на Mac")
        .replace("на Деске", "на Mac")
        .replace("в Деске", "в Сёме на Mac")
        .replace("в Desk", "в Сёме на Mac");
    let value = MAC.replace_all(&value, "Сёма на Mac");
    DEVICE
        .replace_all(&value, |capture: &regex::Captures<'_>| {
            let old = &capture[1];
            let word = match old.to_lowercase().as_str() {
                "жителями" => "устройствами",
                "жителям" => "устройствам",
                "жителях" => "устройствах",
                "жителей" => "устройств",
                "жителем" => "устройством",
                "жители" => "устройства",
                "жителю" => "устройству",
                "жителя" => "устройства",
                "жителе" => "устройстве",
                _ => "устройство",
            };
            if old.starts_with('Ж') {
                format!("У{}", &word['у'.len_utf8()..])
            } else {
                word.into()
            }
        })
        .into_owned()
}

#[derive(Deserialize)]
struct Item {
    id: String,
    root: String,
    change: String,
    number: String,
    title: String,
    #[serde(default)]
    goal: String,
    #[serde(default, rename = "planTitle")]
    plan_title: String,
    #[serde(default)]
    criteria: Vec<String>,
    #[serde(default)]
    decision: String,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    executor: String,
    #[serde(default)]
    history: Vec<String>,
    revision: String,
    status: Status,
    #[serde(default)]
    result: String,
    #[serde(default)]
    evidence: String,
    #[serde(default)]
    stale: bool,
    #[serde(default, rename = "canAccept")]
    can_accept: bool,
    #[serde(default)]
    task: String,
    #[serde(default)]
    feedback: String,
}

#[derive(Clone)]
struct Source {
    repo: String,
    project: String,
    name: String,
    label: String,
}

struct Row {
    source: Source,
    item: Item,
    locations: Vec<location::Location>,
}

impl Row {
    fn matches(&self, query: &[&str]) -> bool {
        if query.is_empty() {
            return true;
        }
        let haystack = format!(
            "{} {} {} {} {} {} {} {}",
            self.source.name,
            self.location_tooltip(),
            self.item.change,
            self.item.number,
            service_wording(&self.item.title),
            service_wording(&self.item.goal),
            service_wording(&self.item.plan_title),
            self.item.root
        )
        .to_lowercase();
        query.iter().all(|word| haystack.contains(word))
    }

    fn has_key(&self, key: &RowKey) -> bool {
        self.source.project == key.0
            && self.item.root == key.1
            && self.item.change == key.2
            && self.item.id == key.3
    }

    fn key(&self) -> RowKey {
        (
            self.source.project.clone(),
            self.item.root.clone(),
            self.item.change.clone(),
            self.item.id.clone(),
        )
    }

    fn merge(&mut self, source: &Source, item: Item) {
        if source.project != self.source.project {
            return;
        }
        let location = location::Location::from(source);
        if !self.locations.contains(&location) {
            self.locations.push(location);
        }
        if self.item.status == Status::Open
            && (item.status != Status::Open || self.item.task.is_empty() && !item.task.is_empty())
        {
            self.source = source.clone();
            self.item = item;
        }
    }
}

#[derive(Serialize)]
struct Request<'a> {
    operation: &'a str,
    repo: &'a str,
    project: &'a str,
    profile: &'a str,
    id: &'a str,
    revision: &'a str,
    #[serde(rename = "expectedStatus", skip_serializing_if = "Option::is_none")]
    expected_status: Option<Status>,
    result: &'a str,
    evidence: &'a str,
    task: &'a str,
}

#[derive(Deserialize)]
struct Response {
    items: Option<Vec<Item>>,
    #[serde(default)]
    error: String,
}

fn request(req: &impl Serialize) -> Result<Vec<Item>, String> {
    let path = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or("Не найдена домашняя папка")?
        .join(".local/bin/semaagent");
    let mut child = Command::new(path)
        .arg("-openspec")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Установите Сёма Агент для работы с Замыслом")?;
    let payload = serde_json::to_vec(req).map_err(|_| "Не удалось подготовить запрос Замысла")?;
    let write = child
        .stdin
        .take()
        .ok_or("Агент не принимает запрос Замысла")?
        .write_all(&payload);
    let output = child
        .wait_with_output()
        .map_err(|_| "Агент не ответил на запрос Замысла")?;
    let response: Response = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Обновите Сёма Агент до версии с поддержкой Замысла")?;
    if !response.error.is_empty() {
        return Err(service_wording(&response.error));
    }
    if write.is_err() || !output.status.success() {
        return Err("Не удалось выполнить запрос Замысла".into());
    }
    Ok(response.items.unwrap_or_default())
}

struct Mutation {
    operation: &'static str,
    note: String,
    source: Source,
    id: String,
    revision: String,
    linked_task: String,
    number: String,
    title: String,
    expected_status: Option<Status>,
}

impl Mutation {
    fn from_row(
        row: &Row,
        operation: &'static str,
        note: String,
        expected_status: Option<Status>,
    ) -> Self {
        Self {
            operation,
            note,
            source: row.source.clone(),
            id: row.item.id.clone(),
            revision: row.item.revision.clone(),
            linked_task: row.item.task.clone(),
            number: row.item.number.clone(),
            title: row.item.title.clone(),
            expected_status,
        }
    }
}

fn mutation_request(req: &Request<'_>) -> Result<Vec<Item>, String> {
    request(req).map_err(|error| {
        if req.expected_status.is_some()
            && error.contains("unknown field")
            && error.contains("expectedStatus")
        {
            "Обновите Сёма Агент для безопасной групповой работы.".into()
        } else {
            error
        }
    })
}

fn link_approval(
    client: &Client,
    project: &str,
    id: &str,
    number: &str,
    title: &str,
) -> Result<String, String> {
    let key = format!("{:x}", Sha256::digest(format!("{project}\0{id}")));
    let title = format!("Замысел · {number} · {title}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect::<String>();
    client
        .openspec_task(project, &key, "link", &title)
        .map_err(|e| e.to_string())
}

fn mutate(
    client: &Client,
    profile: &str,
    mutation: Mutation,
    approval: Option<&batch::Snapshot>,
) -> Result<(Option<Status>, Option<String>), String> {
    let Mutation {
        operation,
        note,
        source,
        id,
        revision,
        linked_task,
        number,
        title,
        expected_status,
    } = mutation;
    client.check_openspec_owner().map_err(|e| e.to_string())?;
    let project = source
        .project
        .strip_prefix("tasks:personal@")
        .ok_or("Привяжите папку к проекту Сёмы")?;
    let mut req = Request {
        operation,
        repo: &source.repo,
        project: &source.project,
        profile: &profile,
        id: &id,
        revision: &revision,
        expected_status,
        result: &note,
        evidence: "",
        task: &linked_task,
    };
    let task;
    if operation == "approve" {
        req.operation = "check";
        let checked = mutation_request(&req)?;
        // check returns the current item before any task is linked. A batch
        // requires its exact confirmed snapshot, even if the status matches.
        if expected_status.is_some()
            && !approval.is_some_and(|snapshot| snapshot.confirmed_approval(&source, &checked))
        {
            return Err("Карточка изменилась после подтверждения.".into());
        }
        task = link_approval(client, project, &id, &number, &title)?;
        client.check_openspec_owner().map_err(|e| e.to_string())?;
        req.operation = operation;
        req.task = &task;
    }
    let outcome = if operation == "finish" {
        Some(Status::Done)
    } else {
        mutation_request(&req)?
            .into_iter()
            .find(|item| item.id == id)
            .map(|item| item.status)
    };
    let finish_error =
        if (operation == "accept" || operation == "finish") && outcome == Some(Status::Done) {
            if let Some(key) = linked_task.strip_prefix("openspec-") {
                client
                    .openspec_task(project, key, "finish", "")
                    .err()
                    .map(|e| format!("Пункт принят. Не удалось завершить связанную задачу · {e}"))
            } else {
                None
            }
        } else {
            None
        };
    Ok((outcome, finish_error))
}

fn sources(
    doc: &dsl::Document,
    links: Vec<(String, String, String)>,
    scoped: Option<&str>,
) -> Vec<Source> {
    let labels: HashMap<_, _> = today::project_rows(doc)
        .filter_map(|project| {
            let (_, key) = project.id.split_once('@')?;
            Some((format!("tasks:personal@{key}"), &project.title))
        })
        .collect();
    links
        .into_iter()
        .filter_map(|(repo, project, label)| {
            if scoped.is_some_and(|key| key != project) {
                return None;
            }
            let name = labels.get(&project)?.to_string();
            Some(Source {
                repo,
                project,
                name,
                label: match label.as_str() {
                    "Desk" | "Деск" | "Sema Desk" | "Сёма Деск" => {
                        service_wording(&label)
                    }
                    _ => label,
                },
            })
        })
        .collect()
}

fn list(sources: Vec<Source>, profile: &str) -> (Vec<Row>, Vec<String>) {
    let mut rows: Vec<Row> = Vec::new();
    let mut seen: HashMap<_, usize> = HashMap::new();
    let mut problems = Vec::new();
    for source in sources {
        match request(&Request {
            operation: "list",
            repo: &source.repo,
            project: &source.project,
            profile,
            id: "",
            revision: "",
            expected_status: None,
            result: "",
            evidence: "",
            task: "",
        }) {
            Ok(items) => {
                for item in items {
                    let key = (
                        source.project.clone(),
                        item.root.clone(),
                        item.change.clone(),
                        item.id.clone(),
                    );
                    if let Some(&i) = seen.get(&key) {
                        rows[i].merge(&source, item);
                    } else {
                        seen.insert(key, rows.len());
                        rows.push(Row {
                            source: source.clone(),
                            item,
                            locations: vec![location::Location::from(&source)],
                        });
                    }
                }
            }
            Err(error) => {
                let label = format!("{} · {error}", source.repo);
                if !problems.contains(&label) {
                    problems.push(label);
                }
            }
        }
    }
    (rows, problems)
}

impl Desk {
    pub(super) fn ensure_openspec_input(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.openspec.open || self.openspec.search.is_some() {
            return;
        }
        let input = cx
            .new(|cx| InputState::new(win, cx).placeholder("Проект, репозиторий, папка или пункт"));
        cx.subscribe(&input, |desk, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                desk.clear_openspec_board_selection(cx);
                desk.openspec.selected = None;
                desk.openspec.feedback = None;
                desk.openspec.confirm_stop = false;
                desk.openspec.move_confirmation = None;
                desk.openspec.offset = 0;
                cx.notify();
            }
        })
        .detach();
        self.openspec.search = Some(input);
    }

    pub(super) fn open_openspec(&mut self, all_projects: bool, cx: &mut Context<Self>) {
        self.close_local_secrets(cx);
        self.code.open = false;
        self.openspec.open = true;
        self.openspec.all_projects = all_projects;
        self.openspec.board_filters = board_filters::State::from_space(&self.profile.data);
        self.openspec.board = board::State::default();
        self.openspec.move_confirmation = None;
        self.openspec.batch_report = None;
        self.clear_openspec_board_selection(cx);
        self.openspec.filter = Filter::Decisions;
        self.openspec.search = None;
        self.openspec.offset = 0;
        self.openspec.selected = None;
        self.openspec.selected_task = None;
        self.openspec.items.clear();
        self.openspec.available.clear();
        self.openspec.draft = None;
        self.openspec.feedback = None;
        self.openspec.confirm_stop = false;
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        self.load_openspec(None, cx);
    }

    pub(super) fn open_openspec_for_task(&mut self, task: String, cx: &mut Context<Self>) {
        self.open_openspec(true, cx);
        self.openspec.selected_task = Some(task);
        self.openspec.filter = Filter::All;
    }

    fn load_openspec(&mut self, action: Option<(&'static str, String)>, cx: &mut Context<Self>) {
        if action.is_some() && self.openspec.busy {
            return;
        }
        let Some(client) = self.client.clone() else {
            self.openspec.busy = false;
            self.openspec.problems = vec!["Подключение к профилю недоступно".into()];
            cx.notify();
            return;
        };
        self.openspec.batch_progress = None;
        let mutation = action.and_then(|(operation, note)| {
            let item = self.openspec.items.iter().find(|row| {
                self.openspec
                    .selected
                    .as_ref()
                    .is_some_and(|key| row.has_key(key))
            })?;
            Some(Mutation::from_row(item, operation, note, None))
        });
        let Some(scope) = self.doc.as_ref() else {
            return;
        };
        let all_projects = self.openspec.all_projects;
        let screen = scope.screen.clone();
        let scoped = screen
            .split_once('@')
            .map(|(_, key)| format!("tasks:personal@{key}"));
        let links = self
            .code
            .open_spec_links()
            .into_iter()
            .map(|(repo, project)| {
                let label = self.code.open_spec_repo_label(&repo);
                (repo, project, label)
            })
            .collect();
        let scoped = if all_projects {
            None
        } else {
            Some(scoped.unwrap_or_default())
        };
        self.openspec.ticket += 1;
        self.clear_openspec_board_selection(cx);
        let ticket = self.openspec.ticket;
        self.openspec.busy = true;
        self.openspec.problems.clear();
        let profile = self.profile.id.clone();
        let job = cx.background_executor().spawn(async move {
            let mut action_error = None;
            let mut status = None;
            if let Some(mutation) = mutation {
                match mutate(&client, &profile, mutation, None) {
                    Ok((outcome, error)) => {
                        status = outcome;
                        action_error = error;
                    }
                    Err(error) => action_error = Some(error),
                }
            }
            let (items, mut problems, available) = match client.screen("tasks:personal", "", None) {
                Ok(Fetched::Changed(doc, _)) => {
                    let sources = sources(&doc, links, scoped.as_deref());
                    let (items, problems) = list(sources.clone(), &profile);
                    (items, problems, sources)
                }
                _ => (
                    Vec::new(),
                    vec!["Не удалось получить проекты этого профиля.".into()],
                    Vec::new(),
                ),
            };
            problems.splice(0..0, action_error);
            (items, problems, status, available)
        });
        cx.spawn(async move |this, cx| {
            let (items, problems, status, available) = job.await;
            let _ = this.update(cx, |desk, cx| {
                let v = &mut desk.openspec;
                if v.ticket != ticket {
                    return;
                }
                v.busy = false;
                v.no_paths = available.is_empty();
                v.available = available;
                v.items = items;
                v.walkthrough = None;
                v.file_error = None;
                v.problems = problems;
                if let Some(task) = v.selected_task.take() {
                    v.selected = v
                        .items
                        .iter()
                        .find(|item| item.item.task == task)
                        .map(Row::key);
                    if v.selected.is_none() {
                        v.problems.push(
                            "На этом Mac нет пункта Замысла, связанного с этой задачей.".into(),
                        );
                    }
                }
                if let Some(status) = status {
                    v.offset = 0;
                    v.feedback = None;
                    v.confirm_stop = false;
                    if v.filter != Filter::All {
                        v.filter = match status {
                            Status::Open => Filter::Decisions,
                            Status::Queued | Status::Running => Filter::Working,
                            Status::Review => Filter::Review,
                            Status::Done => Filter::Archive,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn openspec_card(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let Item {
            title,
            goal,
            decision,
            root,
            change,
            plan_title,
            criteria,
            number,
            status,
            result,
            evidence,
            stale,
            can_accept,
            task,
            feedback,
            ..
        } = &row.item;
        let screen = &self.openspec;
        let change = if plan_title.is_empty() {
            change
        } else {
            plan_title
        };
        let change = service_wording(change);
        let confirmation = self.openspec_move_panel(row, cx);
        let confirming_move = confirmation.is_some();
        let mut card = v_flex()
            .w_full()
            .min_w_0()
            .p(px(16.))
            .gap(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::SURFACE))
            .child(text(&format!("{change} · {number}"), 13., pal::MUTED))
            .child(text(status.label(), 13., pal::ACCENT).font_weight(FontWeight::SEMIBOLD))
            .child(
                review::paragraph(title)
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(self.openspec_labels_editor(row, cx))
            .when_some(confirmation, |card, confirm| {
                card.child(
                    v_flex()
                        .gap(px(8.))
                        .p(px(9.))
                        .rounded(px(7.))
                        .bg(c(pal::ACCENT_BG))
                        .when_some(screen.feedback.as_ref(), |d, input| {
                            d.child(Input::new(input))
                        })
                        .child(confirm),
                )
            })
            .child(self.openspec_location(row, cx))
            .when(!goal.is_empty() && goal != title, |d| {
                d.child(
                    v_flex()
                        .gap(px(5.))
                        .child(review::heading("Требование"))
                        .child(review::paragraph(goal)),
                )
            })
            .when(!decision.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap(px(5.))
                        .child(review::heading("Решение"))
                        .child(review::paragraph(decision)),
                )
            })
            .child(self.openspec_connections(row, cx))
            .child(text(&format!("Папка плана · {root}"), 12., pal::MUTED).whitespace_normal())
            .child(self.openspec_executor(row));
        if !criteria.is_empty() {
            card = card.child(
                v_flex()
                    .gap(px(5.))
                    .child(review::heading("Критерии приёмки"))
                    .children(
                        criteria
                            .iter()
                            .map(|criterion| review::paragraph(&format!("• {criterion}"))),
                    ),
            );
        }
        for (heading, value) in [
            ("Результат", result),
            ("Свидетельства проверок", evidence),
            ("Замечания", feedback),
        ] {
            if !value.is_empty() {
                card = card.child(
                    v_flex()
                        .gap(px(5.))
                        .child(review::heading(heading))
                        .child(review::paragraph(value)),
                );
            }
        }
        card = card.child(self.openspec_walkthrough(row, cx));
        if !row.item.history.is_empty() {
            card = card.child(self.openspec_attempts(row, cx));
        }
        if *stale {
            card = card.child(text(
                "Редакция изменилась. Сверьте пункт в Замысле.",
                14.,
                pal::TEXT,
            ));
        }
        if confirming_move {
            return card.into_any_element();
        }
        let actions: &[(&str, &str)] = match status {
            Status::Open if !stale => &[("approve", "Утвердить и поставить в очередь")],
            Status::Queued => &[("cancel", "Снять с очереди")],
            Status::Running if screen.confirm_stop => {
                &[("stop", "Подтвердить остановку"), ("continue", "Отмена")]
            }
            Status::Running => &[("stop", "Остановить")],
            Status::Review if !stale && *can_accept => {
                &[("accept", "Принять"), ("rework", "Вернуть на доработку")]
            }
            Status::Review if !stale => &[("rework", "Вернуть на доработку")],
            Status::Review => &[("cancel", "Вернуть на согласование")],
            Status::Done if !task.is_empty() => &[("finish", "Синхронизировать задачу")],
            _ => &[],
        };
        if *status == Status::Open && !stale {
            card = card.child(text(
                "При утверждении номер и название пункта появятся в задаче проекта.",
                14.,
                pal::MUTED,
            ));
        }
        if *status == Status::Review && !stale && !can_accept {
            card = card.child(text(
                "Приёмка недоступна, пока агент не подтвердит проверенную версию файлов.",
                14.,
                pal::MUTED,
            ));
        }
        if screen.confirm_stop {
            card = card.child(text("Подтвердите остановку после завершения сеанса исполнителя и проверки его рабочей папки.", 14., pal::TEXT));
        }
        if !task.is_empty() {
            let suffix = row
                .source
                .project
                .strip_prefix("tasks:personal")
                .unwrap_or("");
            let target = format!("tasks:personal~edit:{task}{suffix}");
            card = card.child(
                h_flex().child(
                    Button::new("openspec-linked-task")
                        .ghost()
                        .label("Открыть задачу Сёмы")
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.navigate(target.clone(), cx);
                        })),
                ),
            );
        }
        if let Some(input) = &screen.feedback {
            card = card.child(Input::new(input));
        }
        let mut buttons = h_flex().flex_wrap().gap(px(8.));
        for &(operation, label) in actions {
            let key = row.key();
            buttons = buttons.child(
                Button::new(eid(format!("openspec-{operation}")))
                    .label(label)
                    .disabled(screen.busy)
                    .on_click(cx.listener(move |desk, _, win, cx| {
                        desk.openspec.selected = Some(key.clone());
                        if operation == "continue" {
                            desk.openspec.confirm_stop = false;
                            cx.notify();
                            return;
                        }
                        if operation == "stop" {
                            if desk.openspec.confirm_stop {
                                desk.load_openspec(Some(("cancel", "stopped".into())), cx);
                            } else {
                                desk.openspec.confirm_stop = true;
                                cx.notify();
                            }
                            return;
                        }
                        let note = if operation == "rework" {
                            let Some(input) = &desk.openspec.feedback else {
                                desk.openspec.feedback = Some(cx.new(|cx| {
                                    InputState::new(win, cx).placeholder("Что нужно доработать")
                                }));
                                cx.notify();
                                return;
                            };
                            input.read(cx).value().trim().to_owned()
                        } else {
                            String::new()
                        };
                        if operation == "rework" && note.is_empty() {
                            return;
                        }
                        desk.load_openspec(Some((operation, note)), cx);
                    })),
            );
        }
        card.child(buttons).into_any_element()
    }

    fn openspec_shown<'a>(&'a self, board: bool, cx: &App) -> Vec<&'a Row> {
        let state = &self.openspec;
        let query = state
            .search
            .as_ref()
            .map(|input| input.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let words: Vec<_> = query.split_whitespace().collect();
        state
            .items
            .iter()
            .filter(|row| {
                (board || state.filter.shows(&row.item))
                    && state.board_filters.matches_in_view(row, state.all_projects)
                    && row.matches(&words)
            })
            .collect()
    }

    pub(super) fn openspec_view(
        &self,
        doc: &dsl::Document,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.openspec;
        if let Some(draft) = &state.draft {
            return self.zamysel_form(draft, cx);
        }
        let board = state.board_filters.mode == board_filters::Mode::Board;
        let fullscreen = state.board_filters.fullscreen;
        let menu = (!fullscreen)
            .then(|| rail::workspace_visibility(self.sidebar_visible, width))
            .flatten();
        let tabs = (!fullscreen && !state.all_projects)
            .then(|| self.workspace_tabs(doc, cx))
            .flatten();
        let available = width
            - px(36.)
            - if fullscreen { px(0.) } else { px(rail::RAIL) }
            - if menu == Some(true) {
                px(rail::MENU)
            } else {
                px(0.)
            };
        let wide = available >= px(750.);
        let query = state
            .search
            .as_ref()
            .map(|input| input.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let words: Vec<_> = query.split_whitespace().collect();
        let shown = self.openspec_shown(board, cx);
        let offset = page_offset(shown.len(), state.offset);
        let current = state
            .selected
            .as_ref()
            .and_then(|key| shown.iter().copied().find(|row| row.has_key(key)))
            .or_else(|| {
                if wide {
                    shown.get(offset).copied()
                } else {
                    None
                }
            });
        let mut header = h_flex()
            .gap(px(8.))
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(text("Замысел", 22., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(
                Button::new("zamysel-new")
                    .label("Новый план")
                    .disabled(state.busy || state.available.is_empty())
                    .on_click(cx.listener(|desk, _, win, cx| desk.start_zamysel_form(win, cx))),
            );
        if !board && !wide && current.is_some() {
            header = header.child(
                Button::new("openspec-back")
                    .ghost()
                    .label("К списку")
                    .on_click(cx.listener(|desk, _, _, cx| {
                        desk.openspec.selected = None;
                        desk.openspec.feedback = None;
                        desk.openspec.confirm_stop = false;
                        desk.openspec.walkthrough = None;
                        desk.openspec.history = None;
                        cx.notify();
                    })),
            );
        }
        let fullscreen_label = if fullscreen {
            "Выйти из полноэкранного режима"
        } else {
            "На весь экран"
        };
        header = header.child(
            h_flex()
                .ml_auto()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .child(
                    Button::new("openspec-refresh")
                        .ghost()
                        .label("Обновить")
                        .disabled(state.busy)
                        .on_click(cx.listener(|desk, _, _, cx| desk.load_openspec(None, cx))),
                )
                .child(
                    Button::new("zamysel-fullscreen")
                        .ghost()
                        .icon(Icon::default().path(if fullscreen {
                            "icons/minimize-2.svg"
                        } else {
                            "icons/maximize-2.svg"
                        }))
                        .tooltip(fullscreen_label)
                        .accessibility_label(fullscreen_label)
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.openspec.board_filters.fullscreen =
                                !desk.openspec.board_filters.fullscreen;
                            cx.notify();
                        })),
                ),
        );
        let mut filters = h_flex().flex_wrap().gap(px(4.));
        for (i, (filter, title)) in [
            (Filter::Decisions, "Ждут решения"),
            (Filter::Working, "В работе"),
            (Filter::Review, "На проверке"),
            (Filter::All, "Все"),
            (Filter::Archive, "Архив"),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(
                Button::new(eid(format!("openspec-filter-{i}")))
                    .ghost()
                    .selected(state.filter == filter)
                    .label(title)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.clear_openspec_board_selection(cx);
                        desk.openspec.filter = filter;
                        desk.openspec.offset = 0;
                        desk.openspec.selected = None;
                        desk.openspec.feedback = None;
                        desk.openspec.confirm_stop = false;
                        desk.openspec.walkthrough = None;
                        desk.openspec.history = None;
                        cx.notify();
                    })),
            );
        }
        let show_list = board
            || wide
            || current.is_none()
            || !state.batch_selection.is_empty()
            || state.batch_confirmation.is_some();
        let layout = if board {
            self.openspec_board(&shown, available, cx)
        } else {
            let mut list = v_flex()
                .id(eid(format!("openspec-list-{offset}")))
                .min_w_0()
                .min_h_0()
                .gap(px(4.))
                .h_full()
                .w_full()
                .overflow_y_scroll();
            for (i, row) in shown.iter().skip(offset).take(PAGE).enumerate() {
                let key = row.key();
                let title = service_wording(&row.item.title);
                let check_key = key.clone();
                let project = row.source.project.clone();
                let stage = board_moves::Stage::of(&row.item);
                let markable = project
                    .strip_prefix("tasks:personal@")
                    .is_some_and(|id| !id.is_empty())
                    && board_moves::Stage::ALL.iter().any(|target| {
                        board_moves::allowed(stage, *target, row.item.stale, row.item.can_accept)
                            .is_some()
                    });
                let selected = current.is_some_and(|row| row.has_key(&key));
                list =
                    list.child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .min_w_0()
                            .when(markable, |d| {
                                d.child(
                                    gpui_kit::component::checkbox::Checkbox::new(eid(format!(
                                        "openspec-list-check-{i}"
                                    )))
                                    .accessibility_label(s(&format!("Выбрать пункт «{title}»")))
                                    .checked(self.openspec_board_marked(row))
                                    .disabled(self.busy || state.busy)
                                    .on_change(cx.listener(move |desk, checked: &bool, _, cx| {
                                        desk.mark_openspec_board_rows(
                                            &project,
                                            stage,
                                            Some(&check_key),
                                            *checked,
                                            cx,
                                        );
                                    })),
                                )
                            })
                            .child(
                                Button::new(eid(format!("openspec-row-{i}")))
                                    .ghost()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(93.))
                                    .flex_shrink_0()
                                    .justify_start()
                                    .selected(selected)
                                    .tooltip(s(&format!("{}\n{}", title, row.location_tooltip())))
                                    .accessibility_label(s(&format!(
                                        "{} · {}",
                                        title,
                                        row.location_tooltip()
                                    )))
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .min_w_0()
                                            .child(text(&title, 14., pal::TEXT).truncate())
                                            .children(row.location_preview())
                                            .child(self.openspec_label_chips(row))
                                            .child(
                                                text(
                                                    &format!(
                                                        "{} · {} · {}",
                                                        service_wording(
                                                            if row.item.plan_title.is_empty() {
                                                                &row.item.change
                                                            } else {
                                                                &row.item.plan_title
                                                            }
                                                        ),
                                                        row.item.number,
                                                        row.item.status.label()
                                                    ),
                                                    12.,
                                                    pal::MUTED,
                                                )
                                                .truncate(),
                                            ),
                                    )
                                    .on_click(cx.listener(move |desk, _, _, cx| {
                                        if !wide {
                                            desk.clear_openspec_board_selection(cx);
                                        }
                                        desk.openspec.selected = Some(key.clone());
                                        desk.openspec.feedback = None;
                                        desk.openspec.confirm_stop = false;
                                        desk.openspec.walkthrough = None;
                                        desk.openspec.history = None;
                                        cx.notify();
                                    })),
                            ),
                    );
            }
            let mut pages = h_flex().flex_wrap().gap(px(4.));
            if offset > 0 {
                pages = pages.child(
                    Button::new("openspec-previous")
                        .ghost()
                        .label("Предыдущие")
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.clear_openspec_board_selection(cx);
                            desk.openspec.offset = offset.saturating_sub(PAGE);
                            desk.openspec.selected = None;
                            desk.openspec.confirm_stop = false;
                            desk.openspec.feedback = None;
                            cx.notify();
                        })),
                );
            }
            if offset + PAGE < shown.len() {
                pages = pages.child(
                    Button::new("openspec-next")
                        .ghost()
                        .label("Следующие")
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.clear_openspec_board_selection(cx);
                            desk.openspec.offset = offset + PAGE;
                            desk.openspec.selected = None;
                            desk.openspec.confirm_stop = false;
                            desk.openspec.feedback = None;
                            cx.notify();
                        })),
                );
            }
            let list = v_flex()
                .min_h_0()
                .min_w_0()
                .when(wide, |d| d.w(px(268.)).flex_none())
                .when(!wide, |d| d.flex_1())
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .child(list),
                )
                .when(shown.len() > PAGE, |d| {
                    d.child(
                        v_flex()
                            .flex_none()
                            .child(text(
                                &format!(
                                    "{}–{} из {}",
                                    offset + 1,
                                    (offset + PAGE).min(shown.len()),
                                    shown.len()
                                ),
                                12.,
                                pal::MUTED,
                            ))
                            .child(pages),
                    )
                });
            h_flex()
                .w_full()
                .items_stretch()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .gap(px(14.))
                .when(show_list, |d| d.child(list))
                .when_some(current.filter(|_| wide || !show_list), |d, row| {
                    d.child(
                        div().flex_1().min_w_0().min_h_0().overflow_hidden().child(
                            div()
                                .id("openspec-card")
                                .size_full()
                                .overflow_y_scroll()
                                .child(self.openspec_card(row, cx)),
                        ),
                    )
                })
                .into_any_element()
        };
        let mut page_header = v_flex()
            .flex_none()
            .min_w_0()
            .gap(px(8.))
            .when_some(tabs, |d, tabs| d.child(tabs))
            .child(header)
            .child(self.openspec_board_toolbar(cx))
            .when_some(state.search.as_ref().filter(|_| show_list), |d, input| {
                d.child(Input::new(input))
            })
            .when(!board, |d| {
                d.child(filters)
                    .when(show_list, |d| d.children(self.openspec_batch_toolbar(cx)))
                    .children(self.openspec_batch_move_panel(cx))
            })
            .children(self.openspec_batch_report());
        if let Some(progress) = &state.batch_progress {
            page_header = page_header.child(progress.view(cx));
        } else if state.busy {
            page_header = page_header.child(text("Загрузка…", 14., pal::MUTED));
        }
        for problem in state.problems.iter().take(3) {
            page_header = page_header.child(text(problem, 14., pal::TEXT));
        }
        if state.problems.len() > 3 {
            page_header = page_header.child(text(
                &format!("Другие ошибки загрузки · {}", state.problems.len() - 3),
                13.,
                pal::MUTED,
            ));
        }
        if !state.busy && shown.is_empty() {
            page_header = page_header.child(text(
                if !words.is_empty() {
                    "По запросу ничего не найдено."
                } else if state.no_paths {
                    "Привяжите папку к проекту на вкладке «Код»."
                } else {
                    "Нет пунктов для выбранных фильтров."
                },
                14.,
                pal::MUTED,
            ));
        }
        h_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .items_stretch()
            .overflow_hidden()
            .when(!fullscreen, |d| d.child(self.rail(doc, menu, false, cx)))
            .when(menu == Some(true), |d| {
                d.child(self.workspace_navigation(doc, cx))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .p(px(18.))
                    .gap(px(10.))
                    .child(page_header)
                    .child(layout),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Filter, Item, Response, Row, Status, sources};
    use crate::dsl::{Document, PanelItem};

    #[test]
    fn old_plan_wording_is_displayed_with_current_names() {
        assert_eq!(
            super::service_wording("Поручение жителя машины назначили жителю · Сёма Деск"),
            "Поручение устройства назначили устройству · Сёма на Mac"
        );
        assert_eq!(
            super::service_wording("служит жителям"),
            "служит устройствам"
        );
        assert_eq!(
            super::service_wording("Проверить прожителя"),
            "Проверить прожителя"
        );
    }

    #[test]
    fn only_visible_projects_supply_paths_and_scope_is_exact() {
        let doc = Document {
            panel: [("A", "Сервер"), ("AB", "Сёма на Mac")]
                .into_iter()
                .map(|(id, title)| PanelItem {
                    id: format!("tasks:personal~working@{id}"),
                    group: "Проекты".into(),
                    title: title.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let links = [("/server", "A"), ("/desk", "AB"), ("/private", "other")]
            .into_iter()
            .map(|(path, id)| (path.into(), format!("tasks:personal@{id}"), id.into()))
            .collect::<Vec<_>>();
        let all = sources(&doc, links.clone(), None);
        assert_eq!(
            all.iter().map(|s| s.repo.as_str()).collect::<Vec<_>>(),
            ["/server", "/desk"]
        );
        let project = sources(&doc, links, Some("tasks:personal@A"));
        assert_eq!(project.len(), 1);
        assert_eq!(
            (&project[0].repo[..], &project[0].name[..]),
            ("/server", "Сервер")
        );
    }

    #[test]
    fn search_matches_fields_and_review_outcome() {
        let raw = r#"{"items":[{"id":"stable","root":"/repo","change":"handoff","number":"1.2",
            "title":"Проверить передачу","goal":"Вернуть управление","revision":"current",
            "status":"review","result":"Готово","evidence":"go test","task":"openspec-42",
            "canAccept":true}]}"#;
        let mut response: Response = serde_json::from_str(raw).unwrap();
        let item: Item = response.items.take().unwrap().remove(0);
        assert!(item.status == Status::Review && item.can_accept && !item.stale);
        assert_eq!(item.task, "openspec-42");
        assert!(Filter::Review.shows(&item));
        assert!(!Filter::Working.shows(&item));
        assert!(!Filter::Archive.shows(&item));
        let done: Item = serde_json::from_str(
            &serde_json::json!({
                "id": "done", "root": "/repo", "change": "handoff", "number": "1.1",
                "title": "Проверка", "revision": "current", "status": "done"
            })
            .to_string(),
        )
        .unwrap();
        assert!(Filter::Archive.shows(&done));
        assert!(!Filter::Review.shows(&done));
        let source = super::Source {
            repo: "/repo/current".into(),
            project: "tasks:personal@A".into(),
            name: "Профиль".into(),
            label: "Сёма Агент".into(),
        };
        let mut row = Row {
            locations: vec![super::location::Location::from(&source)],
            source,
            item,
        };
        assert!(row.matches(&["профиль", "handoff", "1.2", "передачу"]));
        assert!(!row.matches(&["передачу", "конфликт"]));
        let other = super::Source {
            repo: "/same-folder/secondary-notes".into(),
            label: "Сёма на Mac".into(),
            ..row.source.clone()
        };
        let same_item = || {
            serde_json::from_str::<Response>(raw)
                .unwrap()
                .items
                .unwrap()
                .remove(0)
        };
        row.merge(&other, same_item());
        row.merge(&other, same_item());
        assert_eq!(row.locations.len(), 2);
        assert!(row.matches(&["агент", "mac", "secondary-notes"]));
        assert!(
            row.location_tooltip()
                .contains("Сёма на Mac · Папка · /same-folder/secondary-notes")
        );
        let foreign = super::Source {
            repo: "/private/another-project".into(),
            project: "tasks:personal@B".into(),
            ..other
        };
        row.merge(&foreign, same_item());
        assert_eq!(row.locations.len(), 2);
        assert!(!row.matches(&["another-project"]));
        let mut foreign_key = row.key();
        foreign_key.0 = "tasks:personal@B".into();
        assert!(!row.has_key(&foreign_key));
    }
}
