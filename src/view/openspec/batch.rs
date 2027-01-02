use super::board_moves::{Move, Stage, allowed};
use super::*;

#[derive(Clone)]
pub(super) struct Snapshot {
    key: RowKey,
    repo: String,
    revision: String,
    title: String,
    status: Status,
    stale: bool,
    can_accept: bool,
    linked_task: String,
    history: Vec<String>,
}

impl Snapshot {
    pub(super) fn from_row(row: &Row) -> Self {
        Self {
            key: row.key(),
            repo: row.source.repo.clone(),
            revision: row.item.revision.clone(),
            title: row.item.title.clone(),
            status: row.item.status,
            stale: row.item.stale,
            can_accept: row.item.can_accept,
            linked_task: row.item.task.clone(),
            history: row.item.history.clone(),
        }
    }

    pub(super) fn key(&self) -> &RowKey {
        &self.key
    }

    pub(super) fn title(&self) -> &str {
        &self.title
    }

    pub(super) fn matches(&self, row: &Row) -> bool {
        row.has_key(&self.key) && row.source.repo == self.repo && self.matches_item(&row.item)
    }

    pub(super) fn confirmed_approval(&self, source: &Source, checked: &[Item]) -> bool {
        matches!(checked, [item] if self.status == Status::Open
            && self.repo == source.repo && self.key.0 == source.project
            && self.matches_item(item) && self.title == item.title && !item.stale)
    }

    fn matches_item(&self, item: &Item) -> bool {
        item.id == self.key.3
            && item.root == self.key.1
            && item.change == self.key.2
            && item.revision == self.revision
            && item.status == self.status
            && item.stale == self.stale
            && item.can_accept == self.can_accept
            && item.task == self.linked_task
            && item.history == self.history
    }

    fn allows(&self, row: &Row, operation: Move) -> bool {
        self.matches(row)
            && allowed(
                Stage::of(&row.item),
                operation.target(),
                row.item.stale,
                row.item.can_accept,
            ) == Some(operation)
    }
}

pub(super) struct Confirmation {
    pub(super) anchor: RowKey,
    pub(super) cards: Vec<Snapshot>,
    pub(super) operation: Move,
    pub(super) profile: String,
    pub(super) screen: String,
    pub(super) ticket: u64,
}

#[derive(Default)]
pub(super) struct Report {
    applied: usize,
    failed: Vec<String>,
    warnings: Vec<String>,
    stopped: usize,
}

pub(super) struct Progress {
    total: usize,
    applied: usize,
    rejected: usize,
    stopping: bool,
}

impl Progress {
    fn new(total: usize, report: &Report) -> Self {
        Self {
            total,
            applied: report.applied,
            rejected: report.failed.len(),
            stopping: false,
        }
    }

    fn fraction(&self) -> f32 {
        (self.applied + self.rejected).min(self.total) as f32 / self.total.max(1) as f32
    }

    fn label(&self) -> String {
        let processed = self.applied + self.rejected;
        if self.stopping {
            return format!(
                "Останавливаем после текущей группы · обработано {processed} из {}",
                self.total
            );
        }
        let mut label = format!(
            "Обработано {processed} из {} · изменено {}",
            self.total, self.applied
        );
        if self.rejected > 0 {
            label.push_str(&format!(" · пропущено {}", self.rejected));
        }
        label
    }

    pub(super) fn view(&self, cx: &mut Context<Desk>) -> AnyElement {
        let fraction = self.fraction();
        let percent = format!("{}%", (fraction * 100.).floor() as u32);
        h_flex()
            .items_center()
            .gap(px(12.))
            .w_full().min_w_0()
            .child(
                v_flex().flex_1().min_w_0().gap(px(5.))
                .child(h_flex().items_center().gap(px(8.)).min_w_0()
                    .child(text(&self.label(), 13., pal::TEXT).whitespace_normal().min_w_0().flex_1())
                    .child(text(&percent, 12., pal::MUTED).font_weight(FontWeight::SEMIBOLD).flex_none()))
                .child(div().w_full().h(px(5.)).rounded_full().bg(c(pal::BORDER))
                    .when(fraction>0.,|track|track.child(div().h_full().w(relative(fraction)).rounded_full().bg(c(pal::ACCENT)))))
            )
            .child(
                Button::new("batch-stop-after-current")
                    .small()
                    .ghost()
                    .label("Остановить")
                    .disabled(self.stopping)
                    .tooltip("Завершить начатую группу (до 16 карточек) и сохранить уже внесённые изменения")
                    .on_click(cx.listener(|desk, _, _, cx| {
                        if let Some(progress) = desk.openspec.batch_progress.as_mut() {
                            progress.stopping = true;
                            cx.notify();
                        }
                    })),
            )
            .into_any_element()
    }
}

