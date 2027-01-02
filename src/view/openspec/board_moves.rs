use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Decisions,
    Queued,
    Running,
    Review,
    Done,
}

impl Stage {
    pub(super) const ALL: [Self; 5] = [
        Self::Decisions,
        Self::Queued,
        Self::Running,
        Self::Review,
        Self::Done,
    ];

    pub(super) fn of(item: &Item) -> Self {
        match item.status {
            Status::Open => Self::Decisions,
            Status::Queued => Self::Queued,
            Status::Running => Self::Running,
            Status::Review => Self::Review,
            Status::Done => Self::Done,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Decisions => Status::Open,
            Self::Queued => return "Утверждено",
            Self::Running => Status::Running,
            Self::Review => Status::Review,
            Self::Done => Status::Done,
        }
        .label()
    }

    pub(super) fn index(self) -> usize {
        match self {
            Self::Decisions => 0,
            Self::Queued => 1,
            Self::Running => 2,
            Self::Review => 3,
            Self::Done => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    Approve,
    Cancel,
    Stop,
    Rework,
    Accept,
}

pub(super) fn allowed(from: Stage, target: Stage, stale: bool, can_accept: bool) -> Option<Move> {
    if stale {
        return None;
    }
    match (from, target) {
        (Stage::Decisions, Stage::Queued) => Some(Move::Approve),
        (Stage::Queued, Stage::Decisions) => Some(Move::Cancel),
        (Stage::Running, Stage::Decisions) => Some(Move::Stop),
        (Stage::Review, Stage::Queued) => Some(Move::Rework),
        (Stage::Review, Stage::Done) if can_accept => Some(Move::Accept),
        _ => None,
    }
}

impl Move {
    pub(super) fn action(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Cancel | Self::Stop => "cancel",
            Self::Rework => "rework",
            Self::Accept => "accept",
        }
    }

    pub(super) fn target(self) -> Stage {
        match self {
            Self::Approve | Self::Rework => Stage::Queued,
            Self::Cancel | Self::Stop => Stage::Decisions,
            Self::Accept => Stage::Done,
        }
    }

    fn source(self) -> Stage {
        match self {
            Self::Approve => Stage::Decisions,
            Self::Cancel => Stage::Queued,
            Self::Stop => Stage::Running,
            Self::Rework | Self::Accept => Stage::Review,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Approve => "Утвердить и поставить в очередь",
            Self::Cancel => "Снять с очереди",
            Self::Stop => "Подтвердить остановку",
            Self::Rework => "Вернуть на доработку",
            Self::Accept => "Принять",
        }
    }

    fn group_explanation(self) -> &'static str {
        match self {
            Self::Approve => {
                "Сёма свяжет отмеченные пункты с задачами проекта и поставит их в очередь."
            }
            Self::Cancel => "Все отмеченные пункты вернутся на согласование.",
            Self::Stop => {
                "Подтвердите остановку после завершения сеансов исполнителей и проверки их рабочих папок."
            }
            Self::Rework => "Один комментарий будет приложен ко всем отмеченным пунктам.",
            Self::Accept => {
                "Подтвердите, что проверили все отмеченные пункты. Сёма отметит их выполненными."
            }
        }
    }

    fn explanation(self) -> &'static str {
        match self {
            Self::Approve => "Сёма свяжет пункт с задачей проекта и поставит его в очередь.",
            Self::Cancel => "Пункт вернётся на согласование.",
            Self::Stop => {
                "Подтвердите остановку после завершения сеанса исполнителя и проверки его рабочей папки."
            }
            Self::Rework => "Оставьте исполнителю замечание для следующей попытки.",
            Self::Accept => "Подтвердите проверенный результат. Сёма отметит пункт выполненным.",
        }
    }
}

#[derive(Clone)]
struct GroupMember {
    snapshot: batch::Snapshot,
    stage: Stage,
    stale: bool,
    can_accept: bool,
}

impl GroupMember {
    fn from_row(row: &Row) -> Self {
        Self {
            snapshot: batch::Snapshot::from_row(row),
            stage: Stage::of(&row.item),
            stale: row.item.stale,
            can_accept: row.item.can_accept,
        }
    }

    fn permits(&self, operation: Move) -> bool {
        allowed(self.stage, operation.target(), self.stale, self.can_accept) == Some(operation)
    }
}

