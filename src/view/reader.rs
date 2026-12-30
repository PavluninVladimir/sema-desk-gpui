use super::*;
pub(super) const TRASH: &str = "icons/trash.svg";

pub(super) fn commands(c: &dsl::Component) -> bool {
    c.kind == "button" && !c.actions.is_empty() && c.actions.iter().all(|a| icon(a).is_some())
}
pub(super) fn icon(a: &dsl::Action) -> Option<&'static str> {
    match (a.action.as_str(), a.target.rsplit('.').next()?) {
        ("mail_client_move", "archive") => return Some("icons/archive.svg"),
        ("mail_client_move", "trash") => return Some(TRASH),
        ("mail_client_flag", "read") => return Some("icons/mail-open.svg"),
        ("mail_client_flag", "unread") => return Some("icons/mail.svg"),
        ("mail_client_flag", "star" | "unstar") => return Some("icons/star.svg"),
        _ => {}
    }
    if a.action != "$goto" {
        return None;
    }
    match a.target.split('~').next()? {
        "mail-client:reply" | "mail-client:live-reply" => Some("icons/reply.svg"),
        "mail-client:all" | "mail-client:live-all" => Some("icons/reply-all.svg"),
        "mail-client:forward" | "mail-client:live-forward" => Some("icons/forward.svg"),
        "mail-client:project" => Some("icons/folder.svg"),
        "calendar:from-mail" => Some("icons/calendar-plus.svg"),
        _ => None,
    }
}
pub(super) fn ordered<'a>(
    items: &'a [dsl::PanelItem],
    open: &HashSet<String>,
    needle: &str,
) -> Vec<(&'a dsl::PanelItem, usize, bool)> {
    // A match is a message in its own right. Don't change the user's
    // disclosure state just to surface a reply behind a collapsed heading.
    if !needle.is_empty() {
        return items
            .iter()
            .filter(|item| {
                [&item.title, &item.subtitle, &item.preview]
                    .iter()
                    .any(|field| field.to_lowercase().contains(needle))
            })
            .map(|item| (item, 0, false))
            .collect();
    }
    let mut groups = HashMap::<&str, Vec<&dsl::PanelItem>>::new();
    for item in items.iter().filter(|item| !item.group.is_empty()) {
        groups.entry(item.group.as_str()).or_default().push(item);
    }
    let mut rows = Vec::with_capacity(items.len());
    for it in items {
        if it.group.is_empty() {
            rows.push((it, 0, false));
        } else if let Some(group) = groups.remove(it.group.as_str()) {
            rows.push((it, group.len(), false));
            if open.contains(&it.group) {
                rows.extend(group.into_iter().skip(1).map(|child| (child, 0, true)));
            }
        }
    }
    rows
}
fn project_link(doc: &dsl::Document) -> Option<dsl::Action> {
    if !doc.mail_projects {
        return None;
    }
    let id = mail_return::selected_id(&doc.active_panel)?;
    Some(dsl::Action {
        action: "$goto".into(),
        target: format!("mail-client:project~{id}"),
        label: "Связать с проектом".into(),
        ..Default::default()
    })
}