impl Report {
    fn reject(&mut self, snapshot: &Snapshot, reason: &str) {
        self.failed.push(format!("{} · {reason}", snapshot.title()));
    }

    fn record(&mut self, snapshot: &Snapshot, result: Result<Option<String>, String>) {
        match result {
            Ok(warning) => {
                self.applied += 1;
                if let Some(warning) = warning {
                    self.warnings
                        .push(format!("{} · {warning}", snapshot.title()));
                }
            }
            Err(error) => self.reject(snapshot, &error),
        }
    }

    pub(super) fn label(&self) -> String {
        let mut label = format!(
            "Изменено: {} · отклонено: {} · предупреждения: {}",
            self.applied,
            self.failed.len(),
            self.warnings.len()
        );
        if self.stopped > 0 {
            label.push_str(&format!(" · не обработано {}", self.stopped));
        }
        label
    }

    fn view(&self) -> AnyElement {
        let detail = |row: &String| text(&service_wording(row), 13., pal::TEXT).whitespace_normal();
        v_flex()
            .gap(px(5.))
            .child(text(&self.label(), 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .when(
                !self.failed.is_empty() || !self.warnings.is_empty(),
                |view| {
                    view.child(
                        v_flex()
                            .id("openspec-batch-report")
                            .max_h(px(144.))
                            .overflow_y_scroll()
                            .children(self.failed.iter().chain(&self.warnings).map(detail)),
                    )
                },
            )
            .into_any_element()
    }
}

fn linked(snapshot: &Snapshot, links: &[(String, String)]) -> bool {
    links
        .iter()
        .any(|(repo, project)| repo == &snapshot.repo && project == &snapshot.key.0)
}

fn approved_note(operation: Move, note: String) -> Result<String, &'static str> {
    match operation {
        Move::Stop => Ok("stopped".into()),
        Move::Rework if !note.trim().is_empty() && note.len() <= 32 << 10 => {
            Ok(note.trim().to_owned())
        }
        Move::Rework => Err("Оставьте замечание по проверке до 32 КиБ."),
        _ => Ok(String::new()),
    }
}

fn expected_outcome(operation: Move) -> Status {
    match operation {
        Move::Approve | Move::Rework => Status::Queued,
        Move::Cancel | Move::Stop => Status::Open,
        Move::Accept => Status::Done,
    }
}

fn verify_scope(client: &Client, source: &Source) -> Result<(), String> {
    client
        .check_openspec_owner()
        .map_err(|error| error.to_string())?;

    // The empty project form carries the same navigation without rendering
    // every linked task. Older servers may omit the navigation on forms.
    let doc = match client.screen("tasks:personal~project", "", None) {
        Ok(Fetched::Changed(doc, _)) if today::project_rows(&doc).next().is_some() => doc,
        Ok(Fetched::Changed(_, _)) => match client.screen("tasks:personal", "", None) {
            Ok(Fetched::Changed(doc, _)) => doc,
            _ => return Err("Не удалось подтвердить доступ к проекту.".into()),
        },
        _ => return Err("Не удалось получить доступные проекты.".into()),
    };
    if sources(
        &doc,
        vec![(
            source.repo.clone(),
            source.project.clone(),
            source.label.clone(),
        )],
        None,
    )
    .is_empty()
    {
        return Err("Проект больше недоступен в этом профиле.".into());
    }
    Ok(())
}

type Job = (Snapshot, Mutation);
type Outcome = Result<Option<String>, String>;
const GROUP: usize = 16;

fn groups(jobs: Vec<Job>, operation: Move) -> Vec<Vec<Job>> {
    let mut groups: Vec<Vec<Job>> = Vec::new();
    for job in jobs {
        if operation != Move::Approve
            || groups.last().is_none_or(|g| {
                g.len() >= GROUP
                    || g[0].1.source.repo != job.1.source.repo
                    || g[0].1.source.project != job.1.source.project
            })
        {
            groups.push(Vec::new());
        }
        groups.last_mut().unwrap().push(job);
    }
    groups
}

#[derive(Serialize)]
struct Entry<'a> {
    id: &'a str,
    revision: &'a str,
    events: usize,
    task: String,
}