#[derive(Clone)]
pub(super) struct Drag {
    pub(super) title: String,
    key: RowKey,
    repo: String,
    revision: String,
    profile: String,
    screen: String,
    ticket: u64,
    stage: Stage,
    stale: bool,
    can_accept: bool,
    group: Vec<GroupMember>,
}

impl Drag {
    pub(super) fn can_move(&self, project: &str, target: Stage) -> bool {
        project
            .strip_prefix("tasks:personal@")
            .is_some_and(|id| !id.is_empty())
            && self.key.0 == project
            && self.operation(target).is_some()
    }

    fn operation(&self, target: Stage) -> Option<Move> {
        let operation = allowed(self.stage, target, self.stale, self.can_accept)?;
        self.group
            .iter()
            .all(|member| member.snapshot.key().0 == self.key.0 && member.permits(operation))
            .then_some(operation)
    }

    fn matches(&self, row: &Row) -> bool {
        row.has_key(&self.key)
            && row.source.repo == self.repo
            && row.item.revision == self.revision
            && Stage::of(&row.item) == self.stage
            && row.item.stale == self.stale
            && row.item.can_accept == self.can_accept
    }
}

pub(super) struct PendingMove {
    drag: Drag,
    target: Stage,
    operation: Move,
}

fn same_group<'a>(
    selected: &[&Row],
    cards: impl ExactSizeIterator<Item = &'a batch::Snapshot> + Clone,
) -> bool {
    cards.len() == selected.len()
        && selected
            .iter()
            .all(|row| cards.clone().filter(|card| card.matches(row)).count() == 1)
        && cards
            .into_iter()
            .all(|card| selected.iter().filter(|row| card.matches(row)).count() == 1)
}

impl Desk {
    fn openspec_move_selection<'a>(&'a self, anchor: &'a Row, cx: &App) -> Vec<&'a Row> {
        if self.openspec.board_filters.mode == board_filters::Mode::Board {
            return self.openspec_board_drag_rows(anchor, cx);
        }
        let selected = self.openspec_batch_visible_selected(cx);
        if selected.iter().any(|row| row.has_key(&anchor.key())) {
            selected
        } else {
            vec![anchor]
        }
    }

