use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

const STORAGE_KEY: &str = "zamyselBoard";
const LABELS_KEY: &str = "zamyselLabels";

static TITLE_TAG: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?u)(?:^|[^\w#])#([\p{L}\p{N}_-]+)").unwrap());

fn normalize_label(raw: &str) -> Option<String> {
    let v = raw.trim().trim_start_matches('#');
    (!v.is_empty()
        && v.chars().count() <= 48
        && v.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-')))
    .then(|| v.to_lowercase())
}

fn title_labels(title: &str) -> BTreeSet<String> {
    TITLE_TAG
        .captures_iter(title)
        .filter_map(|m| normalize_label(&m[1]))
        .collect()
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    #[default]
    Board,
    List,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
struct PlanKey {
    project: String,
    root: String,
    change: String,
}

impl From<&Row> for PlanKey {
    fn from(row: &Row) -> Self {
        Self {
            project: row.source.project.clone(),
            root: row.item.root.clone(),
            change: row.item.change.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
struct RepoKey {
    project: String,
    folder: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Filters {
    project: Option<String>,
    plan: Option<PlanKey>,
    repository: Option<RepoKey>,
    executor: Option<String>,
    labels: BTreeSet<String>,
    without_labels: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct State {
    pub(super) mode: Mode,
    #[serde(skip)]
    pub(super) fullscreen: bool,
    filters: Filters,
    collapsed: BTreeSet<String>,
    #[serde(skip)]
    labels: BTreeMap<RowKey, BTreeSet<String>>,
    #[serde(skip)]
    label_input: Option<(RowKey, Entity<InputState>)>,
    #[serde(skip)]
    batch_label_input: Option<(Vec<RowKey>, Entity<InputState>)>,
}

impl State {
    pub(super) fn from_space(dir: &Path) -> Self {
        let mut state: Self = crate::link::read_value(dir, STORAGE_KEY)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        let labels: Vec<(RowKey, BTreeSet<String>)> = crate::link::read_value(dir, LABELS_KEY)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        state.labels.extend(labels);
        state
    }

    pub(super) fn clear_batch_label_input(&mut self) {
        self.batch_label_input = None;
    }

    fn assigned_labels(&self, row: &Row) -> BTreeSet<String> {
        self.labels.get(&row.key()).cloned().unwrap_or_default()
    }

    fn labels_for(&self, row: &Row) -> BTreeSet<String> {
        let mut labels = title_labels(&row.item.title);
        if let Some(assigned) = self.labels.get(&row.key()) {
            labels.extend(assigned.iter().cloned());
        }
        labels
    }

    fn save_labels(&self, dir: &Path) -> anyhow::Result<()> {
        crate::link::save_value(
            dir,
            LABELS_KEY,
            serde_json::to_value(self.labels.iter().collect::<Vec<_>>())?,
        )
    }

    fn save(&self, dir: &Path) -> anyhow::Result<()> {
        crate::link::save_value(dir, STORAGE_KEY, serde_json::to_value(self)?)
    }

    pub(super) fn collapsed(&self, project: &str) -> bool {
        self.collapsed.contains(project)
    }

    fn toggle(&mut self, project: String) {
        if !self.collapsed.remove(&project) {
            self.collapsed.insert(project);
        }
    }

    fn toggle_all(&mut self, projects: Vec<String>) {
        if projects.iter().all(|project| self.collapsed(project)) {
            for project in projects {
                self.collapsed.remove(&project);
            }
        } else {
            self.collapsed.extend(projects);
        }
    }

    pub(super) fn matches(&self, row: &Row) -> bool {
        self.filters_match(row, true)
    }

    pub(super) fn matches_in_view(&self, row: &Row, all_projects: bool) -> bool {
        if all_projects {
            self.matches(row)
        } else {
            self.filters_match(row, false)
        }
    }

    fn filters_match(&self, row: &Row, all_projects: bool) -> bool {
        let project = &row.source.project;
        let f = &self.filters;

        (!all_projects || f.project.as_ref().is_none_or(|key| key == project))
            && f.plan
                .as_ref()
                .filter(|key| all_projects || &key.project == project)
                .is_none_or(|key| {
                    key.project == *project
                        && key.root == row.item.root
                        && key.change == row.item.change
                })
            && f.repository
                .as_ref()
                .filter(|key| all_projects || &key.project == project)
                .is_none_or(|key| {
                    key.project == *project
                        && (row.source.repo == key.folder
                            || row
                                .locations
                                .iter()
                                .any(|location| location.folder == key.folder))
                })
            && f.executor
                .as_ref()
                .is_none_or(|executor| *executor == row.item.executor)
            && ((f.labels.is_empty() && !f.without_labels) || {
                let labels = self.labels_for(row);
                f.without_labels && labels.is_empty() || !labels.is_disjoint(&f.labels)
            })
    }
}

#[derive(Clone, Copy)]
enum Field {
    Project,
    Plan,
    Repository,
    Executor,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Project => "Проект",
            Self::Plan => "План",
            Self::Repository => "Репозиторий",
            Self::Executor => "Исполнитель",
        }
    }

    fn all(self) -> &'static str {
        match self {
            Self::Project => "Все проекты",
            Self::Plan => "Все планы",
            Self::Repository => "Все репозитории",
            Self::Executor => "Все исполнители",
        }
    }

    fn clear(self, filters: &mut Filters) {
        match self {
            Self::Project => filters.project = None,
            Self::Plan => filters.plan = None,
            Self::Repository => filters.repository = None,
            Self::Executor => filters.executor = None,
        }
    }

    fn has(self, filters: &Filters) -> bool {
        match self {
            Self::Project => filters.project.is_some(),
            Self::Plan => filters.plan.is_some(),
            Self::Repository => filters.repository.is_some(),
            Self::Executor => filters.executor.is_some(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Value {
    Project(String),
    Plan(PlanKey),
    Repository(RepoKey),
    Executor(String),
}

impl Value {
    fn checked(&self, f: &Filters) -> bool {
        match self {
            Self::Project(key) => f.project.as_ref() == Some(key),
            Self::Plan(key) => f.plan.as_ref() == Some(key),
            Self::Repository(key) => f.repository.as_ref() == Some(key),
            Self::Executor(key) => f.executor.as_ref() == Some(key),
        }
    }

    fn apply(self, f: &mut Filters) {
        match self {
            Self::Project(key) => f.project = Some(key),
            Self::Plan(key) => f.plan = Some(key),
            Self::Repository(key) => f.repository = Some(key),
            Self::Executor(key) => f.executor = Some(key),
        }
    }

    fn qualifier(&self) -> &str {
        match self {
            Self::Project(id) | Self::Executor(id) => id,
            Self::Plan(plan) => &plan.root,
            Self::Repository(repo) => &repo.folder,
        }
    }
}

fn executor_label(executor: &str) -> &str {
    match executor {
        "" => "Без предпочтения",
        other => review::executor_label(other),
    }
}

fn options(field: Field, rows: &[Row], all_projects: bool) -> Vec<(Value, String)> {
    let mut choices = BTreeMap::new();
    for row in rows {
        let project = &row.source.project;
        let title = |label: &str| {
            if all_projects && row.source.name != label {
                format!("{} · {label}", row.source.name)
            } else {
                label.into()
            }
        };
        match field {
            Field::Project => {
                choices
                    .entry(Value::Project(project.clone()))
                    .or_insert_with(|| row.source.name.clone());
            }
            Field::Plan => {
                choices
                    .entry(Value::Plan(PlanKey::from(row)))
                    .or_insert_with(|| {
                        title(&service_wording(if row.item.plan_title.is_empty() {
                            &row.item.change
                        } else {
                            &row.item.plan_title
                        }))
                    });
            }
            Field::Repository => {
                let mut insert = |folder: &str, label: &str| {
                    choices
                        .entry(Value::Repository(RepoKey {
                            project: project.clone(),
                            folder: folder.into(),
                        }))
                        .or_insert_with(|| title(label));
                };
                insert(&row.source.repo, &row.source.label);
                for location in &row.locations {
                    insert(&location.folder, &location.repository);
                }
            }
            Field::Executor => {
                choices
                    .entry(Value::Executor(row.item.executor.clone()))
                    .or_insert_with(|| executor_label(&row.item.executor).into());
            }
        };
    }
    let mut counts = HashMap::new();
    for label in choices.values() {
        *counts.entry(label.clone()).or_insert(0_u32) += 1;
    }
    let mut choices = choices
        .into_iter()
        .map(|(value, label)| {
            let label = if counts[&label] > 1 {
                let suffix = match &value {
                    Value::Plan(plan) => format!("{} · {}", plan.change, value.qualifier()),
                    _ => value.qualifier().into(),
                };
                format!("{label} · {suffix}")
            } else {
                label
            };
            (value, label)
        })
        .collect::<Vec<_>>();
    choices.sort_by_cached_key(|(_, label)| label.to_lowercase());
    choices
}

fn openspec_label_chip(label: &str, width: f32) -> Div {
    text(label, 11., pal::ACCENT)
        .max_w(px(width))
        .truncate()
        .px(px(4.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(c(pal::ACCENT_BG))
}

impl Desk {
    fn save_openspec_board_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.openspec.board_filters.save(&self.profile.data) {
            self.error = Some(format!("Не сохранились настройки Замысла: {error:#}"));
        }
        cx.notify();
    }

    pub(super) fn toggle_openspec_project(&mut self, project: String, cx: &mut Context<Self>) {
        self.openspec.board_filters.toggle(project);
        self.clear_openspec_board_selection(cx);
        self.save_openspec_board_settings(cx);
    }

    pub(super) fn toggle_all_openspec_projects(
        &mut self,
        projects: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.openspec.board_filters.toggle_all(projects);
        self.clear_openspec_board_selection(cx);
        self.save_openspec_board_settings(cx);
    }

    fn update_openspec_filter(
        &mut self,
        change: impl FnOnce(&mut Filters),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.openspec.board_filters.filters);
        self.clear_openspec_board_selection(cx);
        self.openspec.offset = 0;
        if self.openspec.selected.as_ref().is_some_and(|key| {
            !self.openspec.items.iter().any(|row| {
                row.has_key(key)
                    && self
                        .openspec
                        .board_filters
                        .matches_in_view(row, self.openspec.all_projects)
            })
        }) {
            self.openspec.selected = None;
            self.openspec.feedback = None;
            self.openspec.confirm_stop = false;
            self.openspec.walkthrough = None;
            self.openspec.history = None;
        }
        self.save_openspec_board_settings(cx);
    }

    pub(super) fn openspec_label_chips(&self, row: &Row) -> AnyElement {
        let labels = self.openspec.board_filters.labels_for(row);
        h_flex()
            .flex_wrap()
            .min_w_0()
            .gap(px(4.))
            .children(
                labels
                    .iter()
                    .map(|label| openspec_label_chip(&format!("#{label}"), 116.)),
            )
            .into_any_element()
    }

    pub(super) fn openspec_board_label_chips(&self, row: &Row) -> Option<AnyElement> {
        let labels = self.openspec.board_filters.labels_for(row);
        Some(
            h_flex()
                .min_w_0()
                .gap(px(4.))
                .child(openspec_label_chip(&format!("#{}", labels.first()?), 66.))
                .when(labels.len() > 1, |row| {
                    row.child(openspec_label_chip(&format!("+{}", labels.len() - 1), 32.))
                })
                .into_any_element(),
        )
    }

    fn set_openspec_label(
        &mut self,
        keys: Vec<RowKey>,
        label: String,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.openspec.busy || keys.is_empty() {
            return;
        }
        let current = &self.openspec.board_filters;
        let mut next = current.labels.clone();
        for key in keys {
            if on {
                next.entry(key).or_default().insert(label.clone());
            } else if let Some(assigned) = next.get_mut(&key) {
                assigned.remove(&label);
                if assigned.is_empty() {
                    next.remove(&key);
                }
            }
        }
        let settings = &mut self.openspec.board_filters;
        let old = std::mem::replace(&mut settings.labels, next);
        if let Err(error) = settings.save_labels(&self.profile.data) {
            settings.labels = old;
            self.error = Some(format!("Не сохранились метки: {error:#}"));
        } else {
            settings.label_input = None;
            settings.batch_label_input = None;
            self.clear_openspec_board_selection(cx);
        }
        cx.notify();
    }

    pub(super) fn openspec_labels_editor(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.openspec.board_filters;
        let key = row.key();
        let input_key = key.clone();
        let assigned = settings.assigned_labels(row);
        let title_tags = title_labels(&row.item.title);
        let options: BTreeSet<_> = settings
            .labels
            .iter()
            .filter(|(other, _)| other.0 == key.0)
            .flat_map(|(_, tags)| tags.iter().cloned())
            .filter(|tag| !title_tags.contains(tag))
            .collect();
        let owner = cx.weak_entity();
        let controls = h_flex()
            .min_w_0()
            .flex_wrap()
            .gap(px(5.))
            .items_center()
            .child(self.openspec_label_chips(row))
            .child(
                Button::new("openspec-edit-labels")
                    .small()
                    .ghost()
                    .label("Метки…")
                    .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                        let mut menu = menu.max_h(px(320.));
                        let owner_new = owner.clone();
                        let key_new = key.clone();
                        menu = menu.item(PopupMenuItem::new("Новая метка…").on_click(
                            move |_, win, cx| {
                                let _ = owner_new.update(cx, |desk, cx| {
                                    let input = cx.new(|cx| {
                                        InputState::new(win, cx).placeholder("Название метки")
                                    });
                                    input.update(cx, |state, cx| state.focus(win, cx));
                                    desk.openspec.board_filters.label_input =
                                        Some((key_new.clone(), input));
                                    cx.notify();
                                });
                            },
                        ));
                        for tag in &options {
                            let tag = tag.clone();
                            let selected = assigned.contains(&tag);
                            let owner = owner.clone();
                            let key = key.clone();
                            menu = menu.item(
                                PopupMenuItem::new(format!("#{tag}"))
                                    .checked(selected)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |desk, cx| {
                                            desk.set_openspec_label(
                                                vec![key.clone()],
                                                tag.clone(),
                                                !selected,
                                                cx,
                                            )
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            );
        if let Some((key, input)) = settings
            .label_input
            .as_ref()
            .filter(|(key, _)| key == &input_key)
        {
            let key = key.clone();
            let input = input.clone();
            return v_flex().min_w_0().gap(px(4.)).child(controls)
                .child(h_flex().flex_wrap().items_center().gap(px(5.))
                    .child(div().min_w_0().w(px(185.)).child(Input::new(&input)))
                    .child(Button::new("openspec-add-label").small().label("Добавить")
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            if let Some(tag) = normalize_label(&input.read(cx).value()) {
                                desk.set_openspec_label(vec![key.clone()], tag, true, cx);
                            } else {
                                desk.error = Some("Введите метку до 48 знаков. Подойдут буквы, цифры, дефис и подчёркивание.".into());
                                cx.notify();
                            }
                        })))
                    .child(Button::new("openspec-cancel-label").small().ghost().label("Отмена")
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.openspec.board_filters.label_input = None;
                            cx.notify();
                        }))))
                    .into_any_element();
        }
        controls.into_any_element()
    }

    pub(super) fn openspec_batch_labels_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let button = Button::new("openspec-batch-labels")
            .small()
            .ghost()
            .label("Назначить метку…")
            .disabled(self.busy || self.openspec.busy)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let (keys, labels) = owner
                    .update(cx, |desk, cx| {
                        let keys: Vec<_> = desk
                            .openspec_batch_rows(cx)
                            .into_iter()
                            .filter(|row| desk.openspec_board_marked(row))
                            .map(Row::key)
                            .collect();
                        let labels: BTreeSet<_> =
                            keys.first().map_or_else(BTreeSet::new, |first| {
                                desk.openspec
                                    .items
                                    .iter()
                                    .filter(|row| row.source.project == first.0)
                                    .flat_map(|row| desk.openspec.board_filters.labels_for(row))
                                    .collect()
                            });
                        (keys, labels)
                    })
                    .unwrap_or_default();
                let input_owner = owner.clone();
                let input_keys = keys.clone();
                let mut menu =
                    menu.max_h(px(320.))
                        .item(
                            PopupMenuItem::new("Новая метка…").on_click(move |_, win, cx| {
                                let _ = input_owner.update(cx, |desk, cx| {
                                    let current: Vec<_> = desk
                                        .openspec_batch_rows(cx)
                                        .into_iter()
                                        .filter(|row| desk.openspec_board_marked(row))
                                        .map(Row::key)
                                        .collect();
                                    if !current.is_empty() && current == input_keys {
                                        let input = cx.new(|cx| {
                                            InputState::new(win, cx).placeholder("Название метки")
                                        });
                                        input.update(cx, |state, cx| state.focus(win, cx));
                                        desk.openspec.board_filters.batch_label_input =
                                            Some((current, input));
                                        cx.notify();
                                    }
                                });
                            }),
                        );
                for tag in labels {
                    let owner = owner.clone();
                    let keys = keys.clone();
                    menu = menu.item(PopupMenuItem::new(format!("#{tag}")).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |desk, cx| {
                                let current: Vec<_> = desk
                                    .openspec_batch_rows(cx)
                                    .into_iter()
                                    .filter(|row| desk.openspec_board_marked(row))
                                    .map(Row::key)
                                    .collect();
                                if current == keys {
                                    desk.set_openspec_label(current, tag.clone(), true, cx);
                                }
                            });
                        },
                    ));
                }
                menu
            })
            .into_any_element();
        let Some((keys, input)) = self.openspec.board_filters.batch_label_input.as_ref() else {
            return button;
        };
        let keys = keys.clone();
        let input = input.clone();
        h_flex().flex_wrap().min_w_0().gap(px(5.)).items_center()
            .child(button)
            .child(div().min_w_0().w(px(150.)).child(Input::new(&input)))
            .child(Button::new("openspec-add-batch-label").small().label("Назначить")
                .on_click(cx.listener(move |desk, _, _, cx| {
                    let current: Vec<_> = desk.openspec_batch_rows(cx).into_iter()
                        .filter(|row| desk.openspec_board_marked(row)).map(Row::key).collect();
                    if current != keys {
                        desk.openspec.board_filters.clear_batch_label_input();
                        cx.notify();
                        return;
                    }
                    if let Some(tag) = normalize_label(&input.read(cx).value()) {
                        desk.set_openspec_label(current, tag, true, cx);
                    } else {
                        desk.error = Some("Введите метку до 48 знаков. Подойдут буквы, цифры, дефис и подчёркивание.".into());
                        cx.notify();
                    }
                })))
            .child(Button::new("openspec-cancel-batch-label").small().ghost().label("Отмена")
                .on_click(cx.listener(|desk, _, _, cx| {
                    desk.openspec.board_filters.clear_batch_label_input();
                    cx.notify();
                })))
            .into_any_element()
    }

    fn openspec_labels_filter(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.openspec.board_filters;
        let selected = settings.filters.labels.clone();
        let without = settings.filters.without_labels;
        let chosen = selected
            .iter()
            .map(|tag| format!("#{tag}"))
            .chain(without.then_some("Без меток".into()))
            .collect::<Vec<_>>();
        let tooltip = if chosen.is_empty() {
            "Метки".into()
        } else {
            chosen.join(", ")
        };
        let label = if chosen.is_empty() {
            "Метки ▾".into()
        } else {
            let short: String = tooltip.chars().take(24).collect();
            format!(
                "Метки: {short}{} ▾",
                if short.len() < tooltip.len() {
                    "…"
                } else {
                    ""
                }
            )
        };
        let owner = cx.weak_entity();
        Button::new("openspec-filter-labels")
            .small()
            .ghost()
            .label(label)
            .selected(!chosen.is_empty())
            .tooltip(s(&tooltip))
            .accessibility_label(s(&format!("Метки: {tooltip}")))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut options = owner
                    .update(cx, |desk, _| {
                        let settings = &desk.openspec.board_filters;
                        desk.openspec
                            .items
                            .iter()
                            .flat_map(|row| settings.labels_for(row))
                            .collect::<BTreeSet<_>>()
                    })
                    .unwrap_or_default();
                options.extend(selected.iter().cloned());
                let reset = owner.clone();
                let none = owner.clone();
                let mut menu = menu
                    .max_h(px(340.))
                    .item(
                        PopupMenuItem::new("Все метки")
                            .checked(selected.is_empty() && !without)
                            .on_click(move |_, _, cx| {
                                let _ = reset.update(cx, |desk, cx| {
                                    desk.update_openspec_filter(
                                        |filters| {
                                            filters.labels.clear();
                                            filters.without_labels = false;
                                        },
                                        cx,
                                    )
                                });
                            }),
                    )
                    .item(PopupMenuItem::new("Без меток").checked(without).on_click(
                        move |_, _, cx| {
                            let _ = none.update(cx, |desk, cx| {
                                desk.update_openspec_filter(
                                    |filters| filters.without_labels = !filters.without_labels,
                                    cx,
                                )
                            });
                        },
                    ));
                for label in &options {
                    let owner = owner.clone();
                    let label = label.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("#{label}"))
                            .checked(selected.contains(&label))
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |desk, cx| {
                                    desk.update_openspec_filter(
                                        |filters| {
                                            if !filters.labels.remove(&label) {
                                                filters.labels.insert(label.clone());
                                            }
                                        },
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn openspec_board_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let board = &self.openspec.board_filters;
        let all_projects = self.openspec.all_projects;
        let mut toolbar = h_flex().flex_wrap().items_center().min_w_0().gap(px(5.));
        for (i, (mode, label)) in [(Mode::Board, "Доска"), (Mode::List, "Список")]
            .into_iter()
            .enumerate()
        {
            toolbar = toolbar.child(
                Button::new(eid(format!("zamysel-mode-{i}")))
                    .small()
                    .ghost()
                    .label(label)
                    .selected(board.mode == mode)
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if desk.openspec.board_filters.mode != mode {
                            desk.clear_openspec_board_selection(cx);
                        }
                        desk.openspec.board_filters.mode = mode;
                        desk.openspec.offset = 0;
                        desk.save_openspec_board_settings(cx);
                    })),
            );
        }
        let fields = [
            Field::Project,
            Field::Plan,
            Field::Repository,
            Field::Executor,
        ];
        for (i, field) in fields.into_iter().enumerate() {
            if matches!(field, Field::Project) && !all_projects {
                continue;
            }
            let choices = options(field, &self.openspec.items, all_projects);
            let filters = board.filters.clone();
            let chosen = choices.iter().find(|(value, _)| value.checked(&filters));
            let (label, tooltip) = match chosen {
                Some((_, name)) => {
                    let mut short = name.chars().take(24).collect::<String>();
                    if short.len() < name.len() { short.push('…'); }
                    (format!("{short} ▾"), name.clone())
                }
                None if field.has(&filters) && all_projects => (format!("{} ▾", field.label()), "Выбранный вариант недоступен. Сбросьте фильтр, чтобы показать остальные пункты.".into()),
                None => (format!("{} ▾", field.label()), field.label().into()),
            };
            let owner = cx.weak_entity();
            toolbar = toolbar.child(
                Button::new(eid(format!("zamysel-filter-{i}")))
                    .small()
                    .ghost()
                    .selected(chosen.is_some() || all_projects && field.has(&filters))
                    .label(label)
                    .tooltip(s(&tooltip))
                    .accessibility_label(s(field.label()))
                    .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                        let reset_owner = owner.clone();
                        let mut menu = menu.max_h(px(420.)).item(
                            PopupMenuItem::new(field.all())
                                .checked(!field.has(&filters))
                                .on_click(move |_, _, cx| {
                                    let _ = reset_owner.update(cx, |desk, cx| {
                                        desk.update_openspec_filter(
                                            |filters| field.clear(filters),
                                            cx,
                                        );
                                    });
                                }),
                        );
                        for (value, label) in &choices {
                            let checked = value.checked(&filters);
                            let value = value.clone();
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label.clone()).checked(checked).on_click(
                                    move |_, _, cx| {
                                        let value = value.clone();
                                        let _ = owner.update(cx, |desk, cx| {
                                            desk.update_openspec_filter(
                                                |filters| value.apply(filters),
                                                cx,
                                            );
                                        });
                                    },
                                ),
                            );
                        }
                        menu
                    }),
            );
        }
        toolbar = toolbar.child(self.openspec_labels_filter(cx));
        if fields.into_iter().any(|field| field.has(&board.filters))
            || !board.filters.labels.is_empty()
            || board.filters.without_labels
        {
            toolbar = toolbar.child(
                Button::new("zamysel-reset-filters")
                    .small()
                    .ghost()
                    .label("Сбросить фильтры")
                    .on_click(cx.listener(|desk, _, _, cx| {
                        desk.update_openspec_filter(|filters| *filters = Filters::default(), cx);
                    })),
            );
        }
        toolbar.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Mode, PlanKey, RepoKey, State, options};
    use crate::view::openspec::{Item, Row, Source, location::Location};

    fn row(project: &str, root: &str, repository: &str, executor: &str) -> Row {
        let source = Source {
            project: project.into(),
            repo: repository.into(),
            label: "Код".into(),
            name: "Одинаково".into(),
        };
        let other = Source {
            repo: format!("{repository}/menu"),
            label: "Меню macOS".into(),
            ..source.clone()
        };
        let item: Item = serde_json::from_value(serde_json::json!({
            "status":"open", "id":"id", "root":root, "change":"same", "number":"1",
            "title":"Тестовый пункт", "planTitle":"План", "revision":"rev", "executor":executor
        }))
        .unwrap();
        Row {
            locations: vec![Location::from(&source), Location::from(&other)],
            source,
            item,
        }
    }

    #[test]
    fn filters_use_exact_project_root_folders_and_executor() {
        let a = row("A", "/root", "/repo", "codex");
        let other_project = row("B", "/root", "/repo", "codex");
        let other_root = row("A", "/other", "/repo", "codex");
        let other_executor = row("A", "/root", "/repo", "pi");
        let mut state = State::default();
        state.filters.project = Some("A".into());
        state.filters.plan = Some(PlanKey::from(&a));
        state.filters.repository = Some(RepoKey {
            project: "A".into(),
            folder: "/repo/menu".into(),
        });
        state.filters.executor = Some("codex".into());
        assert!(state.matches(&a));
        assert!(!state.matches(&other_project));
        assert!(state.matches_in_view(&other_project, false));
        assert!(!state.matches(&other_root));
        assert!(!state.matches(&other_executor));
        assert_eq!(
            options(Field::Repository, &[a, other_project], true).len(),
            4
        );
    }

    #[test]
    fn labels_filter_is_or_with_untagged_and_and_with_other_filters() {
        let mut title = row("A", "/root", "/repo", "codex");
        title.item.title = "Разобрать #Почта, проверить #linux /path#не-метка".into();
        let assigned = row("A", "/other", "/repo", "codex");
        let other_project = row("B", "/other", "/repo", "codex");
        let other_root = row("A", "/another", "/repo", "pi");
        let mut state = State::default();
        state
            .labels
            .insert(assigned.key(), ["срочно".into()].into());
        state.filters.labels = ["почта".into(), "срочно".into()].into();
        assert_eq!(
            state.labels_for(&title),
            ["linux".into(), "почта".into()].into()
        );
        assert!(state.matches(&title));
        assert!(state.matches(&assigned));
        assert!(!state.matches(&other_project));
        assert!(!state.matches(&other_root));
        state.filters.without_labels = true;
        assert!(state.matches(&other_project));
        state.filters.executor = Some("codex".into());
        assert!(!state.matches(&other_root));
        assert_eq!(
            title.item.title,
            "Разобрать #Почта, проверить #linux /path#не-метка"
        );
    }

    #[test]
    fn private_preferences_survive_restart_and_scope_bulk_collapse() {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let base =
            std::env::temp_dir().join(format!("zamysel-board-{}", u64::from_ne_bytes(nonce)));
        let personal = base.join("personal");
        let work = base.join("work");
        crate::link::save_value(&personal, "keep", serde_json::json!(true)).unwrap();
        let mut state = State {
            mode: Mode::List,
            fullscreen: true,
            ..Default::default()
        };
        state.filters.executor = Some("claude".into());
        state.filters.labels.insert("test".into());
        state.filters.without_labels = true;
        let item = row("A", "/root", "/repo", "claude");
        state.labels.insert(item.key(), ["test".into()].into());
        state.save_labels(&personal).unwrap();
        state.toggle("other".into());
        state.toggle_all(vec!["A".into(), "B".into()]);
        state.save(&personal).unwrap();

        let mut restored = State::from_space(&personal);
        assert!(restored.mode == Mode::List && !restored.fullscreen);
        assert_eq!(restored.filters.executor.as_deref(), Some("claude"));
        assert!(restored.filters.labels.contains("test") && restored.filters.without_labels);
        assert!(restored.assigned_labels(&item).contains("test"));
        assert!(restored.collapsed("A") && restored.collapsed("B"));
        restored.toggle_all(vec!["A".into(), "B".into()]);
        assert!(
            !restored.collapsed("A") && !restored.collapsed("B") && restored.collapsed("other")
        );
        let work_state = State::from_space(&work);
        assert!(work_state.mode == Mode::Board && !work_state.collapsed("other"));
        assert!(work_state.filters.executor.is_none());
        assert!(work_state.assigned_labels(&item).is_empty());
        assert_eq!(crate::link::read_flag(&personal, "keep"), Some(true));
        std::fs::remove_dir_all(base).unwrap();
    }
}
