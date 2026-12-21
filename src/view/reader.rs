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
impl Desk {
    pub(super) fn reply_bar(&self, comp: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let mut group = h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .py(px(2.))
            .rounded(px(18.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::CARD));
        for (i, a) in comp.actions.iter().enumerate() {
            let Some(path) = icon(a) else { continue };
            let act = a.clone();
            if i != 0 && matches!(path, "icons/calendar-plus.svg" | "icons/archive.svg") {
                group = group.child(div().w(px(1.)).h(px(16.)).bg(c(pal::BORDER)));
            }
            group = group.child(
                Button::new(eid(format!("mail-op-{i}")))
                    .ghost()
                    .icon(Icon::default().path(path).size(px(18.)))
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
    fn toolbar_icons_are_bundled() {
        use gpui_kit::AssetSource;
        let assets = gpui_kit::assets::AllAssets;
        for path in [
            super::TRASH,
            "icons/reply.svg",
            "icons/reply-all.svg",
            "icons/forward.svg",
            "icons/calendar-plus.svg",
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