fn approve_group(client: &Client, profile: &str, jobs: &[Job]) -> Result<Vec<Outcome>, String> {
    let source = &jobs[0].1.source;
    verify_scope(client, source)?;
    let project = source
        .project
        .strip_prefix("tasks:personal@")
        .ok_or("Проект не привязан")?;
    let send = |op: &str, batch: &[Entry<'_>]| {
        request(&serde_json::json!({
            "operation":op,"project":source.project,"profile":profile,"repo":source.repo,"batch":batch
        }))
    };
    let mut entries: Vec<_> = jobs
        .iter()
        .map(|(card, m)| Entry {
            id: &m.id,
            revision: &m.revision,
            events: card.history.len(),
            task: m.linked_task.clone(),
        })
        .collect();
    let checked = send("check_batch", &entries)?;
    let mut outcomes = vec![
        Err("Статус или редакция изменились. Обновите доску.".into());
        jobs.len()
    ];
    let mut ready = Vec::new();
    for (i, ((snapshot, m), mut entry)) in jobs.iter().zip(entries.drain(..)).enumerate() {
        let Some(item) = checked.iter().find(|it| it.id == m.id) else {
            continue;
        };
        if !snapshot.confirmed_approval(source, std::slice::from_ref(item)) {
            continue;
        }
        match link_approval(client, project, &m.id, &m.number, &m.title) {
            Ok(task) => {
                entry.task = task;
                ready.push(entry);
            }
            Err(error) => outcomes[i] = Err(error),
        }
    }
    if !ready.is_empty() {
        client.check_openspec_owner().map_err(|e| e.to_string())?;
        let committed = send("approve_batch", &ready)?;
        for (i, (_, m)) in jobs.iter().enumerate() {
            if let Some(entry) = ready.iter().find(|entry| entry.id == m.id) {
                outcomes[i] = if committed.iter().any(|it| {
                    it.id == m.id
                        && it.revision == m.revision
                        && it.status == Status::Queued
                        && it.task == entry.task
                }) {
                    Ok(None)
                } else {
                    Err(
                        "Задача связана, агент не подтвердил утверждение. Проверьте карточку."
                            .into(),
                    )
                };
            }
        }
    }
    Ok(outcomes)
}

fn execute(
    client: &Client,
    profile: &str,
    snapshot: &Snapshot,
    mutation: Mutation,
    operation: Move,
) -> Result<Option<String>, String> {
    verify_scope(client, &mutation.source)?;
    let source = &mutation.source;
    let approval = if operation == Move::Approve {
        Some(snapshot)
    } else {
        let current = request(&Request {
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
        })?
        .into_iter()
        .find(|item| item.id == snapshot.key.3)
        .ok_or("Пункт больше не найден в привязанной папке.")?;
        let row = Row {
            source: source.clone(),
            item: current,
            locations: Vec::new(),
        };
        if !snapshot.allows(&row, operation) {
            return Err("Состояние, отчёт или редакция пункта изменились.".into());
        }
        None
    };
    let (status, warning) = mutate(client, profile, mutation, approval)?;
    if status != Some(expected_outcome(operation)) {
        return Err("Агент не подтвердил ожидаемый результат действия.".into());
    }
    Ok(warning)
}

