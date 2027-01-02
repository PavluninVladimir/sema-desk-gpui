use super::board_moves::{Drag, Stage};
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

const COLUMN_PAGE: usize = 6;
const PROJECT_PAGE: usize = 8;
const COLUMN_VIRTUAL_THRESHOLD: usize = 12;
const COLUMN_MIN: f32 = 156.;
const COLUMN_GAP: f32 = 8.;
const BOARD_MIN: f32 = 5. * COLUMN_MIN + 4. * COLUMN_GAP + 16.;

#[derive(Default)]
pub(super) struct State {
    per_column: HashMap<(String, usize), usize>,
    more_projects: usize,
    all_cards: bool,
    column_scroll: RefCell<HashMap<(String, usize), ColumnScroll>>,
    lane_scroll: RefCell<Option<(Vec<String>, ListState)>>,
    selection_scope: Option<(String, Stage)>,
}

struct ColumnScroll {
    indices: Rc<[usize]>,
    state: ListState,
}

impl State {
    fn limit(&self, project: &str, stage: Stage) -> usize {
        self.per_column
            .get(&(project.to_owned(), stage.index()))
            .copied()
            .unwrap_or(if self.all_cards {
                usize::MAX
            } else {
                COLUMN_PAGE
            })
    }

    fn show_more(&mut self, project: String, stage: Stage) {
        let n = self.limit(&project, stage).saturating_add(COLUMN_PAGE);
        self.per_column.insert((project, stage.index()), n);
    }

    fn set_column(&mut self, project: String, stage: Stage, all: bool) {
        self.per_column.insert(
            (project, stage.index()),
            if all { usize::MAX } else { COLUMN_PAGE },
        );
    }

    fn set_all_cards(&mut self, all: bool) {
        self.all_cards = all;
        self.per_column.clear();
    }

    fn project_limit(&self) -> usize {
        if self.all_cards {
            usize::MAX
        } else {
            PROJECT_PAGE.saturating_add(self.more_projects)
        }
    }

    fn lane_list(&self, ids: Vec<String>) -> ListState {
        let mut cached = self.lane_scroll.borrow_mut();
        let (old, list) = cached
            .get_or_insert_with(|| (Vec::new(), ListState::new(0, ListAlignment::Top, px(160.))));
        if *old != ids {
            list.reset(ids.len());
            *old = ids;
        }
        list.clone()
    }

    fn list_for(
        &self,
        project: &str,
        stage: Stage,
        indices: Vec<usize>,
    ) -> (ListState, Rc<[usize]>) {
        let key = (project.to_owned(), stage.index());
        let mut lists = self.column_scroll.borrow_mut();
        let column = lists.entry(key).or_insert_with(|| ColumnScroll {
            indices: Rc::from([]),
            state: ListState::new(0, ListAlignment::Top, px(120.)),
        });
        if column.indices.as_ref() != indices.as_slice() {
            if indices.starts_with(&column.indices) {
                let previous = column.indices.len();
                column
                    .state
                    .splice(previous..previous, indices.len() - previous);
            } else {
                column.state.reset(indices.len());
            }
            column.indices = indices.into();
        }
        (column.state.clone(), column.indices.clone())
    }
}

struct Lane<'a> {
    id: &'a str,
    name: &'a str,
    columns: [Vec<&'a Row>; 5],
}

fn lanes<'a>(rows: &[&'a Row]) -> Vec<Lane<'a>> {
    let mut groups = BTreeMap::new();
    for &row in rows {
        let group = groups
            .entry(row.source.project.as_str())
            .or_insert_with(|| Lane {
                id: &row.source.project,
                name: &row.source.name,
                columns: Default::default(),
            });
        group.columns[Stage::of(&row.item).index()].push(row);
    }
    let mut lanes: Vec<_> = groups.into_values().collect();
    lanes.sort_by_cached_key(|lane| (lane.name.to_lowercase(), lane.id));
    lanes
}

fn real_project(project: &str) -> bool {
    project
        .strip_prefix("tasks:personal@")
        .is_some_and(|id| !id.is_empty())
}

fn visible_rows<'a>(
    rows: &[&'a Row],
    board: &State,
    filters: &board_filters::State,
) -> Vec<&'a Row> {
    lanes(rows)
        .into_iter()
        .take(board.project_limit())
        .filter(|lane| !filters.collapsed(lane.id))
        .flat_map(|lane| {
            let id = lane.id;
            lane.columns
                .into_iter()
                .zip(Stage::ALL)
                .flat_map(move |(column, stage)| column.into_iter().take(board.limit(id, stage)))
        })
        .collect()
}

