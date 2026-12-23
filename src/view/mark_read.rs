use super::*;

fn read_target(doc: &dsl::Document, screen: &str) -> Option<String> {
    let code = screen.strip_prefix("mail-client:letter~")?;
    let target = format!("{code}.read");
    doc.toolbar_menu
        .iter()
        .any(|a| a.action == "mail_client_flag" && a.target == target)
        .then_some(target)
}

fn acknowledge(doc: &mut dsl::Document, screen: &str, current: bool) {
    if let Some(row) = doc.panel.iter_mut().find(|r| r.id == screen) {
        row.unread = false;
    }
    if !current {
        return;
    }
    if let Some(target) = read_target(doc, screen) {
        for a in &mut doc.toolbar_menu {
            if a.action == "mail_client_flag" && a.target == target {
                a.target = format!("{}.unread", target.trim_end_matches(".read"));
                a.label = "Пометить непрочитанным".into();
            }
        }
        doc.subheading = doc.subheading.replace(" · не прочитано", "");
        for (i, c) in doc.components.iter_mut().enumerate() {
            if i == 1 && c.kind == "text"
                || c.kind == "header"
                || c.kind == "text" && c.style == "muted"
                || c.kind == "meta"
            {
                c.text = c.text.replace(" · не прочитано", "");
            }
        }
    }
}

impl Desk {
    pub(super) fn acknowledge_letter(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = self.read_request.take().filter(|s| s == &self.screen) else {
            return;
        };
        let Some(target) = self.doc.as_deref().and_then(|d| read_target(d, &screen)) else {
            return;
        };
        let Some(client) = self.client.clone() else {
            return;
        };
        if !self.marking_read.insert(screen.clone()) {
            return;
        }
        let req = ActionRequest {
            screen: screen.clone(),
            action: "mail_client_flag".into(),
            target,
            filter: String::new(),
            params: HashMap::from([("ack".into(), "read".into())]),
        };
        let task = cx
            .background_executor()
            .spawn(async move { client.action(&req) });
        cx.spawn(async move|this,cx|{
            let res=task.await;
            let _=this.update(cx,|this,cx|{
                this.marking_read.remove(&screen);
                if res.is_ok() {
                    if let Some(doc)=this.doc.as_mut(){acknowledge(Arc::make_mut(doc),&screen,this.screen==screen);}
                }else if this.screen==screen {
                    this.error=Some("Ящик не подтвердил прочтение. Проверьте подключение и отметьте письмо вручную.".into());
                }
                cx.notify()
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{dsl, read_target, acknowledge};
    #[test]
    fn only_opened_writable_mail_changes_and_selection_is_preserved() {
        let mut doc = dsl::Document::default();
        let addr = "mail-client:letter~x";
        assert!(read_target(&doc, addr).is_none());
        doc.toolbar_menu.push(dsl::Action {
            action: "mail_client_flag".into(),
            target: "x.read".into(),
            ..Default::default()
        });
        doc.panel.push(dsl::PanelItem {
            id: addr.into(),
            unread: true,
            ..Default::default()
        });
        assert!(read_target(&doc, "mail-client:letter~y").is_none());
        assert_eq!(read_target(&doc, addr).as_deref(), Some("x.read"));
        acknowledge(&mut doc, addr, false);
        assert!(!doc.panel[0].unread);
        assert_eq!(doc.toolbar_menu[0].target, "x.read");
        acknowledge(&mut doc, addr, true);
        assert_eq!(doc.toolbar_menu[0].target, "x.unread");
        assert!(read_target(&doc, addr).is_none());
    }
}