impl Desk {
    pub(super) fn openspec_batch_rows<'a>(&'a self, cx: &App) -> Vec<&'a Row> {
        if self.openspec.board_filters.mode == board_filters::Mode::Board {
            self.openspec_batch_visible_rows(cx)
        } else {
            let shown = self.openspec_shown(false, cx);
            let start = page_offset(shown.len(), self.openspec.offset);
            shown.into_iter().skip(start).take(PAGE).collect()
        }
    }

    pub(super) fn openspec_batch_visible_selected<'a>(&'a self, cx: &App) -> Vec<&'a Row> {
        self.openspec_batch_rows(cx)
            .into_iter()
            .filter(|row| self.openspec_board_marked(row))
            .collect()
    }

    pub(super) fn openspec_batch_report(&self) -> Option<AnyElement> {
        self.openspec.batch_report.as_ref().map(Report::view)
    }

    pub(super) fn execute_openspec_batch(
        &mut self,
        pending: Confirmation,
        note: String,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Confirmation {
            anchor,
            cards,
            operation,
            profile,
            screen,
            ticket,
        } = pending;
        let total = cards.len();
        let mut report = Report::default();
        let unique: HashSet<_> = cards.iter().map(Snapshot::key).collect();
        let note = approved_note(operation, note);
        let visible = self.openspec_batch_visible_selected(cx);
        let context_ok = self.visible.get()
            && self.openspec.open
            && self.openspec.draft.is_none()
            && !self.busy
            && !self.openspec.busy
            && self.profile.id == profile
            && self.screen == screen
            && self.openspec.ticket == ticket;
        let exact = unique.contains(&anchor)
            && unique.len() == cards.len()
            && cards.len() > 1
            && visible.len() == cards.len()
            && visible.iter().all(|row| unique.contains(&row.key()))
            && cards
                .iter()
                .all(|card| card.key.0 == anchor.0 && card.status == cards[0].status);
        if !context_ok || !exact || note.is_err() {
            let problem = note
                .err()
                .unwrap_or("Состав выделения или состояние доски изменились.");
            let mut reported = HashSet::new();
            for card in &cards {
                if reported.insert(card.key()) {
                    report.reject(card, problem);
                }
            }
            self.openspec.batch_report = Some(report);
            cx.notify();
            return;
        }
        let note = note.unwrap_or_default();
        let links = self.code.open_spec_links();
        let mut eligible = Vec::new();
        for card in cards {
            match visible
                .iter()
                .find(|row| card.allows(row, operation))
                .filter(|_| linked(&card, &links))
            {
                Some(row) => {
                    let mutation = Mutation::from_row(
                        row,
                        operation.action(),
                        String::new(),
                        Some(card.status),
                    );
                    eligible.push((card, mutation));
                }
                None => report.reject(&card, "Пункт или привязка изменились после выбора."),
            }
        }
        self.clear_openspec_board_selection(cx);
        self.openspec.batch_confirmation = None;
        self.openspec.batch_feedback = None;
        self.openspec.batch_report = None;
        self.openspec.move_confirmation = None;
        self.openspec.busy = true;
        self.openspec.batch_progress = Some(Progress::new(total, &report));
        self.openspec.ticket += 1;
        let ticket = self.openspec.ticket;
        let peer = client.profile_peer().to_owned();
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let same_scope = |desk: &Desk| {
                desk.visible.get()
                    && desk.openspec.open
                    && desk.openspec.ticket == ticket
                    && desk.profile.id == profile
                    && desk.screen == screen
                    && desk
                        .client
                        .as_ref()
                        .is_some_and(|client| client.profile_peer() == peer)
            };
            let mut last_update = std::time::Instant::now();
            for mut group in groups(eligible, operation) {
                let stop = entity
                    .read_with(cx, |desk, _| {
                        !same_scope(desk)
                            || desk
                                .openspec
                                .batch_progress
                                .as_ref()
                                .is_none_or(|p| p.stopping)
                    })
                    .unwrap_or(true);
                if stop {
                    report.stopped = total - report.applied - report.failed.len();
                    break;
                }
                if last_update.elapsed() >= std::time::Duration::from_millis(200) {
                    let _ = entity.update(cx, |desk, cx| {
                        if let Some(p) = &mut desk.openspec.batch_progress {
                            p.applied = report.applied;
                            p.rejected = report.failed.len();
                            cx.notify();
                        }
                    });
                    last_update = std::time::Instant::now();
                }
                let valid = entity.read_with(cx, |desk, cx| {
                    let links = desk.code.open_spec_links();
                    let visible = desk.openspec_batch_rows(cx);
                    group.retain(|(card, _)| {
                        if linked(card, &links)
                            && visible.iter().any(|row| card.allows(row, operation))
                        {
                            true
                        } else {
                            report.reject(card, "Пункт скрыт или привязка изменилась.");
                            false
                        }
                    });
                });
                if valid.is_err() {
                    break;
                }
                if group.is_empty() {
                    continue;
                }
                let call_client = client.clone();
                let call_profile = profile.clone();
                let call_note = note.clone();
                let finished = cx
                    .background_executor()
                    .spawn(async move {
                        if group.len() > 1 {
                            let outcomes = approve_group(&call_client, &call_profile, &group)
                                .unwrap_or_else(|e| vec![Err(e); group.len()]);
                            return group
                                .into_iter()
                                .map(|(card, _)| card)
                                .zip(outcomes)
                                .collect::<Vec<_>>();
                        }
                        let (card, mut mutation) = group.pop().unwrap();
                        mutation.note = call_note;
                        let result =
                            execute(&call_client, &call_profile, &card, mutation, operation);
                        vec![(card, result)]
                    })
                    .await;
                for (card, result) in finished {
                    report.record(&card, result);
                }
            }
            let _ = entity.update(cx, |desk, cx| {
                if desk.openspec.ticket != ticket {
                    return;
                }
                desk.openspec.busy = false;
                desk.openspec.batch_progress = None;
                if same_scope(desk) {
                    desk.openspec.batch_report = Some(report);
                    desk.load_openspec(None, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Move, Report, Request, Row, Snapshot, Source, Status, approved_note, linked};

    fn fixture_row(id: &str, status: &str) -> Row {
        Row {
            source: Source {
                repo: "/fixture/linked".into(),
                project: "tasks:personal@fixture".into(),
                name: "Проект".into(),
                label: "Папка".into(),
            },
            item: serde_json::from_value(serde_json::json!({
                "id": id, "root": "/fixture", "change": "demo", "number": "1.1",
                "title": "Проверка", "revision": "confirmed", "status": status
            }))
            .unwrap(),
            locations: vec![],
        }
    }

    #[test]
    fn confirmed_card_rejects_rebinding_revision_and_status_changes() {
        let row = fixture_row("fixture", "queued");
        let snapshot = Snapshot::from_row(&row);
        assert!(snapshot.allows(&row, Move::Cancel));
        assert!(!snapshot.allows(&row, Move::Stop));
        assert!(linked(
            &snapshot,
            &[(row.source.repo.clone(), row.source.project.clone())]
        ));
        assert!(!linked(
            &snapshot,
            &[(row.source.repo.clone(), "tasks:personal@other".into())]
        ));
        let mut current = fixture_row("fixture", "running");
        assert!(!snapshot.matches(&current));
        current.item.status = Status::Queued;
        current.item.revision = "changed".into();
        assert!(!snapshot.matches(&current));
        current.item.revision = "confirmed".into();
        current.item.history.push("другая попытка".into());
        assert!(!snapshot.matches(&current));
        current.item.history.clear();
        current.source.repo = "/fixture/another".into();
        assert!(!snapshot.matches(&current));
    }

    #[test]
    fn partial_report_distinguishes_failure_from_link_warning() {
        let first = Snapshot::from_row(&fixture_row("first", "review"));
        let second = Snapshot::from_row(&fixture_row("second", "review"));
        let mut report = Report::default();
        report.record(&first, Ok(Some("Не завершилась связанная задача".into())));
        report.record(&second, Err("Редакция изменилась".into()));
        assert_eq!(report.applied, 1);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(approved_note(Move::Cancel, "stopped".into()).unwrap(), "");
        assert_eq!(approved_note(Move::Stop, "".into()).unwrap(), "stopped");
        assert!(approved_note(Move::Rework, " ".into()).is_err());
    }

    #[test]
    fn approval_requires_one_exact_fresh_item_before_linking() {
        let row = fixture_row("test", "open");
        let snapshot = Snapshot::from_row(&row);
        let mut item = row.item;
        assert!(snapshot.confirmed_approval(&row.source, std::slice::from_ref(&item)));
        assert!(!snapshot.confirmed_approval(&row.source, &[]));
        let mut other = row.source.clone();
        other.project.push('2');
        assert!(!snapshot.confirmed_approval(&other, std::slice::from_ref(&item)));
        item.history.push("changed".into());
        assert!(!snapshot.confirmed_approval(&row.source, std::slice::from_ref(&item)));
        item.history.clear();
        item.status = Status::Queued;
        assert!(!snapshot.confirmed_approval(&row.source, &[item]));
    }

    #[test]
    fn progress_counts_failed_cards_once_and_preserves_partial_results() {
        let mut report = Report::default();
        report.applied = 178;
        report.failed.push("изменилась".into());
        report.warnings.push("предупреждение".into());
        let mut progress = super::Progress::new(967, &report);
        assert!(progress.label().contains("179 из 967"));
        assert_eq!(progress.fraction(), 179.0 / 967.0);
        assert_eq!(super::Progress::new(0, &Report::default()).fraction(), 0.0);
        assert_eq!(super::Progress::new(179, &report).fraction(), 1.0);
        progress.stopping = true;
        assert!(progress.label().contains("Останавливаем"));
        report.stopped = 788;
        assert!(report.label().contains("не обработано 788"));
    }

    #[test]
    fn only_a_guarded_request_adds_expected_status_to_the_agent_protocol() {
        let mut request = Request {
            operation: "cancel",
            repo: "/fixture",
            project: "tasks:personal@fixture",
            profile: "test",
            id: "fixture",
            revision: "confirmed",
            expected_status: None,
            result: "",
            evidence: "",
            task: "",
        };
        let single = serde_json::to_value(&request).unwrap();
        assert!(single.get("expectedStatus").is_none());
        request.expected_status = Some(Status::Queued);
        assert_eq!(
            serde_json::to_value(&request).unwrap()["expectedStatus"],
            "queued"
        );
    }
    #[test]
    #[ignore = "Только с отдельным HOME, временным профилем, тестовым агентом и сервером"]
    fn approval_bulk_live() -> anyhow::Result<()> {
        use std::{env, fs, path::PathBuf, process::Command};
        let base = PathBuf::from(env::var_os("HOME").unwrap()).canonicalize()?;
        assert!(base.starts_with(PathBuf::from("/tmp").canonicalize()?));
        assert_eq!(env::var("SEMA_DESK_TEST_KEYS")?, "1");
        assert!(!base.join(".sema-agent").exists());
        let home = crate::spaces::Home::locate()?;
        assert_eq!(home.root(), base.join("desk"));
        assert!(!home.root().exists());
        let local = home.profile(&home.open()?.current);
        let server = crate::server::start(&local, None)?;
        let client = super::Client::new(&server.at, server.token.clone());
        let db = local.data.join("sema.db");
        let sql = |query: &str| {
            let out = Command::new("sqlite3")
                .arg(&db)
                .arg(query)
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        sql("insert into personal_projects(id,name) values('bulk','Sample')");
        let repo = base.join("repo");
        let dir = repo.join("openspec/changes/project");
        fs::create_dir_all(&dir)?;
        let n = 966;
        fs::write(
            dir.join("tasks.md"),
            (1..=n)
                .map(|i| format!("- [ ] 1.{i} Карточка {i}\n"))
                .collect::<String>(),
        )?;
        let source = Source {
            repo: repo.display().to_string(),
            project: "tasks:personal@bulk".into(),
            label: "Sample".into(),
            name: "Sample".into(),
        };
        let (rows, problems) = super::list(vec![source.clone()], "fixture");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(rows.len(), n);
        let jobs = rows
            .iter()
            .map(|r| {
                (
                    Snapshot::from_row(r),
                    super::Mutation::from_row(r, "approve", String::new(), Some(Status::Open)),
                )
            })
            .collect();
        let start = std::time::Instant::now();
        let groups = super::groups(jobs, Move::Approve);
        assert_eq!(groups.len(), 61);
        for group in &groups {
            let results = super::approve_group(&client, "fixture", group).unwrap();
            assert_eq!(results.len(), group.len());
            for result in results {
                result.unwrap();
            }
        }
        eprintln!("966 approvals including links in {:?}", start.elapsed());
        let replay = super::approve_group(&client, "fixture", &groups[0]).unwrap();
        assert!(replay.iter().all(Result::is_err));
        let (after, problems) = super::list(vec![source], "fixture");
        assert!(problems.is_empty());
        assert_eq!(
            after
                .iter()
                .filter(|r| r.item.status == Status::Queued)
                .count(),
            n
        );
        assert_eq!(
            sql("select count(distinct id) from personal_tasks where project='bulk'"),
            n.to_string()
        );
        Ok(())
    }
}