fn stage_palette(stage: Stage, dark: bool) -> (u32, u32) {
    match stage {
        Stage::Decisions => (pal::MUTED, pal::SUBTLE),
        Stage::Queued if dark => (0xD5BDFF, 0x3D2D57),
        Stage::Queued => (0x62369F, 0xF0E7FB),
        Stage::Running => (pal::ACCENT, pal::ACCENT_BG),
        Stage::Review => (pal::WARN, pal::WARN_BG),
        Stage::Done => (pal::OK, pal::OK_BG),
    }
}

fn colors(stage: Stage) -> (u32, u32) {
    stage_palette(stage, appearance::color(pal::BG) != pal::BG)
}

// Button sets nowrap on its contents. Lay out two real lines and add the
// ellipsis before handing them over to the widgets so the last word stays intact.
fn title_lines(title: &str, mut fits: impl FnMut(&str) -> bool) -> [String; 2] {
    let words: Vec<_> = title.split_whitespace().collect();
    let mut end = 0;
    let mut first = String::new();
    for word in &words {
        let candidate = if first.is_empty() {
            (*word).to_owned()
        } else {
            format!("{first} {word}")
        };
        if !fits(&candidate) {
            break;
        }
        first = candidate;
        end += 1;
    }
    let remaining = &words[end..];
    if remaining.is_empty() {
        return [first, String::new()];
    }
    // A word wider than the whole card must not turn into a cut-off fragment.
    if first.is_empty() {
        return ["…".into(), String::new()];
    }
    let rest = remaining.join(" ");
    if fits(&rest) {
        return [first, rest];
    }
    let mut second = String::from("…");
    let mut prefix = String::new();
    for word in remaining {
        let candidate = if prefix.is_empty() {
            (*word).to_owned()
        } else {
            format!("{prefix} {word}")
        };
        let truncated = format!("{candidate}…");
        if !fits(&truncated) {
            break;
        }
        prefix = candidate;
        second = truncated;
    }
    [first, second]
}

fn count_badge(stage: Stage, total: usize) -> Div {
    let (ink, background) = colors(stage);
    text(&total.to_string(), 12., ink)
        .flex_none()
        .font_weight(FontWeight::SEMIBOLD)
        .rounded(px(5.))
        .px(px(6.))
        .py(px(2.))
        .bg(c(background))
}

fn dot(color: u32) -> Div {
    div().size(px(7.)).flex_none().rounded(px(9.)).bg(c(color))
}

struct CardPreview(String);
impl Render for CardPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(208.))
            .p(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(pal::ACCENT))
            .bg(c(pal::CARD))
            .child(text(&self.0, 13., pal::TEXT).line_clamp(2))
    }
}

