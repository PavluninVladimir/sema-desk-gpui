//! Письма слева, собственный документ редактора справа. Ни повторная
//! загрузка списка, ни смена письма не пересоздают поля и локальные файлы.
use super::*;

#[derive(Default)]
pub(super) struct Dock {
    pub(super) editors: Vec<Entity<Desk>>,
    pub(super) active: Option<Entity<Desk>>,
    pub(super) embedded: bool,
    pub(super) closed: bool,
    pub(super) minimized: bool,
}

fn is_editor(target: &str) -> bool {
    matches!(
        target.split('~').next(),
        Some(
            "mail-client:new"
                | "mail-client:reply"
                | "mail-client:all"
                | "mail-client:forward"
                | "mail-client:live-reply"
                | "mail-client:live-all"
                | "mail-client:live-forward"
                | "mail-client:draft"
        )
    )
}
pub(super) fn local_list(doc: &dsl::Document) -> bool {
    doc.active_tab.starts_with("mail-client:folder~")
        || matches!(
            doc.active_tab.as_str(),
            "mail-client:drafts" | "mail-client:sent"
        )
}

// Дерево и письмо на сервере открываются разными запросами. Используем
// только строки уже открытой папки, не делая второй обход IMAP.
pub(super) fn panel(doc: &mut dsl::Document, screen: &str, old: Option<&dsl::Document>) {
    if screen.starts_with("mail-client:letter~") {
        if let Some(prev) = old.filter(|p| {
            p.panel_kind == "mail"
                && p.active_tab == doc.active_tab
                && p.panel.iter().any(|row| row.id == screen)
        }) {
            doc.panel.clone_from(&prev.panel);
            doc.mail_page.clone_from(&prev.mail_page);
            // Сервер возвращает доступное обратное действие для текущего флага.
            if let Some(row) = doc.panel.iter_mut().find(|row| row.id == screen) {
                for action in doc
                    .toolbar_menu
                    .iter()
                    .filter(|a| a.action == "mail_client_flag")
                {
                    match action.target.rsplit('.').next() {
                        Some("read") => row.unread = true,
                        Some("unread") => row.unread = false,
                        Some("star") => row.starred = false,
                        Some("unstar") => row.starred = true,
                        _ => {}
                    }
                }
            }
            doc.panel_kind = "mail".into();
            doc.panel_title.clone_from(&prev.panel_title);
            doc.active_panel = screen.into();
            doc.active.clone_from(&doc.active_tab);
            doc.components.retain(|c| c.kind != "crumb");
            let title = std::mem::take(&mut doc.heading);
            let meta = std::mem::take(&mut doc.subheading);
            doc.components.insert(
                0,
                dsl::Component {
                    kind: "header".into(),
                    text: title,
                    ..Default::default()
                },
            );
            doc.components.insert(
                1,
                dsl::Component {
                    kind: "text".into(),
                    text: meta,
                    ..Default::default()
                },
            );
        }
        return;
    }
    // Новый встроенный сервер уже прислал заголовки, флаги и связи писем.
    if doc.panel_kind == "mail" {
        return;
    }
    let folder = screen.starts_with("mail-client:folder~");
    if !folder && !matches!(screen, "mail-client:drafts" | "mail-client:sent") {
        return;
    }
    let prefix = if folder {
        "mail-client:letter~"
    } else {
        "mail-client:draft~"
    };
    let rows = doc
        .components
        .iter()
        .filter_map(|row| {
            let act = row.actions.first()?;
            if row.kind != "row" || act.action != "$goto" || !act.target.starts_with(prefix) {
                return None;
            }
            Some(dsl::PanelItem {
                id: act.target.clone(),
                title: if row.caption.is_empty() {
                    "Без отправителя".to_string()
                } else {
                    row.caption.clone()
                },
                subtitle: row.subtitle.clone(),
                preview: row.meta.clone(),
                kind: "letter".into(),
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    // Ошибки и повторная загрузка должны остаться видны.
    if rows.is_empty()
        && !doc
            .components
            .iter()
            .any(|v| v.style == "empty" || v.kind == "empty" || v.kind == "empty_state")
    {
        return;
    }
    doc.active_tab = screen.into();
    doc.active = screen.into();
    doc.panel_title = doc.heading.clone();
    doc.panel_kind = "mail".into();
    doc.panel = rows;
    if !doc.panel.is_empty() {
        doc.components = vec![dsl::Component {
            kind: "text".into(),
            style: "mail-empty".into(),
            text: "Письмо не выбрано".into(),
            ..Default::default()
        }];
    }
}

impl Desk {
    pub(super) fn start_letter(&mut self, target: &str, cx: &mut Context<Self>) -> bool {
        if !is_editor(target)
            || self.dock.embedded
            || !self
                .doc
                .as_ref()
                .is_some_and(|doc| doc.panel_kind == "mail")
        {
            return false;
        }
        if target.starts_with("mail-client:draft~")
            && let Some(view) = self
                .dock
                .editors
                .iter()
                .find(|e| e.read(cx).screen == target)
        {
            self.dock.active = Some(view.clone());
            cx.notify();
            return true;
        }
        let Some(client) = self.client.clone() else {
            return false;
        };
        let child = cx.new(|cx| {
            let mut view = Desk::blank(self.profile.clone(), self.visible.clone(), cx);
            view.phase = Phase::Ready;
            view.client = Some(client);
            view.dock.embedded = true;
            view.screen = target.to_owned();
            view.load(target.to_owned(), cx);
            view
        });
        cx.observe(&child, |this, editor, cx| {
            if editor.read(cx).dock.minimized {
                if this.dock.active.as_ref() == Some(&editor) {
                    this.collapse_letter(cx);
                }
                editor.update(cx, |v, _| v.dock.minimized = false);
            }
            if editor.read(cx).dock.closed {
                if this.dock.active.as_ref() == Some(&editor) {
                    this.dock.active = None;
                }
                this.dock.editors.retain(|e| e != &editor);
                if matches!(
                    this.screen.as_str(),
                    "mail-client:drafts" | "mail-client:sent"
                ) && !this.busy
                {
                    this.load(this.screen.clone(), cx);
                }
            }
            cx.notify()
        })
        .detach();
        self.dock.editors.push(child.clone());
        self.dock.active = Some(child);
        cx.notify();
        true
    }
    pub(super) fn collapse_letter(&mut self, cx: &mut Context<Self>) {
        self.dock.active = None;
        cx.notify();
    }
    fn close_letter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let changed = self
            .doc
            .as_ref()
            .and_then(|d| d.components.iter().find(|c| c.id == "mail-editor"))
            .is_some_and(|c| {
                let params = self.collect("mail-editor", &c.fields, cx);
                !self.attachments.is_empty()
                    || c.fields
                        .iter()
                        .filter(|f| f.kind != "file" && f.name != "desk_files")
                        .any(|f| params.get(&f.name).is_some_and(|v| v != &f.value))
            });
        self.run(
            dsl::Action {
                action: "$close-letter".into(),
                confirm: if changed {
                    "Закрыть письмо без сохранения изменений?".into()
                } else {
                    String::new()
                },
                confirm_ok: "Не сохранять".into(),
                ..Default::default()
            },
            HashMap::new(),
            false,
            w,
            cx,
        );
    }
    pub(super) fn parked(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = v_flex()
            .id("parked-letters")
            .max_h(px(116.))
            .overflow_y_scroll();
        for (i, view) in self.dock.editors.iter().enumerate() {
            if Some(view) == self.dock.active.as_ref() {
                continue;
            }
            let editor = view.read(cx);
            let title = editor
                .inputs
                .get(&Self::field_key("mail-editor", "subject"))
                .map(|v| v.read(cx).value().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "Новое письмо".into());
            let e = view.clone();
            rows = rows.child(
                h_flex()
                    .id(eid(format!("resume-{i}")))
                    .cursor_pointer()
                    .gap(px(7.))
                    .px(px(12.))
                    .py(px(8.))
                    .bg(c(pal::ACCENT_BG))
                    .hover(|r| r.bg(c(pal::SURFACE)))
                    .child(
                        Icon::default()
                            .path("icons/square-pen.svg")
                            .size(px(15.))
                            .text_color(c(pal::ACCENT)),
                    )
                    .child(
                        text(&format!("Продолжить · {title}"), 12., pal::ACCENT)
                            .flex_1()
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dock.active = Some(e.clone());
                        cx.notify()
                    })),
            );
        }
        rows.into_any_element()
    }
    pub(super) fn editor_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut tools = h_flex().items_center().gap(px(2.));
        if let Some(doc) = self.doc.as_ref()
            && let Some(a) = doc
                .toolbar_menu
                .iter()
                .find(|a| a.action == "mail_draft_delete")
        {
            let act = a.clone();
            tools = tools.child(
                Button::new("remove-draft")
                    .ghost()
                    .icon(Icon::default().path(super::reader::TRASH))
                    .tooltip("Удалить черновик")
                    .accessibility_label("Удалить черновик")
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run(act.clone(), HashMap::new(), false, w, cx)
                    })),
            );
        }
        if self.dock.embedded {
            tools = tools
                .child(
                    Button::new("hide-letter")
                        .ghost()
                        .icon(Icon::default().path("icons/minus.svg"))
                        .tooltip("Свернуть письмо")
                        .accessibility_label("Свернуть письмо")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dock.minimized = true;
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("close-letter")
                        .ghost()
                        .icon(Icon::default().path("icons/x.svg"))
                        .tooltip("Закрыть письмо")
                        .accessibility_label("Закрыть письмо")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, w, cx| this.close_letter(w, cx))),
                );
        }
        tools.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{dsl, is_editor, panel};
    #[test]
    fn only_compose_actions_start_an_editor() {
        for t in [
            "new",
            "new~work",
            "reply~1",
            "forward~1",
            "live-all~ref",
            "draft~abc",
        ] {
            assert!(is_editor(&format!("mail-client:{t}")));
        }
        for t in ["drafts", "sent", "received~0~1~", "letter~id", "folders"] {
            assert!(!is_editor(&format!("mail-client:{t}")));
        }
    }
    #[test]
    fn folder_panel_is_retained_only_for_its_message() {
        let folder = "mail-client:folder~x";
        let target = "mail-client:letter~abc";
        let mut list = dsl::Document {
            components: vec![dsl::Component {
                kind: "row".into(),
                actions: vec![dsl::Action {
                    action: "$goto".into(),
                    target: target.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        panel(&mut list, folder, None);
        assert_eq!(list.panel.len(), 1);
        for (source, count) in [(folder, 1), ("mail-client:folder~y", 0)] {
            let mut doc = dsl::Document {
                active_tab: source.into(),
                ..Default::default()
            };
            panel(&mut doc, target, Some(&list));
            assert_eq!(doc.panel.len(), count);
        }
        for (read, star, unread, starred) in [
            ("read", "unstar", true, true),
            ("unread", "star", false, false),
        ] {
            let mut doc = dsl::Document {
                active_tab: folder.into(),
                toolbar_menu: [read, star]
                    .map(|op| dsl::Action {
                        action: "mail_client_flag".into(),
                        target: format!("abc.{op}"),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            };
            panel(&mut doc, target, Some(&list));
            assert_eq!(
                (doc.panel[0].unread, doc.panel[0].starred),
                (unread, starred)
            );
            list = doc;
        }
        let mut failed = dsl::Document {
            components: vec![dsl::Component {
                kind: "button".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        panel(&mut failed, folder, None);
        assert_eq!(failed.components[0].kind, "button");
    }
}
