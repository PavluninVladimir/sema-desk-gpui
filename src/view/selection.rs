//! Холодное чтение может ждать почтовый ящик. Выбор в списке, заголовок
//! и удаление действий предыдущего письма происходят в тот же кадр.
use super::{dsl, mail_menu};

pub(super) fn opening(doc: &mut dsl::Document, target: &str) -> bool {
    let live = target.starts_with("mail-client:letter~");
    if doc.panel_kind != "mail" || (!live && !target.starts_with("mail-client:received~")) {
        return false;
    }
    let Some(row) = doc
        .panel
        .iter()
        .find(|r| r.kind == "letter" && r.id == target)
    else {
        return false;
    };
    let meta = [
        row.title.as_str(),
        if live { &row.preview } else { "" },
        &row.meta,
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let preview = if live {
        String::new()
    } else {
        row.preview.clone()
    };
    let warm_html =
        cfg!(target_os = "macos") && doc.components.iter().any(|c| c.style == "mail-html");
    doc.screen = target.to_owned();
    doc.active_panel.clone_from(&doc.screen);
    doc.heading.clear();
    doc.subheading.clear();
    doc.toolbar_menu.clear();
    doc.toolbar_actions.retain(mail_menu::is_new);
    doc.notice = None;
    doc.status = None;
    doc.components = vec![
        dsl::Component {
            kind: "header".into(),
            text: row.subtitle.clone(),
            ..Default::default()
        },
        dsl::Component {
            kind: "text".into(),
            text: meta,
            ..Default::default()
        },
        dsl::Component {
            kind: "text".into(),
            style: "mail-body".into(),
            meta: "mail-opening".into(),
            text: preview,
            ..Default::default()
        },
    ];
    if warm_html {
        // Keep the native view alive across archived HTML letters too. The
        // preview is plain text from the list and never interpreted as HTML.
        if doc.components[2].text.is_empty() {
            doc.components[2].style = "mail-html".into();
        } else {
            doc.components.push(dsl::Component {
                kind: "text".into(),
                style: "mail-html".into(),
                ..Default::default()
            });
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_selection_replaces_the_whole_letter_and_keeps_only_the_list() {
        let mut doc = dsl::Document {
            panel_kind: "mail".into(),
            active_tab: "mail-client:folder~work".into(),
            active_panel: "mail-client:letter~a".into(),
            toolbar_menu: vec![dsl::Action {
                action: "mail_client_flag".into(),
                ..Default::default()
            }],
            components: vec![dsl::Component {
                style: "mail-html".into(),
                text: "old-body".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for key in ["b", "c"] {
            doc.panel.push(dsl::PanelItem {
                id: format!("mail-client:letter~{key}"),
                kind: "letter".into(),
                title: key.into(),
                subtitle: format!("Тема {key}"),
                ..Default::default()
            });
        }
        assert!(!opening(&mut doc, "mail-client:letter~other"));
        assert_eq!(doc.components[0].text, "old-body");
        assert!(opening(&mut doc, "mail-client:letter~b"));
        assert!(opening(&mut doc, "mail-client:letter~c"));
        assert_eq!(doc.active_panel, "mail-client:letter~c");
        assert_eq!(doc.components[0].text, "Тема c");
        assert_eq!(doc.components[1].text, "c");
        assert!(doc.components[2].text.is_empty() && doc.toolbar_menu.is_empty());
        assert_eq!(doc.panel.len(), 2);
        assert_eq!(doc.active_tab, "mail-client:folder~work");
    }

    #[test]
    fn local_message_has_immediate_snippet_but_page_links_are_not_letters() {
        let mut doc = dsl::Document {
            panel_kind: "mail".into(),
            ..Default::default()
        };
        let id = "mail-client:received~0~21~";
        doc.panel.push(dsl::PanelItem {
            id: id.into(),
            kind: "letter".into(),
            preview: "Первое предложение".into(),
            ..Default::default()
        });
        assert!(opening(&mut doc, id));
        assert_eq!(doc.components[2].text, "Первое предложение");
        doc.panel[0].kind = "page".into();
        assert!(!opening(&mut doc, id));
    }
}