impl Desk {
    pub(super) fn openspec_batch_visible_rows<'a>(&'a self, cx: &App) -> Vec<&'a Row> {
        let state = &self.openspec;
        if !state.open || state.board_filters.mode != board_filters::Mode::Board {
            return Vec::new();
        }
        let query = state
            .search
            .as_ref()
            .map(|input| input.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let words: Vec<_> = query.split_whitespace().collect();
        let shown: Vec<_> = state
            .items
            .iter()
            .filter(|row| {
                state.board_filters.matches_in_view(row, state.all_projects) && row.matches(&words)
            })
            .collect();
        visible_rows(&shown, &state.board, &state.board_filters)
    }

    pub(super) fn openspec_board_marked(&self, row: &Row) -> bool {
        let state = &self.openspec;
        state
            .board
            .selection_scope
            .as_ref()
            .is_some_and(|(project, stage)| {
                project == &row.source.project && *stage == Stage::of(&row.item)
            })
            && state.batch_selection.contains(&row.key())
    }

    pub(super) fn openspec_board_drag_rows<'a>(&'a self, row: &'a Row, cx: &App) -> Vec<&'a Row> {
        if self.openspec_board_marked(row) {
            self.openspec_batch_rows(cx)
                .into_iter()
                .filter(|visible| self.openspec_board_marked(visible))
                .collect()
        } else {
            vec![row]
        }
    }

    pub(super) fn clear_openspec_board_selection(&mut self, cx: &mut Context<Self>) {
        self.openspec.board.selection_scope = None;
        self.openspec.batch_selection.clear();
        self.openspec.board_filters.clear_batch_label_input();
        cx.notify();
    }

    pub(super) fn mark_openspec_board_rows(
        &mut self,
        project: &str,
        stage: Stage,
        single: Option<&RowKey>,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if self.openspec.busy || self.busy || !real_project(project) {
            return;
        }
        let keys: Vec<_> = self
            .openspec_batch_rows(cx)
            .into_iter()
            .filter(|row| {
                row.source.project == project
                    && Stage::of(&row.item) == stage
                    && single.is_none_or(|key| row.has_key(key))
            })
            .map(Row::key)
            .collect();
        if keys.is_empty() {
            return;
        }
        let scope = (project.to_owned(), stage);
        if self.openspec.board.selection_scope.as_ref() != Some(&scope) {
            if !checked {
                return;
            }
            self.openspec.batch_selection.clear();
            self.openspec.board.selection_scope = Some(scope);
        }
        if checked {
            self.openspec.batch_selection.extend(keys);
        } else {
            for key in keys {
                self.openspec.batch_selection.remove(&key);
            }
        }
        self.openspec.board_filters.clear_batch_label_input();
        if self.openspec.batch_selection.is_empty() {
            self.openspec.board.selection_scope = None;
        }
        cx.notify();
    }

    fn select_openspec_board_card(&mut self, key: Option<RowKey>, cx: &mut Context<Self>) {
        self.openspec.selected = key;
        self.openspec.feedback = None;
        self.openspec.confirm_stop = false;
        self.openspec.walkthrough = None;
        self.openspec.history = None;
        self.openspec.move_confirmation = None;
        cx.notify();
    }

    fn openspec_board_card(
        &self,
        row: &Row,
        column_width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = row.key();
        let click_key = key.clone();
        let selected = self.openspec.selected.as_ref().is_some_and(|id| id == &key);
        let stage = Stage::of(&row.item);
        let (ink, _) = colors(stage);
        let description = format!(
            "{} · {}\n{}",
            service_wording(&row.item.title),
            stage.label(),
            row.location_tooltip()
        );
        let plan = service_wording(if row.item.plan_title.is_empty() {
            &row.item.change
        } else {
            &row.item.plan_title
        });
        let repo = if row.locations.len() > 1 {
            format!("{} · +{}", row.source.label, row.locations.len() - 1)
        } else {
            row.source.label.clone()
        };
        let mut typeface = font("Golos Text");
        typeface.weight = FontWeight::SEMIBOLD;
        let mut measure = cx.text_system().line_wrapper(typeface, px(13.));
        let can_select = real_project(&row.source.project);
        let title_width = column_width - px(if can_select { 61. } else { 36. });
        let title = title_lines(&service_wording(&row.item.title), |line| {
            measure
                .wrap_line(
                    &[LineFragment::text(line)],
                    title_width,
                    IndentAdjustment::NoIndent,
                )
                .next()
                .is_none()
        });
        let labels = self.openspec_board_label_chips(row);
        let button = Button::new(eid(format!(
            "board-card:{}:{}:{}:{}",
            key.0, key.1, key.2, key.3
        )))
        .ghost()
        .min_w_0()
        .flex_1()
        .h(px(if labels.is_some() { 109. } else { 91. }))
        .px(px(8.))
        .justify_start()
        .selected(selected)
        .tooltip(s(&description))
        .accessibility_label(s(&description.replace('\n', " · ")))
        .on_click(cx.listener(move |desk, _, _, cx| {
            desk.select_openspec_board_card(Some(click_key.clone()), cx);
        }))
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .gap(px(4.))
                .child(
                    v_flex()
                        .h(px(34.))
                        .min_w_0()
                        .flex_none()
                        .children(title.iter().map(|line| {
                            text(line, 13., pal::TEXT)
                                .font_family("Golos Text")
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(px(17.))
                                .whitespace_nowrap()
                        })),
                )
                .child(
                    h_flex()
                        .min_w_0()
                        .gap(px(4.))
                        .items_center()
                        .child(
                            text(&format!("{} · {plan}", row.item.number), 11., ink)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .when(!row.item.executor.is_empty(), |d| {
                            d.child(
                                text(review::executor_label(&row.item.executor), 11., pal::MUTED)
                                    .flex_none(),
                            )
                        }),
                )
                .child(text(&repo, 12., pal::MUTED).truncate())
                .children(labels),
        );
        let marked = self.openspec_board_marked(row);
        let project = row.source.project.clone();
        let mark_key = key.clone();
        let checkbox_label = s(&format!(
            "Выбрать пункт {}",
            service_wording(&row.item.title)
        ));
        let drag = self.openspec_drag(row, cx);
        div()
            .id(eid(format!(
                "board-tile:{}:{}:{}:{}",
                key.0, key.1, key.2, key.3
            )))
            .w_full()
            .flex_none()
            .rounded(px(8.))
            .border_1()
            .border_color(c(if selected || marked {
                pal::ACCENT
            } else {
                pal::BORDER
            }))
            .bg(c(pal::CARD))
            .hover(|tile| tile.border_color(c(pal::ACCENT)))
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| CardPreview(drag.title.clone()))
            })
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .when(can_select, |card| {
                        card.child(
                            div().flex_none().pl(px(7.)).pt(px(9.)).child(
                                Checkbox::new("batch-mark")
                                    .accessibility_label(checkbox_label)
                                    .checked(marked)
                                    .disabled(self.busy || self.openspec.busy)
                                    .on_change(cx.listener(move |desk, checked: &bool, _, cx| {
                                        desk.mark_openspec_board_rows(
                                            &project,
                                            stage,
                                            Some(&mark_key),
                                            *checked,
                                            cx,
                                        );
                                    })),
                            ),
                        )
                    })
                    .child(button),
            )
            .into_any_element()
    }

    fn openspec_board_column(
        &self,
        lane: &Lane<'_>,
        stage: Stage,
        indices: &HashMap<*const Row, usize>,
        column_width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = &lane.columns[stage.index()];
        let limit = self.openspec.board.limit(lane.id, stage);
        let (ink, background) = colors(stage);
        let visible = rows.len().min(limit);
        let marked = rows
            .iter()
            .take(limit)
            .filter(|row| self.openspec_board_marked(row))
            .count();
        let project = lane.id.to_owned();
        let select_label = s(&format!(
            "Выбрать видимые: {} · {}",
            lane.name,
            stage.label()
        ));
        let hover_project = lane.id.to_owned();
        let drop_project = lane.id.to_owned();
        let can_drop_project = lane.id.to_owned();
        let toggle = (rows.len() > COLUMN_PAGE).then(|| {
            let target = lane.id.to_owned();
            let expand = visible <= COLUMN_PAGE;
            let action = if expand {
                "Показать все карточки"
            } else {
                "Свернуть до шести карточек"
            };
            Button::new(eid(format!("board-toggle:{target}:{}", stage.index())))
                .small()
                .ghost()
                .w(px(24.))
                .tooltip(action)
                .accessibility_label(s(&format!("{action}: {} · {}", lane.name, stage.label())))
                .child(
                    Icon::default()
                        .path(if expand {
                            "icons/chevron-right.svg"
                        } else {
                            "icons/chevron-down.svg"
                        })
                        .size(px(15.))
                        .text_color(c(pal::MUTED)),
                )
                .on_click(cx.listener(move |desk, _, _, cx| {
                    desk.openspec
                        .board
                        .set_column(target.clone(), stage, expand);
                    cx.notify();
                }))
        });
        let mut column = v_flex()
            .id(eid(format!("board-stage:{}:{}", lane.id, stage.index())))
            .min_w(px(COLUMN_MIN))
            .flex_1()
            .min_h(px(94.))
            .flex_basis(px(0.))
            .p(px(7.))
            .gap(px(6.))
            .rounded(px(9.))
            .bg(c(pal::BG))
            .drag_over::<Drag>(move |style, drag, _, _| {
                if drag.can_move(&hover_project, stage) {
                    style.bg(c(background))
                } else {
                    style
                }
            })
            .can_drop(move |data, _, _| {
                data.downcast_ref::<Drag>()
                    .is_some_and(|drag| drag.can_move(&can_drop_project, stage))
            })
            .on_drop(cx.listener(move |desk, drag: &Drag, win, cx| {
                desk.drop_openspec_card(drag, &drop_project, stage, win, cx);
            }))
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .min_h(px(29.))
                    .px(px(4.))
                    .child(dot(ink))
                    .child(
                        text(stage.label(), 12., pal::TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(15.))
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal(),
                    )
                    .child(count_badge(stage, rows.len()))
                    .children(toggle),
            )
            .when(visible > 0 && real_project(lane.id), |column| {
                column.child(
                    Checkbox::new("batch-mark-column")
                        .checked(marked == visible)
                        .indeterminate(marked > 0 && marked < visible)
                        .disabled(self.busy || self.openspec.busy)
                        .label("Все видимые")
                        .accessibility_label(select_label)
                        .on_change(cx.listener(move |desk, checked: &bool, _, cx| {
                            desk.mark_openspec_board_rows(&project, stage, None, *checked, cx);
                        })),
                )
            });
        if visible > COLUMN_VIRTUAL_THRESHOLD {
            let item_indices: Vec<_> = rows[..visible]
                .iter()
                .map(|&row| indices[&(row as *const Row)])
                .collect();
            let (scroll, items) = self.openspec.board.list_for(lane.id, stage, item_indices);
            let owner = cx.entity().downgrade();
            let ticket = self.openspec.ticket;
            column = column.child(
                gpui_kit::list(scroll, move |index, _, cx| {
                    let Some(&row_index) = items.get(index) else {
                        return div().into_any_element();
                    };
                    owner
                        .update(cx, |desk, cx| {
                            if desk.openspec.ticket != ticket {
                                return div().into_any_element();
                            }
                            let Some(row) = desk.openspec.items.get(row_index) else {
                                return div().into_any_element();
                            };
                            div()
                                .w_full()
                                .pb(px(6.))
                                .child(desk.openspec_board_card(row, column_width, cx))
                                .into_any_element()
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .h(px(560.))
                .flex_none()
                .w_full(),
            );
        } else {
            for row in &rows[..visible] {
                column = column.child(self.openspec_board_card(row, column_width, cx));
            }
        }
        let left = rows.len().saturating_sub(visible);
        let id = stage.index();
        if left > 0 {
            let project = lane.id.to_owned();
            let expand = project.clone();
            column = column
                .child(
                    Button::new(eid(format!("board-more:{project}:{id}")))
                        .small()
                        .ghost()
                        .w_full()
                        .label(s(&format!("Ещё {}", left.min(COLUMN_PAGE))))
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.openspec.board.show_more(project.clone(), stage);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(eid(format!("board-show-all:{expand}:{id}")))
                        .small()
                        .ghost()
                        .w_full()
                        .label(s(&format!("Показать все ({})", rows.len())))
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.openspec.board.set_column(expand.clone(), stage, true);
                            cx.notify();
                        })),
                );
        }
        column.into_any_element()
    }

    fn openspec_board_lane(
        &self,
        lane: &Lane<'_>,
        indices: &HashMap<*const Row, usize>,
        column_width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = self.openspec.board_filters.collapsed(lane.id);
        let project = lane.id.to_owned();
        let total: usize = lane.columns.iter().map(Vec::len).sum();
        let mut header = h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new(eid(format!("board-project:{}", lane.id)))
                    .small()
                    .ghost()
                    .justify_start()
                    .tooltip(s(&format!("{} · Всего {total}", lane.name)))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(7.))
                            .child(
                                Icon::default()
                                    .path(if collapsed {
                                        "icons/chevron-right.svg"
                                    } else {
                                        "icons/chevron-down.svg"
                                    })
                                    .size(px(15.))
                                    .text_color(c(pal::MUTED)),
                            )
                            .child(
                                text(lane.name, 14., pal::TEXT)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(text(&format!("Всего {total}"), 11., pal::MUTED).flex_none()),
                    )
                    .accessibility_label(s(&format!(
                        "{} проект {} · Всего {total}",
                        if collapsed {
                            "Развернуть"
                        } else {
                            "Свернуть"
                        },
                        lane.name
                    )))
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.toggle_openspec_project(project.clone(), cx)
                    })),
            );
        if collapsed {
            let mut counters = h_flex().min_w_0().gap(px(4.)).items_center().flex_wrap();
            for stage in Stage::ALL {
                let (ink, _) = colors(stage);
                counters = counters.child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .px(px(3.))
                        .child(dot(ink))
                        .child(text(stage.label(), 11., pal::MUTED))
                        .child(count_badge(stage, lane.columns[stage.index()].len())),
                );
            }
            header = header.child(counters);
        }
        let lane_view = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(6.))
            .p(px(7.))
            .rounded(px(10.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::SURFACE))
            .child(header);
        if collapsed {
            return lane_view.into_any_element();
        }
        let mut columns = h_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .gap(px(COLUMN_GAP));
        for stage in Stage::ALL {
            columns =
                columns.child(self.openspec_board_column(lane, stage, indices, column_width, cx));
        }
        lane_view.child(columns).into_any_element()
    }

    pub(super) fn openspec_batch_toolbar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.openspec.batch_selection.is_empty() {
            return None;
        }
        let visible = self.openspec_batch_rows(cx);
        let mut marked = visible
            .into_iter()
            .filter(|row| self.openspec_board_marked(row));
        let first = marked.next()?;
        let count = 1 + marked.count();
        let drag = self.openspec_drag(first, cx);
        let project = first.source.project.clone();
        let origin = Stage::of(&first.item);
        let mut controls = h_flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .child(text(&format!("Выбрано {count}"), 12., pal::ACCENT))
            .child(
                Button::new("openspec-clear-batch")
                    .small()
                    .ghost()
                    .label("Снять выбор")
                    .on_click(
                        cx.listener(|desk, _, _, cx| desk.clear_openspec_board_selection(cx)),
                    ),
            );
        for stage in Stage::ALL {
            if drag.can_move(&project, stage) {
                let drag = drag.clone();
                let project = project.clone();
                let title = if origin == Stage::Decisions && stage == Stage::Queued {
                    "Утвердить".to_owned()
                } else {
                    format!("Переместить → {}", stage.label())
                };
                controls = controls.child(
                    Button::new(eid(format!("openspec-batch-move-{}", stage.index())))
                        .small()
                        .label(s(&title))
                        .disabled(self.busy || self.openspec.busy)
                        .on_click(cx.listener(move |desk, _, win, cx| {
                            desk.drop_openspec_card(&drag, &project, stage, win, cx)
                        })),
                );
            }
        }
        Some(
            controls
                .child(self.openspec_batch_labels_button(cx))
                .into_any_element(),
        )
    }

    pub(super) fn openspec_board(
        &self,
        rows: &[&Row],
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grouped = lanes(rows);
        let projects: Vec<_> = grouped.iter().map(|lane| lane.id.to_owned()).collect();
        let all_collapsed = !projects.is_empty()
            && projects
                .iter()
                .all(|id| self.openspec.board_filters.collapsed(id));
        let current = self
            .openspec
            .selected
            .as_ref()
            .and_then(|id| rows.iter().copied().find(|row| row.has_key(id)));
        let split = width >= px(1140.);
        let min_board = px(BOARD_MIN);
        let board_width = width
            - if split && current.is_some() {
                px(400.)
            } else {
                px(0.)
            };
        let column_width = (board_width.max(min_board) - px(16. + 4. * COLUMN_GAP)) / 5.;
        let limit = self.openspec.board.project_limit();
        let (shown_cards, total_cards, expanded) = grouped
            .iter()
            .enumerate()
            .filter(|(_, lane)| !self.openspec.board_filters.collapsed(lane.id))
            .flat_map(|(i, lane)| Stage::ALL.into_iter().map(move |stage| (i, lane, stage)))
            .fold(
                (0, 0, false),
                |(shown, total, expanded), (i, lane, stage)| {
                    let count = lane.columns[stage.index()].len();
                    let visible = if i < limit {
                        count.min(self.openspec.board.limit(lane.id, stage))
                    } else {
                        0
                    };
                    (
                        shown + visible,
                        total + count,
                        expanded || visible > COLUMN_PAGE,
                    )
                },
            );
        let indices: HashMap<_, _> = self
            .openspec
            .items
            .iter()
            .enumerate()
            .map(|(index, row)| (row as *const Row, index))
            .collect();
        let controls = h_flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(text(&format!("{} пунктов", rows.len()), 12., pal::MUTED))
            .when(shown_cards < total_cards, |d| {
                d.child(
                    Button::new("openspec-board-all-cards")
                        .small()
                        .ghost()
                        .label(s(&format!("Показать все карточки ({total_cards})")))
                        .tooltip("Во всех раскрытых проектах на доске")
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.openspec.board.set_all_cards(true);
                            cx.notify();
                        })),
                )
            })
            .when(expanded || self.openspec.board.all_cards, |d| {
                d.child(
                    Button::new("openspec-board-collapse-cards")
                        .small()
                        .ghost()
                        .label("Свернуть карточки")
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.openspec.board.set_all_cards(false);
                            cx.notify();
                        })),
                )
            })
            .when(!projects.is_empty(), |d| {
                d.child(
                    Button::new("openspec-board-all")
                        .small()
                        .ghost()
                        .label(if all_collapsed {
                            "Развернуть все проекты"
                        } else {
                            "Свернуть все проекты"
                        })
                        .on_click(cx.listener(move |desk, _, _, cx| {
                            desk.toggle_all_openspec_projects(projects.clone(), cx);
                        })),
                )
            });
        let scroll = if self.openspec.board.all_cards && grouped.len() > PROJECT_PAGE {
            let state = self
                .openspec
                .board
                .lane_list(grouped.iter().map(|lane| lane.id.to_owned()).collect());
            let snapshots: Vec<_> = grouped
                .iter()
                .map(|lane| {
                    (
                        lane.id.to_owned(),
                        lane.name.to_owned(),
                        lane.columns.each_ref().map(|column| {
                            column
                                .iter()
                                .map(|&row| indices[&(row as *const Row)])
                                .collect::<Vec<_>>()
                        }),
                    )
                })
                .collect();
            let owner = cx.entity().downgrade();
            let ticket = self.openspec.ticket;
            div()
                .id("openspec-board-all-scroll")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_x_scroll()
                .child(
                    gpui_kit::list(state, move |i, _, cx| {
                        let Some((id, name, columns)) = snapshots.get(i) else {
                            return div().into_any_element();
                        };
                        owner
                            .update(cx, |desk, cx| {
                                if desk.openspec.ticket != ticket {
                                    return div().into_any_element();
                                }
                                let lane = Lane {
                                    id,
                                    name,
                                    columns: columns.each_ref().map(|column| {
                                        column
                                            .iter()
                                            .filter_map(|&i| desk.openspec.items.get(i))
                                            .collect()
                                    }),
                                };
                                // Indices are enough for the inner virtual lists and
                                // are rebuilt only for the lane being laid out.
                                let indices = columns
                                    .iter()
                                    .flatten()
                                    .filter_map(|&i| {
                                        desk.openspec.items.get(i).map(|row| (row as *const Row, i))
                                    })
                                    .collect();
                                div()
                                    .w_full()
                                    .pb(px(9.))
                                    .child(desk.openspec_board_lane(
                                        &lane,
                                        &indices,
                                        column_width,
                                        cx,
                                    ))
                                    .into_any_element()
                            })
                            .unwrap_or_else(|_| div().into_any_element())
                    })
                    .size_full()
                    .min_w(min_board)
                    .min_h_0(),
                )
                .into_any_element()
        } else {
            let mut content = v_flex().w_full().min_w(min_board).gap(px(9.)).pb(px(10.));
            for lane in grouped.iter().take(limit) {
                content = content.child(self.openspec_board_lane(lane, &indices, column_width, cx));
            }
            if grouped.len() > limit {
                content = content.child(
                    h_flex().child(
                        Button::new("openspec-more-projects")
                            .ghost()
                            .label("Показать ещё проекты")
                            .on_click(cx.listener(|desk, _, _, cx| {
                                desk.openspec.board.more_projects = desk
                                    .openspec
                                    .board
                                    .more_projects
                                    .saturating_add(PROJECT_PAGE);
                                cx.notify();
                            })),
                    ),
                );
            }
            div()
                .id("openspec-board-scroll")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_scroll()
                .child(content)
                .into_any_element()
        };
        let main = v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(6.))
            .child(controls)
            .children(self.openspec_batch_toolbar(cx))
            .children(self.openspec_batch_move_panel(cx))
            .child(scroll);
        let mut region = h_flex()
            .relative()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .gap(px(10.))
            .overflow_hidden()
            .child(main);
        if let Some(row) = current {
            let key = row.key();
            let detail_id = eid(format!(
                "openspec-board-detail:{}:{}:{}:{}:{}",
                key.0,
                key.1,
                key.2,
                key.3,
                self.openspec.move_confirmation.is_some()
            ));
            let detail = v_flex()
                .w(px(390.))
                .min_w_0()
                .max_w(relative(0.96))
                .flex_none()
                .min_h_0()
                .h_full()
                .rounded(px(10.))
                .border_1()
                .border_color(c(pal::BORDER))
                .bg(c(pal::CARD))
                .child(
                    h_flex()
                        .px(px(11.))
                        .py(px(5.))
                        .justify_between()
                        .items_center()
                        .child(
                            text("Подробности", 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            Button::new("openspec-board-close-details")
                                .small()
                                .ghost()
                                .label("Закрыть")
                                .on_click(cx.listener(|desk, _, _, cx| {
                                    desk.select_openspec_board_card(None, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .id(detail_id)
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_y_scroll()
                        .child(self.openspec_card(row, cx)),
                );
            region = if split {
                region.child(detail)
            } else {
                region.child(
                    div()
                        .id("openspec-board-detail-overlay")
                        .absolute()
                        .inset_0()
                        .flex()
                        .justify_end()
                        .occlude()
                        .bg(rgba(0x00000022))
                        .child(detail),
                )
            };
        }
        region.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BOARD_MIN, COLUMN_PAGE, Row, Source, Stage, State, board_filters, lanes, location,
        stage_palette, title_lines, visible_rows,
    };
    #[test]
    fn russian_titles_wrap_at_words_with_an_ellipsis_on_the_second_line() {
        let title = "Проверить синхронизацию почтовых уведомлений и журнал операций";
        let [first, second] = title_lines(title, |candidate| candidate.chars().count() <= 26);
        assert_eq!(first, "Проверить синхронизацию");
        assert_eq!(second, "почтовых уведомлений и…");
        assert_eq!(
            title_lines("Сверить журнал операций", |candidate| candidate
                .chars()
                .count()
                <= 24),
            ["Сверить журнал операций", ""]
        );
    }

    #[test]
    fn queued_and_running_have_different_colors_in_each_theme() {
        for dark in [false, true] {
            let (queued, queued_background) = stage_palette(Stage::Queued, dark);
            let (working, working_background) = stage_palette(Stage::Running, dark);
            assert_ne!(queued, working);
            assert_ne!(queued_background, working_background);
        }
    }

    #[test]
    fn five_columns_fit_in_950_pixels_before_scrolling() {
        assert!(BOARD_MIN <= 950.);
        assert_eq!(Stage::ALL.len(), 5);
    }

    #[test]
    fn large_queue_retains_counts_and_project_boundaries_before_pagination() {
        let mut rows = Vec::new();
        for i in 0..1250 {
            let project = if i < 1240 { "A" } else { "B" };
            let source = Source {
                repo: "/shared".into(),
                project: format!("tasks:personal@{project}"),
                name: format!("Проект {project}"),
                label: "Код".into(),
            };
            let item = serde_json::from_value(serde_json::json!({
                "id": i.to_string(), "root": "/shared", "change": "demo", "number": "",
                "title": "Проверка", "revision": "r", "status": if i % 2 == 0 { "open" } else { "review" },
            })).unwrap();
            rows.push(Row {
                locations: vec![location::Location::from(&source)],
                source,
                item,
            });
        }
        let rows: Vec<_> = rows.iter().collect();
        let lanes = lanes(&rows);
        assert_eq!(lanes.len(), 2);
        let mut state = State::default();
        for (index, group) in lanes.iter().enumerate() {
            assert_eq!(
                group.columns.iter().map(Vec::len).sum::<usize>(),
                [1240, 10][index]
            );
            assert!(
                group
                    .columns
                    .iter()
                    .flatten()
                    .all(|row| row.source.project == group.id)
            );
        }
        assert_eq!(
            state.limit(lanes[0].id, Stage::of(&rows[0].item)),
            COLUMN_PAGE
        );
        let filters = board_filters::State::default();
        let initial = visible_rows(&rows, &state, &filters);
        assert_eq!(
            initial
                .iter()
                .filter(|row| row.source.project == "tasks:personal@A")
                .count(),
            12
        );
        assert_eq!(
            initial
                .iter()
                .filter(|row| row.source.project == "tasks:personal@B")
                .count(),
            10
        );
        state.show_more("tasks:personal@A".into(), Stage::Decisions);
        let expanded = visible_rows(&rows, &state, &filters);
        assert_eq!(
            expanded
                .iter()
                .filter(|row| row.source.project == "tasks:personal@A")
                .count(),
            18
        );
        let decision = Stage::of(&rows[0].item);
        state.set_column("tasks:personal@A".into(), decision, true);
        assert_eq!(visible_rows(&rows, &state, &filters).len(), 636);
        state.set_column("tasks:personal@A".into(), decision, false);
        assert_eq!(visible_rows(&rows, &state, &filters).len(), 22);
        state.set_all_cards(true);
        assert_eq!(visible_rows(&rows, &state, &filters).len(), 1250);
        state.set_column("tasks:personal@A".into(), decision, false);
        assert_eq!(visible_rows(&rows, &state, &filters).len(), 636);
        state.set_all_cards(false);
        assert_eq!(visible_rows(&rows, &state, &filters).len(), 22);
        let (scroll, _) = state.list_for("tasks:personal@A", decision, (0..1240).collect());
        assert_eq!(scroll.item_count(), 1240);
        let (scroll, items) = state.list_for("tasks:personal@A", decision, vec![42, 17]);
        assert_eq!(scroll.item_count(), 2);
        assert_eq!(&*items, &[42, 17]);
        let collapsed =
            serde_json::from_value(serde_json::json!({"collapsed":["tasks:personal@A"]})).unwrap();
        assert_eq!(visible_rows(&rows, &state, &collapsed).len(), 10);
    }
}
