use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "<!-- sema-diagram-data:v1:";
const END: &str = " -->";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Scope {
    diagram: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cell: Option<String>,
}

impl Scope {
    fn new(diagram: &str, cell: Option<&str>) -> Self {
        Self {
            diagram: diagram.into(),
            cell: cell.map(str::to_owned),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Value {
    Comment { id: String, text: String, time: i64 },
    Document { id: String },
    Task { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    scope: Scope,
    value: Value,
}

fn prefix_records(body: &str) -> (usize, Vec<Record>) {
    let mut at = properties::end(body);
    let mut out = Vec::new();
    for line in body[at..].split_inclusive('\n') {
        let line_text = line.trim_end_matches(['\n', '\r']);
        let Some(payload) = line_text
            .strip_prefix(PREFIX)
            .and_then(|line| line.strip_suffix(END))
        else {
            break;
        };
        let Ok(raw) = STANDARD_NO_PAD.decode(payload) else {
            break;
        };
        let Ok(record) = serde_json::from_slice::<Record>(&raw) else {
            break;
        };
        if !out.contains(&record) {
            out.push(record);
        }
        at += line.len();
    }
    (at, out)
}

pub(in crate::view::wiki) fn body_start(body: &str) -> usize {
    prefix_records(body).0
}

pub(super) fn has_diagram_records(body: &str, id: Option<&str>) -> bool {
    let (end, records) = prefix_records(body);
    body[end..].starts_with(PREFIX)
        || records.iter().any(|record| id.is_none_or(|id| record.scope.diagram == id))
}

fn insert_record(page: &WikiPage, record: &Record) -> Result<Option<WikiPage>, String> {
    let (_, records) = prefix_records(&page.body);
    if records.contains(record) {
        return Ok(None);
    }
    let raw = serde_json::to_vec(record).map_err(|_| "Не удалось подготовить запись схемы")?;
    let payload = STANDARD_NO_PAD.encode(raw);
    let at = properties::end(&page.body);
    let head = if at > 0 && !page.body[..at].ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let encoded = format!("{head}{PREFIX}{payload}{END}\n");
    let mut page = page.clone();
    page.body.insert_str(at, &encoded);
    Ok(Some(page))
}

fn checked_id(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_')))
    .then_some(value)
}

fn task_id(input: &str) -> Option<&str> {
    let value = input.trim();
    let value = value
        .strip_prefix("tasks:personal~edit:")
        .map_or(value, |rest| rest.split(['@', '~']).next().unwrap_or(""));
    checked_id(value)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Comment,
    LinkPage,
    LinkTask,
}

#[derive(Clone, Copy)]
pub(in crate::view::wiki) enum DiagramAction {
    Comment,
    LinkPage,
    LinkTask,
    NewTask,
}

impl DiagramAction {
    pub(in crate::view::wiki) const ALL: [Self; 4] =
        [Self::Comment, Self::LinkPage, Self::LinkTask, Self::NewTask];

    pub(in crate::view::wiki) fn label(self) -> &'static str {
        match self {
            Self::Comment => "Комментарий",
            Self::LinkPage => "Привязать страницу",
            Self::LinkTask => "Привязать задачу",
            Self::NewTask => "Новая задача",
        }
    }

    fn mode(self) -> Option<Mode> {
        match self {
            Self::Comment => Some(Mode::Comment),
            Self::LinkPage => Some(Mode::LinkPage),
            Self::LinkTask => Some(Mode::LinkTask),
            Self::NewTask => None,
        }
    }
}

struct Draft {
    page: String,
    version: i64,
    scope: Scope,
    mode: Mode,
    label: String,
    input: Entity<TextareaState>,
    comment_id: String,
    time: i64,
}

#[derive(Default)]
pub(in crate::view::wiki) struct Objects {
    selected: Option<(String, String)>,
    discussions: HashSet<Scope>,
    draft: Option<Draft>,
    error: Option<String>,
}

impl Desk {
    pub(in crate::view::wiki) fn selected_diagram_object(&self, diagram: &str) -> Option<&str> {
        self.wiki
            .diagram_objects
            .selected
            .as_ref()
            .filter(|(key, _)| key == diagram)
            .map(|(_, id)| id.as_str())
    }

    pub(in crate::view::wiki) fn select_diagram_object(
        &mut self,
        diagram: String,
        cell: String,
        cx: &mut Context<Self>,
    ) {
        self.wiki.diagram_objects.selected = Some((diagram, cell));
        cx.notify();
    }

    pub(in crate::view::wiki) fn open_diagram_object_action(
        &mut self,
        page: &WikiPage,
        diagram: &str,
        object: Option<(&str, &str)>,
        action: DiagramAction,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || page.version <= 0 || diagram.is_empty() || self.wiki.editor.is_some() {
            return;
        }
        let current = self
            .doc
            .as_ref()
            .and_then(|doc| doc.wiki.as_ref())
            .map(|wiki| &wiki.current);
        if !current.is_some_and(|current| current.id == page.id && current.version == page.version)
        {
            self.error = Some("Страница изменилась. Выберите объект ещё раз.".into());
            cx.notify();
            return;
        }
        let cell = object.map(|(id, _)| id);
        let label = object
            .map(|(id, label)| if label.is_empty() { id } else { label })
            .unwrap_or("Вся схема");
        self.wiki.diagram_objects.selected = cell.map(|id| (diagram.into(), id.into()));
        let scope = Scope::new(diagram, cell);
        self.wiki.diagram_objects.discussions.insert(scope.clone());
        if let Some(mode) = action.mode() {
            self.start_diagram_entry(page, &scope, mode, label, win, cx);
        } else {
            self.wiki.draw_fullscreen = None;
            self.create_diagram_task(page, diagram, cell, label, cx);
        }
    }

    fn start_diagram_entry(
        &mut self,
        page: &WikiPage,
        scope: &Scope,
        mode: Mode,
        label: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.wiki.editor.is_some() || page.version <= 0 {
            return;
        }
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_err() {
            self.wiki.diagram_objects.error = Some("Не удалось открыть форму записи".into());
            cx.notify();
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(win, cx)
                .auto_grow(1, 5)
                .placeholder(match mode {
                    Mode::Comment => "Комментарий",
                    Mode::LinkPage => "Название или ID страницы",
                    Mode::LinkTask => "ID задачи или её адрес в Сёме",
                })
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        self.wiki.diagram_objects.draft = Some(Draft {
            page: page.id.clone(),
            version: page.version,
            scope: scope.clone(),
            mode,
            label: label.to_owned(),
            input: input.clone(),
            comment_id: STANDARD_NO_PAD.encode(bytes),
            time: jiff::Timestamp::now().as_second(),
        });
        self.wiki.diagram_objects.error = None;
        input.update(cx, |field, cx| field.focus(win, cx));
        cx.notify();
    }

    fn save_diagram_entry(&mut self, page: &WikiPage, record: Record, cx: &mut Context<Self>) {
        if self.busy || self.wiki.editor.is_some() || page.version <= 0 {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(displayed) = self
            .doc
            .as_ref()
            .and_then(|doc| doc.wiki.as_ref())
            .map(|wiki| &wiki.current)
        else {
            return;
        };
        if displayed.id != page.id
            || displayed.version != page.version
            || displayed.body != page.body
        {
            self.wiki.diagram_objects.error =
                Some("Страница изменилась. Сверьте её версию перед сохранением.".into());
            cx.notify();
            return;
        }
        let changed = match insert_record(page, &record) {
            Ok(Some(changed)) => changed,
            Ok(None) => {
                self.wiki.diagram_objects.draft = None;
                self.wiki.diagram_objects.error = None;
                cx.notify();
                return;
            }
            Err(error) => {
                self.wiki.diagram_objects.error = Some(error);
                cx.notify();
                return;
            }
        };
        let asked = self.screen.clone();
        let request = ActionRequest {
            action: "desk_wiki_save".into(),
            target: format!("{}~{}", page.id, page.version),
            screen: asked.clone(),
            params: params(&changed),
            ..Default::default()
        };
        self.busy = true;
        self.wiki.diagram_objects.error = None;
        self.request_generation += 1;
        let generation = self.request_generation;
        let task_ref = match &record.value {
            Value::Task { id } => Some(format!("tasks:personal~edit:{id}")),
            _ => None,
        };
        let project = page.project.clone();
        let task = cx.background_executor().spawn(async move {
            if let Some(address) = task_ref {
                let Fetched::Changed(doc, _) = client.screen(&address, "", None)? else {
                    return Err(anyhow::anyhow!("Сёма не подтвердила доступ к задаче"));
                };
                if !doc.components.iter().any(|form| {
                    form.id == "personal-task"
                        && form
                            .fields
                            .iter()
                            .any(|field| field.name == "project" && field.value == project)
                }) {
                    return Err(anyhow::anyhow!(
                        "Привязать можно задачу из проекта этой схемы"
                    ));
                }
            }
            client.action(&request)
        });
        cx.spawn(async move |desk, cx| {
            let result = task.await;
            let _ = desk.update(cx, |desk, cx| {
                if desk.request_generation != generation || desk.screen != asked {
                    return;
                }
                desk.busy = false;
                match result {
                    Ok(mut doc)
                        if doc.wiki.as_ref().is_some_and(|wiki| {
                            wiki.current.id == changed.id
                                && wiki.current.version == changed.version + 1
                                && wiki.current.body == changed.body
                        }) =>
                    {
                        desk.wiki.diagram_objects.draft = None;
                        // Сохранение дописывает @проект к адресу. Это та же
                        // страница, поэтому оставляем выбранный объект открытым.
                        doc.screen.clone_from(&asked);
                        desk.sync_screen(doc, None, asked, cx);
                    }
                    Ok(_) => {
                        desk.wiki.diagram_objects.error =
                            Some("Сёма не подтвердила новую версию страницы".into())
                    }
                    Err(error) => desk.wiki.diagram_objects.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn diagram_entry_form(
        &self,
        page: &WikiPage,
        scope: &Scope,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let draft = self
            .wiki
            .diagram_objects
            .draft
            .as_ref()
            .filter(|draft| draft.page == page.id && draft.scope == *scope)?;
        let value = draft.input.read(cx).value().trim().to_owned();
        let stale = draft.version != page.version;
        let mut form = v_flex().gap(px(6.)).child(Textarea::new(&draft.input));
        let button =
            |label, id: &'static str| Button::new(id).small().label(label).disabled(self.busy);
        let mut controls = h_flex().gap(px(6.)).flex_wrap();
        if stale {
            let page = page.clone();
            let scope = scope.clone();
            form = form.child(text(
                "Страница изменилась. Сверьте схему перед сохранением записи.",
                13.,
                pal::MUTED,
            ));
            controls = controls.child(
                button("Использовать эту версию", "diagram-note-rebase").on_click(cx.listener(
                    move |desk, _, _, cx| {
                        if let Some(draft) = desk.wiki.diagram_objects.draft.as_mut()
                            && draft.page == page.id
                            && draft.scope == scope
                        {
                            draft.version = page.version;
                            desk.wiki.diagram_objects.error = None;
                            cx.notify();
                        }
                    },
                )),
            );
        } else {
            match draft.mode {
                Mode::Comment | Mode::LinkTask => {
                    let entry = if draft.mode == Mode::Comment {
                        (!value.is_empty() && value.chars().count() <= 4000).then(|| {
                            Value::Comment {
                                id: draft.comment_id.clone(),
                                text: value.clone(),
                                time: draft.time,
                            }
                        })
                    } else {
                        task_id(&value).map(|id| Value::Task { id: id.into() })
                    };
                    if let Some(value) = entry {
                        let record = Record {
                            scope: scope.clone(),
                            value,
                        };
                        let page = page.clone();
                        controls =
                            controls.child(button("Сохранить", "diagram-note-save").on_click(
                                cx.listener(move |desk, _, _, cx| {
                                    desk.save_diagram_entry(&page, record.clone(), cx)
                                }),
                            ));
                    } else if !value.is_empty() {
                        form = form.child(text(
                            if draft.mode == Mode::Comment {
                                "Комментарий должен быть не длиннее 4000 знаков."
                            } else {
                                "Введите ID или адрес задачи из Сёмы."
                            },
                            13.,
                            pal::MUTED,
                        ));
                    }
                }
                Mode::LinkPage => {
                    if let Some(wiki) = self.doc.as_ref().and_then(|doc| doc.wiki.as_ref()) {
                        let query = value.to_lowercase();
                        for (i, candidate) in wiki
                            .pages
                            .iter()
                            .filter(|candidate| {
                                candidate.id != page.id
                                    && candidate.project == page.project
                                    && (query == candidate.id.to_lowercase()
                                        || candidate.title.to_lowercase().contains(&query))
                            })
                            .take(8)
                            .enumerate()
                        {
                            let page = page.clone();
                            let record = Record {
                                scope: scope.clone(),
                                value: Value::Document {
                                    id: candidate.id.clone(),
                                },
                            };
                            form = form.child(
                                Button::new(eid(format!("diagram-note-page-{i}")))
                                    .small()
                                    .ghost()
                                    .label(s(&candidate.title))
                                    .tooltip(s(&candidate.id))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |desk, _, _, cx| {
                                        desk.save_diagram_entry(&page, record.clone(), cx)
                                    })),
                            );
                        }
                    }
                }
            }
        }
        controls = controls
            .child(
                button("Обновить страницу", "diagram-note-refresh")
                    .ghost()
                    .on_click(cx.listener(|desk, _, _, cx| desk.load(desk.screen.clone(), cx))),
            )
            .child(
                button("Отмена", "diagram-note-cancel")
                    .ghost()
                    .on_click(cx.listener(|desk, _, _, cx| {
                        desk.wiki.diagram_objects.draft = None;
                        desk.wiki.diagram_objects.error = None;
                        cx.notify();
                    })),
            );
        Some(form.child(controls))
    }

    pub(in crate::view) fn diagram_action_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let draft = self.wiki.diagram_objects.draft.as_ref()?;
        let page = &self.doc.as_ref()?.wiki.as_ref()?.current;
        let error = self.wiki.diagram_objects.error.as_deref();
        let form = self.diagram_entry_form(page, &draft.scope, cx)?;
        Some(
            div()
                .id("diagram-action-overlay")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x00000048))
                .occlude()
                .capture_key_down(cx.listener(|desk, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" && !desk.busy {
                        desk.wiki.diagram_objects.draft = None;
                        desk.wiki.diagram_objects.error = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    v_flex()
                        .id("diagram-action-form")
                        .w(px(520.))
                        .max_w(relative(0.94))
                        .max_h(relative(0.94))
                        .overflow_y_scroll()
                        .min_w_0()
                        .gap(px(10.))
                        .p(px(16.))
                        .rounded(px(11.))
                        .border_1()
                        .border_color(c(pal::BORDER))
                        .bg(c(pal::CARD))
                        .child(
                            text(
                                match draft.mode {
                                    Mode::Comment => "Комментарий",
                                    Mode::LinkPage => "Привязать страницу",
                                    Mode::LinkTask => "Привязать задачу",
                                },
                                18.,
                                pal::TEXT,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(text(&draft.label, 14., pal::MUTED).whitespace_normal())
                        .child(form)
                        .when_some(error, |panel, error| {
                            panel.child(text(error, 13., pal::ALERT).whitespace_normal())
                        }),
                )
                .into_any_element(),
        )
    }

    pub(in crate::view::wiki) fn diagram_object_panel(
        &self,
        page: &WikiPage,
        block: &diagrams::Block,
        diagram: &str,
        cell: &str,
        label: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.diagram_records_panel(page, block, diagram, Some(cell), label, cx)
            .into_any_element()
    }

    pub(in crate::view::wiki) fn diagram_discussion_panel(
        &self,
        page: &WikiPage,
        block: &diagrams::Block,
        diagram: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.diagram_records_panel(page, block, diagram, None, "Обсуждение схемы", cx)
            .into_any_element()
    }

    fn diagram_records_panel(
        &self,
        page: &WikiPage,
        block: &diagrams::Block,
        diagram: &str,
        cell: Option<&str>,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let scope = Scope::new(diagram, cell);
        let (_, records) = prefix_records(&page.body);
        let editable = self.wiki.editor.is_none() && page.version > 0 && !self.busy;
        let title = if label.is_empty() {
            cell.unwrap_or("Обсуждение схемы")
        } else {
            label
        };
        let linked_tasks: HashMap<_, _> = self
            .linked_diagram_tasks(page, diagram, cell)
            .into_iter()
            .collect();
        let shown: Vec<_> = records
            .iter()
            .filter(|record| record.scope == scope)
            .collect();
        let count = shown.len() + linked_tasks.keys().filter(|id| {
            !shown.iter().any(|entry| matches!(&entry.value, Value::Task { id: linked_id } if linked_id == *id))
        }).count();
        let expanded = self.wiki.diagram_objects.discussions.contains(&scope);
        let key = format!("{}-{}", block.range.start, cell.is_some());
        let selected_scope = scope.clone();
        let mut header = h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(4.))
            .child(
                Button::new(eid(format!("diagram-discussion-{key}")))
                    .small()
                    .ghost()
                    .selected(expanded)
                    .label(s(&format!("{} · {count}", title)))
                    .tooltip(if expanded {
                        "Свернуть обсуждение"
                    } else {
                        "Открыть обсуждение"
                    })
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        let discussions = &mut desk.wiki.diagram_objects.discussions;
                        if !discussions.remove(&selected_scope) {
                            discussions.insert(selected_scope.clone());
                        }
                        cx.notify();
                    })),
            );
        if editable {
            let owner = cx.weak_entity();
            let (page, diagram, cell, label) = (
                page.clone(),
                diagram.to_owned(),
                cell.map(str::to_owned),
                label.to_owned(),
            );
            header = header.child(
                Button::new(eid(format!("diagram-actions-{key}")))
                    .small()
                    .ghost()
                    .label("⋯")
                    .accessibility_label(s(&format!("Действия · {title}")))
                    .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                        for action in DiagramAction::ALL {
                            let (owner, page, diagram, cell, label) = (
                                owner.clone(),
                                page.clone(),
                                diagram.clone(),
                                cell.clone(),
                                label.clone(),
                            );
                            menu = menu.item(PopupMenuItem::new(action.label()).on_click(
                                move |_, win, cx| {
                                    let _ = owner.update(cx, |desk, cx| {
                                        desk.open_diagram_object_action(
                                            &page,
                                            &diagram,
                                            cell.as_deref().map(|id| (id, label.as_str())),
                                            action,
                                            win,
                                            cx,
                                        );
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            );
        }
        let mut panel = v_flex().gap(px(6.)).min_w_0().child(header);
        if !expanded {
            return panel;
        }
        if count == 0 {
            panel = panel.child(text("Записей пока нет", 13., pal::MUTED).px(px(6.)));
        }
        let mut displayed_tasks = HashSet::new();
        for (i, record) in shown.into_iter().enumerate() {
            match &record.value {
                Value::Comment {
                    text: comment,
                    time,
                    ..
                } => {
                    let mut note = v_flex()
                        .gap(px(4.))
                        .p(px(8.))
                        .rounded(px(7.))
                        .bg(c(pal::BG))
                        .child(text(comment, 14., pal::TEXT).whitespace_normal())
                        .child(text(&properties::stamp(*time), 12., pal::MUTED));
                    if editable {
                        let (page, block, scope, comment) =
                            (page.clone(), block.clone(), scope.clone(), comment.clone());
                        note =
                            note.child(
                                h_flex().child(
                                    Button::new(eid(format!(
                                        "diagram-suggest-{}-{i}",
                                        block.range.start
                                    )))
                                    .small()
                                    .ghost()
                                    .label("Попросить агента предложить правку")
                                    .on_click(cx.listener(move |desk, _, _, cx| {
                                        desk.request_diagram_proposal(
                                            &page,
                                            &block,
                                            &scope.diagram,
                                            scope.cell.as_deref(),
                                            &comment,
                                            cx,
                                        );
                                    })),
                                ),
                            );
                    }
                    panel = panel.child(note);
                }
                Value::Document { id } | Value::Task { id } => {
                    let (target, link) = match &record.value {
                        Value::Document { .. } => {
                            let title = self
                                .doc
                                .as_ref()
                                .and_then(|doc| doc.wiki.as_ref())
                                .and_then(|wiki| {
                                    wiki.pages.iter().find(|candidate| candidate.id == *id)
                                })
                                .map(|candidate| candidate.title.as_str())
                                .unwrap_or(id);
                            (view(id), format!("Вики · {title}"))
                        }
                        _ => {
                            displayed_tasks.insert(id.clone());
                            let name = linked_tasks.get(id).unwrap_or(id);
                            (
                                format!("tasks:personal~edit:{id}"),
                                format!("Задача · {name}"),
                            )
                        }
                    };
                    panel = panel.child(
                        h_flex().child(
                            Button::new(eid(format!("diagram-link-{}-{i}", block.range.start)))
                                .small()
                                .ghost()
                                .label(s(&link))
                                .on_click(cx.listener(move |desk, _, _, cx| {
                                    desk.navigate(target.clone(), cx)
                                })),
                        ),
                    );
                }
            }
        }
        let mut related: Vec<_> = linked_tasks
            .into_iter()
            .filter(|(id, _)| !displayed_tasks.contains(id))
            .collect();
        related
            .sort_by(|(left_id, left), (right_id, right)| (left, left_id).cmp(&(right, right_id)));
        for (id, name) in related {
            let target = format!("tasks:personal~edit:{id}");
            panel = panel.child(
                h_flex().child(
                    Button::new(eid(format!("diagram-task-{}-{id}", block.range.start)))
                        .small()
                        .ghost()
                        .label(s(&format!("Задача · {name}")))
                        .on_click(
                            cx.listener(move |desk, _, _, cx| desk.navigate(target.clone(), cx)),
                        ),
                ),
            );
        }
        if let Some(proposal) = self.diagram_proposal_panel(page, block, diagram, cell, cx) {
            panel = panel.child(proposal);
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Record, Scope, Value, WikiPage, body_start, insert_record, prefix_records, task_id,
    };

    #[test]
    fn versioned_markdown_records_are_lossless_and_scoped_by_identity() {
        let page = WikiPage {
            body: "---\ntags: test\n---\n\nТекст\n".into(),
            version: 5,
            ..Default::default()
        };
        let make = |diagram, cell| Record {
            scope: Scope::new(diagram, cell),
            value: Value::Comment {
                id: "x".into(),
                text: "Комментарий с --> внутри\nи кавычками".into(),
                time: 1,
            },
        };
        let a = make("diagram", Some("1"));
        let b = make("diagram", Some("2"));
        let d = make("diagram", None);
        let e = make("other", Some("1"));
        let changed = [&a, &b, &d, &e]
            .into_iter()
            .fold(page.clone(), |page, item| {
                insert_record(&page, item).unwrap().unwrap()
            });
        assert_eq!(changed.version, page.version);
        assert_eq!(&changed.body[body_start(&changed.body)..], "\nТекст\n");
        assert_eq!(prefix_records(&changed.body).1, [e, d, b, a.clone()]);
        assert!(insert_record(&changed, &a).unwrap().is_none());
    }

    #[test]
    fn comment_preserves_large_page_content() {
        let page = WikiPage {
            body: "x".repeat(500 * 1024),
            version: 1,
            ..Default::default()
        };
        let record = Record {
            scope: Scope::new("diagram", Some("node")),
            value: Value::Comment {
                id: "c".into(),
                text: "замечание".into(),
                time: 1,
            },
        };
        let changed = insert_record(&page, &record).unwrap().unwrap();
        assert_eq!(&changed.body[body_start(&changed.body)..], page.body);
    }

    #[test]
    fn links_accept_only_task_ids_and_internal_addresses() {
        assert_eq!(task_id("TASK123"), Some("TASK123"));
        assert_eq!(
            task_id("tasks:personal~edit:ABC123~working@project"),
            Some("ABC123")
        );
        assert!(task_id("http://example.test/task").is_none());
        assert!(task_id("a&next=other").is_none());
    }
}