impl Desk {
    pub(super) fn reply_bar(
        &self,
        doc: &dsl::Document,
        comp: &dsl::Component,
        roomy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut group = h_flex()
            .flex_none()
            .items_center()
            .gap(px(if roomy { 6. } else { 2. }))
            .flex_wrap()
            .max_w_full();
        let link = project_link(doc);
        for (i, a) in comp.actions.iter().chain(link.iter()).enumerate() {
            let Some(path) = icon(a) else { continue };
            let act = a.clone();
            if i != 0 && matches!(path, "icons/calendar-plus.svg" | "icons/archive.svg") {
                group = group.child(div().w(px(1.)).h(px(16.)).bg(c(pal::BORDER)));
            }
            group = group.child(
                Button::new(eid(format!("mail-op-{i}")))
                    .ghost()
                    .icon(Icon::default().path(path).size(px(16.)))
                    .when(roomy, |b| {
                        b.outline().when(
                            matches!(
                                path,
                                "icons/reply.svg" | "icons/forward.svg" | "icons/archive.svg"
                            ),
                            |b| b.label(s(&a.label)),
                        )
                    })
                    .tooltip(s(&a.label))
                    .accessibility_label(s(&a.label))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run(act.clone(), HashMap::new(), false, w, cx)
                    })),
            );
        }
        group.into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{HashSet, dsl, ordered};
    #[test]
    fn projects_require_enabled_local_message() {
        let mut doc = dsl::Document::default();
        doc.active_panel = "mail-client:received~50~37~team@example.org".into();
        assert!(super::project_link(&doc).is_none());
        doc.mail_projects = true;
        let action = super::project_link(&doc).unwrap();
        assert_eq!(action.target, "mail-client:project~37");
        assert!(super::icon(&action).is_some());
        doc.active_panel = "mail-client:letter~37".into();
        assert!(super::project_link(&doc).is_none());
    }
    #[test]
    fn toolbar_icons_are_bundled() {
        use gpui_kit::AssetSource;
        let assets = gpui_kit::assets::AllAssets;
        for path in [
            super::TRASH,
            "icons/reply.svg",
            "icons/reply-all.svg",
            "icons/forward.svg",
            "icons/calendar-plus.svg",
            "icons/folder.svg",
            "icons/archive.svg",
            "icons/mail-open.svg",
            "icons/star.svg",
            "icons/save.svg",
            "icons/paperclip.svg",
            "icons/send.svg",
            "icons/minus.svg",
            "icons/x.svg",
        ] {
            assert!(assets.load(path).unwrap().is_some(), "нет значка {path}");
        }
    }
    #[test]
    fn search_finds_hidden_reply_and_preserves_group() {
        let items: Vec<_> = ["Новый ответ", "Договор во вложении", "Обсудим завтра"]
            .into_iter()
            .enumerate()
            .map(|(i, preview)| dsl::PanelItem {
                id: i.to_string(),
                group: "thread".into(),
                preview: preview.into(),
                ..Default::default()
            })
            .collect();
        let open = HashSet::new();
        let hits = ordered(&items, &open, "договор");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0.id, "1");
        assert_eq!(hits[0].1, 0);
        let cleared = ordered(&items, &open, "");
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].1, 3);
        assert_eq!(cleared[0].0.id, "0");
    }
    #[test]
    fn groups_keep_latest_and_pagination() {
        let rows: Vec<_> = ["a", "", "a", "b", "b", ""]
            .into_iter()
            .enumerate()
            .map(|(i, g)| dsl::PanelItem {
                id: i.to_string(),
                group: g.into(),
                ..Default::default()
            })
            .collect();
        let mut open = HashSet::new();
        let result = ordered(&rows, &open, "");
        assert_eq!(result.len(), 4);
        assert_eq!(result[0].1, 2);
        open.insert("a".into());
        let result = ordered(&rows, &open, "");
        assert_eq!(result.len(), 5);
        assert_eq!(result[1].0.id, "2");
        assert!(result[1].2);
        assert_eq!(result[4].0.id, "5");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Filter {
    All,
    Unread,
    Starred,
    Threads,
}
pub(super) fn filtered<'a>(
    items: &'a [dsl::PanelItem],
    open: &HashSet<String>,
    needle: &str,
    filter: Filter,
) -> Vec<(&'a dsl::PanelItem, usize, bool)> {
    let rows = ordered(items, open, needle);
    if filter == Filter::All {
        return rows;
    }
    let mut selected = HashSet::new();
    let mut threads = HashSet::new();
    for it in items.iter().filter(|it| !it.group.is_empty()) {
        if (filter == Filter::Threads && !threads.insert(&it.group))
            || (filter == Filter::Unread && it.unread)
            || (filter == Filter::Starred && it.starred)
        {
            selected.insert(&it.group);
        }
    }
    rows.into_iter()
        .filter(|(it, _, _)| {
            it.kind != "letter"
                || if filter == Filter::Threads || needle.is_empty() && !it.group.is_empty() {
                    selected.contains(&it.group)
                } else {
                    (filter == Filter::Unread && it.unread)
                        || (filter == Filter::Starred && it.starred)
                }
        })
        .collect()
}
fn initials(value: &str) -> String {
    value
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .flat_map(char::to_uppercase)
        .collect()
}