    pub(super) fn openspec_drag(&self, row: &Row, cx: &App) -> Drag {
        let selected = self.openspec_move_selection(row, cx);
        let group = if selected.len() > 1 {
            selected
                .into_iter()
                .map(GroupMember::from_row)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        Drag {
            title: if group.is_empty() {
                row.item.title.clone()
            } else {
                format!("Отмечено пунктов: {}", group.len())
            },
            key: row.key(),
            repo: row.source.repo.clone(),
            revision: row.item.revision.clone(),
            profile: self.profile.id.clone(),
            screen: self.screen.clone(),
            ticket: self.openspec.ticket,
            stage: Stage::of(&row.item),
            stale: row.item.stale,
            can_accept: row.item.can_accept,
            group,
        }
    }

    fn current_openspec_drag(&self, drag: &Drag, cx: &App) -> bool {
        if !self.visible.get()
            || !self.openspec.open
            || self.openspec.draft.is_some()
            || self.openspec.busy
            || self.busy
            || drag.profile != self.profile.id
            || drag.screen != self.screen
            || drag.ticket != self.openspec.ticket
        {
            return false;
        }
        let visible = self.openspec_batch_rows(cx);
        let Some(anchor) = visible.iter().copied().find(|row| drag.matches(row)) else {
            return false;
        };
        let selected = self.openspec_move_selection(anchor, cx);
        if drag.group.is_empty() {
            return selected.len() == 1;
        }
        same_group(&selected, drag.group.iter().map(|member| &member.snapshot))
    }

    pub(super) fn drop_openspec_card(
        &mut self,
        drag: &Drag,
        project: &str,
        target: Stage,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.openspec
            .problems
            .retain(|problem| !problem.starts_with("Перенос:"));
        let problem = if !self.current_openspec_drag(drag, cx) {
            "Перенос: состояние пункта изменилось. Обновите доску."
        } else if project != drag.key.0
            || project
                .strip_prefix("tasks:personal@")
                .is_none_or(str::is_empty)
        {
            "Перенос: пункт можно перемещать только в своём проекте."
        } else if let Some(operation) = drag.operation(target) {
            self.openspec.batch_confirmation = None;
            self.openspec.batch_feedback = None;
            if !drag.group.is_empty() {
                self.openspec.move_confirmation = None;
                self.openspec.feedback = None;
                self.openspec.confirm_stop = false;
                self.openspec.batch_confirmation = Some(batch::Confirmation {
                    cards: drag
                        .group
                        .iter()
                        .map(|member| member.snapshot.clone())
                        .collect(),
                    anchor: drag.key.clone(),
                    operation,
                    profile: drag.profile.clone(),
                    screen: drag.screen.clone(),
                    ticket: drag.ticket,
                });
                if operation == Move::Rework {
                    let input = cx.new(|cx| TextareaState::new(win, cx).auto_grow(2, 5));
                    cx.observe(&input, |_, _, cx| cx.notify()).detach();
                    self.openspec.batch_feedback = Some(input);
                }
                cx.notify();
                return;
            }
            self.openspec.selected = Some(drag.key.clone());
            self.openspec.feedback = None;
            self.openspec.confirm_stop = false;
            self.openspec.move_confirmation = Some(PendingMove {
                drag: drag.clone(),
                target,
                operation,
            });
            cx.notify();
            return;
        } else if drag.stage == target {
            return;
        } else {
            "Перенос: действие недоступно для одного или нескольких пунктов."
        };
        self.openspec.move_confirmation = None;
        self.openspec.batch_confirmation = None;
        self.openspec.batch_feedback = None;
        self.openspec.problems.push(problem.into());
        cx.notify();
    }

    fn current_openspec_batch(&self, pending: &batch::Confirmation, cx: &App) -> bool {
        if !self.visible.get()
            || !self.openspec.open
            || self.openspec.draft.is_some()
            || self.openspec.busy
            || self.busy
            || pending.profile != self.profile.id
            || pending.screen != self.screen
            || pending.ticket != self.openspec.ticket
        {
            return false;
        }
        let visible = self.openspec_batch_rows(cx);
        let Some(anchor) = visible
            .iter()
            .copied()
            .find(|row| row.has_key(&pending.anchor))
        else {
            return false;
        };
        let selected = self.openspec_move_selection(anchor, cx);
        same_group(&selected, pending.cards.iter())
            && selected.iter().all(|row| {
                row.source.project == pending.anchor.0
                    && allowed(
                        Stage::of(&row.item),
                        pending.operation.target(),
                        row.item.stale,
                        row.item.can_accept,
                    ) == Some(pending.operation)
            })
    }

    pub(super) fn openspec_batch_move_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pending = self.openspec.batch_confirmation.as_ref()?;
        let valid = self.current_openspec_batch(pending, cx);
        let operation = pending.operation;
        let has_comment = self
            .openspec
            .batch_feedback
            .as_ref()
            .is_some_and(|input| !input.read(cx).value().trim().is_empty());
        let list = v_flex()
            .id("openspec-batch-move-cards")
            .min_w_0()
            .max_h(px(180.))
            .overflow_y_scroll()
            .gap(px(4.))
            .children(
                pending
                    .cards
                    .iter()
                    .map(|card| text(&service_wording(card.title()), 14., pal::TEXT)),
            );
        let mut panel = v_flex()
            .id("openspec-batch-move")
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .p(px(12.))
            .border_1()
            .border_color(c(pal::BORDER))
            .rounded(px(8.))
            .bg(c(pal::SURFACE))
            .child(text(
                &format!("{} · пунктов: {}", operation.label(), pending.cards.len()),
                16.,
                pal::TEXT,
            ))
            .child(text(
                &format!(
                    "{} → {}",
                    operation.source().label(),
                    operation.target().label()
                ),
                14.,
                pal::MUTED,
            ))
            .child(list)
            .child(text(
                if valid {
                    operation.group_explanation()
                } else {
                    "Пункты или выделение изменились. Отмените перенос и начните заново."
                },
                14.,
                pal::TEXT,
            ));
        if let Some(input) = &self.openspec.batch_feedback {
            panel = panel
                .child(text("Общий комментарий к доработке", 14., pal::TEXT))
                .child(
                    Textarea::new(input)
                        .aria_label("Общий комментарий к доработке")
                        .disabled(!valid),
                );
        }
        Some(
            panel
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            Button::new("openspec-batch-move-confirm")
                                .label(operation.label())
                                .primary()
                                .disabled(!valid || operation == Move::Rework && !has_comment)
                                .on_click(cx.listener(|desk, _, _, cx| {
                                    desk.confirm_openspec_batch_move(cx)
                                })),
                        )
                        .child(
                            Button::new("openspec-batch-move-cancel")
                                .ghost()
                                .label("Отмена")
                                .on_click(cx.listener(|desk, _, _, cx| {
                                    desk.openspec.batch_confirmation = None;
                                    desk.openspec.batch_feedback = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn confirm_openspec_batch_move(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = &self.openspec.batch_confirmation else {
            return;
        };
        if !self.current_openspec_batch(pending, cx) {
            cx.notify();
            return;
        }
        let note = match pending.operation {
            Move::Stop => "stopped".into(),
            Move::Rework => {
                let Some(input) = &self.openspec.batch_feedback else {
                    return;
                };
                let note = input.read(cx).value().trim().to_owned();
                if note.is_empty() {
                    return;
                }
                note
            }
            _ => String::new(),
        };
        if let Some(pending) = self.openspec.batch_confirmation.take() {
            self.openspec.batch_feedback = None;
            self.execute_openspec_batch(pending, note, cx);
        }
    }

    pub(super) fn openspec_move_panel(
        &self,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pending = self
            .openspec
            .move_confirmation
            .as_ref()
            .filter(|pending| row.has_key(&pending.drag.key))?;
        let valid = self.current_openspec_drag(&pending.drag, cx)
            && allowed(
                Stage::of(&row.item),
                pending.target,
                row.item.stale,
                row.item.can_accept,
            ) == Some(pending.operation);
        let description = if valid {
            pending.operation.explanation()
        } else {
            "Состояние пункта изменилось. Перенесите его снова."
        };
        let label = if pending.operation == Move::Rework && self.openspec.feedback.is_none() {
            "Указать замечание"
        } else {
            pending.operation.label()
        };
        Some(
            v_flex()
                .gap(px(6.))
                .child(text(description, 14., pal::TEXT))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            Button::new("openspec-move-confirm")
                                .label(label)
                                .primary()
                                .disabled(!valid)
                                .on_click(cx.listener(|desk, _, win, cx| {
                                    desk.confirm_openspec_move(win, cx)
                                })),
                        )
                        .child(
                            Button::new("openspec-move-cancel")
                                .ghost()
                                .label("Отмена")
                                .on_click(cx.listener(|desk, _, _, cx| {
                                    desk.openspec.move_confirmation = None;
                                    desk.openspec.feedback = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn confirm_openspec_move(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = &self.openspec.move_confirmation else {
            return;
        };
        if !self.current_openspec_drag(&pending.drag, cx)
            || self.openspec.selected.as_ref() != Some(&pending.drag.key)
            || allowed(
                pending.drag.stage,
                pending.target,
                pending.drag.stale,
                pending.drag.can_accept,
            ) != Some(pending.operation)
        {
            self.openspec.move_confirmation = None;
            cx.notify();
            return;
        }
        let operation = pending.operation;
        let note = match operation {
            Move::Stop => "stopped".into(),
            Move::Rework => {
                let Some(input) = &self.openspec.feedback else {
                    self.openspec.feedback =
                        Some(cx.new(|cx| {
                            InputState::new(win, cx).placeholder("Что нужно доработать")
                        }));
                    cx.notify();
                    return;
                };
                let note = input.read(cx).value().trim().to_owned();
                if note.is_empty() {
                    return;
                }
                note
            }
            _ => String::new(),
        };
        self.openspec.move_confirmation = None;
        self.load_openspec(Some((operation.action(), note)), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Drag, GroupMember, Move, Row, Source, Stage, Status, allowed, batch, same_group};

    #[test]
    fn only_queue_actions_are_possible() {
        use Stage::*;
        let transitions = [
            (Decisions, Queued, Move::Approve),
            (Queued, Decisions, Move::Cancel),
            (Running, Decisions, Move::Stop),
            (Review, Queued, Move::Rework),
            (Review, Done, Move::Accept),
        ];
        for from in Stage::ALL {
            for target in Stage::ALL {
                let expected = transitions
                    .iter()
                    .find(|t| t.0 == from && t.1 == target)
                    .map(|t| t.2);
                assert_eq!(allowed(from, target, false, true), expected);
                assert_eq!(allowed(from, target, true, true), None);
            }
        }
        assert_eq!(allowed(Review, Done, false, false), None);
        assert_eq!(allowed(Review, Queued, false, false), Some(Move::Rework));
    }

    #[test]
    fn drop_filter_respects_project_and_review_approval() {
        let mut drag = Drag {
            title: "Задача".into(),
            key: (
                "tasks:personal@project-A".into(),
                "/project".into(),
                "change".into(),
                "item".into(),
            ),
            repo: "/project".into(),
            revision: "r1".into(),
            profile: "local".into(),
            screen: "board".into(),
            ticket: 1,
            stage: Stage::Review,
            stale: false,
            can_accept: true,
            group: Vec::new(),
        };
        assert!(drag.can_move("tasks:personal@project-A", Stage::Done));
        assert!(!drag.can_move("tasks:personal@project-B", Stage::Done));
        drag.can_accept = false;
        assert!(!drag.can_move("tasks:personal@project-A", Stage::Done));
        drag.stale = true;
        assert!(!drag.can_move("tasks:personal@project-A", Stage::Queued));
    }

    fn row(id: &str, project: &str, status: &str) -> Row {
        Row {
            source: Source {
                repo: "/project".into(),
                project: project.into(),
                name: "A".into(),
                label: String::new(),
            },
            item: serde_json::from_value(serde_json::json!({
                "id": id, "root": "/root", "change": "plan", "number": id, "title": "Проверка",
                "revision": "r1", "status": status, "canAccept": true
            }))
            .unwrap(),
            locations: Vec::new(),
        }
    }

    #[test]
    fn drag_snapshot_rejects_changed_revision_status_or_repo() {
        let mut row = row("item", "tasks:personal@A", "review");
        let drag = Drag {
            title: row.item.title.clone(),
            key: row.key(),
            repo: row.source.repo.clone(),
            revision: row.item.revision.clone(),
            profile: "local".into(),
            screen: "board".into(),
            ticket: 1,
            stage: Stage::of(&row.item),
            stale: row.item.stale,
            can_accept: row.item.can_accept,
            group: Vec::new(),
        };
        assert!(drag.matches(&row));
        row.item.revision = "r2".into();
        assert!(!drag.matches(&row));
        row.item.revision = "r1".into();
        row.item.status = Status::Running;
        assert!(!drag.matches(&row));
        row.item.status = Status::Review;
        row.source.repo = "/other".into();
        assert!(!drag.matches(&row));
    }
    #[test]
    fn group_requires_exact_current_members_and_revisions() {
        let a = row("a", "tasks:personal@A", "open");
        let mut b = row("b", "tasks:personal@A", "open");
        let c = row("c", "tasks:personal@A", "open");
        let snapshots = [batch::Snapshot::from_row(&a), batch::Snapshot::from_row(&b)];
        assert!(same_group(&[&a, &b], snapshots.iter()));
        assert!(same_group(&[&b, &a], snapshots.iter()));
        assert!(!same_group(&[&a], snapshots.iter()));
        assert!(!same_group(&[&a, &c], snapshots.iter()));
        assert!(!same_group(&[&a, &a], snapshots.iter()));
        let duplicate = [snapshots[0].clone(), snapshots[0].clone()];
        assert!(!same_group(&[&a, &b], duplicate.iter()));
        b.item.revision = "r2".into();
        assert!(!same_group(&[&a, &b], snapshots.iter()));
    }

    #[test]
    fn approve_group_cannot_mix_projects_stages_or_stale_cards() {
        let a = row("a", "tasks:personal@A", "open");
        let mut b = row("b", "tasks:personal@A", "open");
        let mut drag = Drag {
            title: a.item.title.clone(),
            key: a.key(),
            repo: a.source.repo.clone(),
            revision: a.item.revision.clone(),
            profile: "local".into(),
            screen: "board".into(),
            ticket: 1,
            stage: Stage::Decisions,
            stale: false,
            can_accept: true,
            group: vec![GroupMember::from_row(&a), GroupMember::from_row(&b)],
        };
        assert!(drag.can_move("tasks:personal@A", Stage::Queued));
        b.item.stale = true;
        drag.group[1] = GroupMember::from_row(&b);
        assert!(!drag.can_move("tasks:personal@A", Stage::Queued));
        b.item.stale = false;
        b.item.status = Status::Review;
        drag.group[1] = GroupMember::from_row(&b);
        assert!(!drag.can_move("tasks:personal@A", Stage::Queued));
        b.item.status = Status::Open;
        b.source.project = "tasks:personal@B".into();
        drag.group[1] = GroupMember::from_row(&b);
        assert!(!drag.can_move("tasks:personal@A", Stage::Queued));
    }
}