impl Desk {
    pub(super) fn workspace_key(
        &mut self,
        ev: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace_focus.is_focused(win)
            || ev.keystroke.modifiers != Modifiers::default()
            || ev.is_held
            || self.centre_open
            || self.dock.active.is_some()
            || self.dock.embedded
        {
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        if doc.components.iter().any(|c| c.id == "mail-editor") {
            return;
        }
        let key = ev.keystroke.key.as_str();
        // Another selection can supersede an unfinished read. An operation
        // on the mailbox must still finish before keyboard actions resume.
        if self.busy
            && !(matches!(key, "j" | "k" | "о" | "л")
                && doc.panel_kind == "mail"
                && doc.components.iter().any(|c| c.meta == "mail-opening"))
        {
            return;
        }
        let mut action = None;
        if let Some(nav) = calendar::navigation(doc) {
            action = match key {
                "c" | "с" => doc
                    .toolbar_actions
                    .iter()
                    .find(|a| a.target.starts_with("calendar:new")),
                "t" | "е" => nav.actions.get(1),
                _ => None,
            };
        } else if doc.panel_kind == "mail" {
            match key {
                "c" | "с" => action = doc.toolbar_actions.iter().find(|a| mail_menu::is_new(a)),
                "r" | "к" | "f" | "а" => {
                    let path = if matches!(key, "r" | "к") {
                        "icons/reply.svg"
                    } else {
                        "icons/forward.svg"
                    };
                    action = doc
                        .components
                        .iter()
                        .filter(|c| commands(c))
                        .flat_map(|c| c.actions.iter())
                        .find(|a| icon(a) == Some(path));
                }
                "/" => {
                    if let Some(input) = &self.mail_search {
                        win.focus(&input.read(cx).focus_handle(cx), cx);
                        cx.stop_propagation()
                    }
                    return;
                }
                "j" | "k" | "о" | "л" => {
                    let query = if dock::local_list(doc) {
                        self.mail_query.trim().to_lowercase()
                    } else {
                        String::new()
                    };
                    let rows =
                        filtered(&doc.panel, &self.expanded_threads, &query, self.mail_filter);
                    let mut ids = rows
                        .iter()
                        .filter(|(it, _, _)| it.kind == "letter")
                        .map(|(it, _, _)| it.id.clone())
                        .collect::<Vec<_>>();
                    if matches!(key, "k" | "л") {
                        ids.reverse();
                    }
                    let index = ids
                        .iter()
                        .position(|id| *id == doc.active_panel)
                        .map_or(0, |i| i + 1);
                    if let Some(target) = ids.get(index) {
                        self.navigate(target.clone(), cx);
                        cx.stop_propagation()
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(a) = action.cloned() {
            if !(a.target.starts_with("calendar:new") && self.focus_quick_entry(win, cx)) {
                self.run(a, HashMap::new(), false, win, cx);
            }
            cx.stop_propagation()
        }
    }

    pub(super) fn mail_brand(&self, doc: &dsl::Document, cx: &mut Context<Self>) -> AnyElement {
        let mut head = h_flex()
            .items_center()
            .gap(px(10.))
            .px(px(6.))
            .child(
                h_flex()
                    .size(px(28.))
                    .bg(c(pal::TEXT))
                    .rounded(px(8.))
                    .items_center()
                    .justify_center()
                    .child(text("С", 14., pal::CARD).font_weight(FontWeight::BOLD)),
            )
            .child(
                text("Почта", 15., pal::TEXT)
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD),
            );
        let toggle_hint = if self.mail_expanded {
            "Свернуть ящики"
        } else {
            "Развернуть ящики"
        };
        let arrow = if self.mail_expanded {
            "icons/chevron-down.svg"
        } else {
            "icons/chevron-right.svg"
        };
        head = head.child(
            Button::new("mail-folders-toggle")
                .small()
                .ghost()
                .icon(Icon::default().path(arrow).size(px(15.)))
                .tooltip(toggle_hint)
                .accessibility_label(toggle_hint)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mail_expanded = !this.mail_expanded;
                    if let Err(e) = mail_menu::save(&this.profile.data, this.mail_expanded)
                    {
                        this.error = Some(format!("Не удалось сохранить вид меню почты. {e:#}"));
                    }
                    cx.notify();
                })),
        );
        let mut menu = v_flex()
            .w_full()
            .px(px(12.))
            .pt(px(16.))
            .pb(px(12.))
            .gap(px(14.))
            .child(head);
        if let Some(a) = doc
            .toolbar_actions
            .iter()
            .find(|a| mail_menu::is_new(a))
            .or_else(|| {
                doc.screens
                    .iter()
                    .find(|s| s.id == "inbox")
                    .and_then(|s| s.add.as_ref())
                    .filter(|a| mail_menu::is_new(a))
            })
        {
            menu = menu.child(self.primary_action(a, "Написать", "new-from-sidebar", cx))
        }
        menu.into_any_element()
    }
    pub(super) fn mail_filters(&self, doc: &dsl::Document, cx: &mut Context<Self>) -> AnyElement {
        let mut tabs = h_flex()
            .gap(px(6.))
            .flex_wrap()
            .px(px(14.))
            .pb(px(10.))
            .border_b_1()
            .border_color(c(pal::BORDER));
        let empty = HashSet::new();
        for (i, (mode, name)) in [
            (Filter::All, "Все"),
            (Filter::Unread, "Непрочитанные"),
            (Filter::Starred, "Со звездой"),
            (Filter::Threads, "Цепочки"),
        ]
        .into_iter()
        .enumerate()
        {
            let count = if doc.mail_page.is_some() && mode != Filter::Threads {
                doc.panel.iter().filter(|row| row.kind=="letter" && match mode {
                    Filter::Unread=>row.unread, Filter::Starred=>row.starred,_=>true
                }).count()
            } else {filtered(&doc.panel, &empty, "", mode)
                .into_iter()
                .filter(|(it, _, _)| it.kind == "letter")
                .count()};
            let active = mode == self.mail_filter;
            if count == 0 && !active {
                continue;
            }
            tabs = tabs.child(
                h_flex()
                    .id(eid(format!("mail-filter-{i}")))
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c(if active { 0xC9D5F7 } else { pal::BORDER }))
                    .bg(c(if active { pal::ACCENT_BG } else { pal::CARD }))
                    .h(px(28.))
                    .px(px(9.))
                    .cursor_pointer()
                    .hover(|d| d.border_color(c(pal::ACCENT)))
                    .child(
                        text(name, 12., if active { pal::ACCENT } else { pal::TEXT })
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(text(
                        &count.to_string(),
                        11.,
                        if active { pal::ACCENT } else { pal::MUTED },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.history.scroll.reset(0);
                        this.mail_filter = mode;
                        cx.notify()
                    })),
            );
        }
        if doc.mail_projects {
            let action = dsl::Action {
                action: "$goto".into(),
                target: "mail-client:unlinked~0".into(),
                label: "Без проекта".into(),
                ..Default::default()
            };
            tabs = tabs.child(self.button(&action, "mail-without-project".into(), true, cx));
        }
        tabs.into_any_element()
    }
    pub(super) fn mail_heading(&self, doc: &dsl::Document,cx:&mut Context<Self>) -> (AnyElement, usize) {
        let mut skip = 0;
        let (subject, sender, detail) = match doc.components.as_slice() {
            [subject, sender, ..]
                if subject.kind == "header" && sender.kind == "text" && sender.style.is_empty() =>
            {
                skip = 2;
                let (name, info) = sender.text.split_once(" · ").unwrap_or((&sender.text, ""));
                (subject.text.as_str(), name, info)
            }
            [subject, sender, ..]
                if subject.kind == "header"
                    && sender.kind == "row"
                    && sender.actions.is_empty() =>
            {
                skip = 2;
                (
                    subject.text.as_str(),
                    sender.subtitle.as_str(),
                    sender.caption.as_str(),
                )
            }
            _ => {
                let (sender, info) = doc
                    .subheading
                    .split_once(" · ")
                    .unwrap_or((&doc.subheading, ""));
                (doc.heading.as_str(), sender, info)
            }
        };
        let name = sender.split("  ").next().unwrap_or(sender);
        let top = v_flex()
            .gap(px(13.))
            .w_full()
            .flex_none()
            .child(
                text(subject, 20., pal::TEXT)
                    .line_height(px(25.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                h_flex()
                    .id("mail-sender")
                    .gap(px(10.))
                    .items_center()
                    .when(doc.mail_sender.is_some(), |row| row.cursor_pointer()
                        .tooltip(|win,cx|gpui_kit::component::tooltip::Tooltip::new("Контакт отправителя").build(win,cx))
                        .on_click(cx.listener(|this,_,_,cx|this.toggle_sender(cx))))
                    .child(
                        h_flex()
                            .size(px(32.))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(c(pal::ACCENT_BG))
                            .overflow_hidden()
                            .child(self.sender.avatar(doc.mail_sender.as_ref().map_or("",|s|s.key.as_str()), &initials(name),pal::ACCENT)),
                    )
                    .child(
                        v_flex()
                            .min_w(px(0.))
                            .flex_1()
                            .gap(px(2.))
                            .child(text(sender, 13., pal::TEXT).font_weight(FontWeight::MEDIUM))
                            .when(!detail.is_empty(), |d| {
                                d.child(text(detail, 12., pal::MUTED))
                            }),
                    )
                    .when(doc.mail_sender.is_some(),|row|row.child(Icon::default().path("icons/chevron-down.svg").size(px(14.)))),
            )
            .when_some(self.sender_card(doc,cx),|top,card|top.child(card));
        (top.into_any_element(), skip)
    }
}
#[cfg(test)]
mod filter_tests {
    use super::{Filter, HashSet, dsl, filtered};
    #[test]
    fn matching_reply_keeps_its_thread_but_search_exposes_only_matches() {
        let row = |id: &str, unread: bool| dsl::PanelItem {
            kind: "letter".into(),
            group: "convo".into(),
            title: id.into(),
            unread,
            ..Default::default()
        };
        let items = [row("Alice", false), row("Bob", true)];
        let open = HashSet::new();
        for filter in [Filter::Threads, Filter::Unread] {
            let result = filtered(&items, &open, "", filter);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].1, 2);
        }
        assert!(filtered(&items, &open, "alice", Filter::Unread).is_empty());
        assert_eq!(
            filtered(&items, &open, "bob", Filter::Unread)[0].0.title,
            "Bob"
        );
    }
}
