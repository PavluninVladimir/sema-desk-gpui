//! Only the open folder owns the extra headers. The body and toolbar are
//! independent of the background request for older mail.
use super::*;

pub(super) struct History {
    pub scroll: ListState,
    instance: std::rc::Rc<()>,
    loading: Option<String>,
    failed: bool,
    failures: u8,
    head: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            instance: Default::default(),
            scroll: ListState::new(0, ListAlignment::Top, px(240.)),
            loading: None,
            failed: false,
            failures: 0,
            head: 0,
        }
    }
}

impl History {
    pub fn applied(&mut self, doc: &mut dsl::Document, old: Option<&dsl::Document>, screen: &str) {
        let prev = old.filter(|p| {
            p.active_tab == doc.active_tab
                && p.mail_page.as_ref().map(|m| &m.key) == doc.mail_page.as_ref().map(|m| &m.key)
        });
        if prev.is_none() {
            *self = Self::default();
        }
        if !screen.starts_with("mail-client:folder~") {
            return;
        }
        let first = doc.panel.len();
        if let (Some(old), Some(page)) = (prev, doc.mail_page.as_mut()) {
            // Polling replaces only the head. Keep displaced rows when new mail
            // arrives, and never stitch two disjoint snapshots together.
            let ids: HashSet<_> = doc.panel.iter().map(|r| r.id.as_str()).collect();
            let overlap = old
                .panel
                .iter()
                .take(self.head)
                .filter(|r| ids.contains(r.id.as_str()))
                .count();
            let added = first.saturating_sub(overlap);
            if old.panel.len() > self.head
                && overlap > 0
                && !page.next.is_empty()
                && page.total == old.mail_page.as_ref().unwrap().total.saturating_add(added)
            {
                page.next.clone_from(&old.mail_page.as_ref().unwrap().next);
                let rest: Vec<_> = old
                    .panel
                    .iter()
                    .filter(|r| !ids.contains(r.id.as_str()))
                    .cloned()
                    .collect();
                doc.panel.extend(rest);
                link_threads(&mut doc.panel);
            } else if old.mail_page.as_ref().is_some_and(|p| p.next != page.next) {
                self.loading = None;
                self.failed = false;
                self.failures = 0;
            }
        }
        self.head = first;
    }
}

pub(super) struct Row {
    pub index: usize,
    pub count: usize,
    pub nested: bool,
    pub more: bool,
    pub day: bool,
    pub unread: bool,
    pub selected: bool,
}

pub(super) fn visible(
    doc: &dsl::Document,
    open: &HashSet<String>,
    needle: &str,
    filter: reader::Filter,
) -> Vec<Row> {
    let mut unread_groups = HashSet::new();
    let mut active_group = None;
    let mut indices = HashMap::with_capacity(doc.panel.len());
    for (i, row) in doc.panel.iter().enumerate() {
        indices.insert(std::ptr::from_ref(row), i);
        if !row.group.is_empty() {
            if row.unread {
                unread_groups.insert(row.group.as_str());
            }
            if row.id == doc.active_panel {
                active_group = Some(row.group.as_str());
            }
        }
    }
    let rows = reader::filtered(&doc.panel, open, needle, filter);
    let mut last = "";
    rows.iter()
        .enumerate()
        .map(|(i, &(item, count, nested))| {
            let day = !nested && !item.day_label.is_empty() && last != item.day_label;
            if day {
                last = &item.day_label;
            }
            let more = rows
                .get(i + 1)
                .is_some_and(|(next, _, child)| *child && next.group == item.group);
            let collapsed = count > 1 && !open.contains(&item.group);
            Row {
                index: indices[&std::ptr::from_ref(item)],
                count,
                nested,
                more,
                day,
                unread: item.unread || collapsed && unread_groups.contains(item.group.as_str()),
                selected: item.id == doc.active_panel
                    || collapsed && active_group == Some(item.group.as_str()),
            }
        })
        .collect()
}

// The server supplies opaque Message-ID and reply keys. Never combine unrelated
// messages merely because their subjects happen to match.
fn link_threads(rows: &mut [dsl::PanelItem]) {
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_key = HashMap::new();
    let mut parent: Vec<_> = (0..rows.len()).collect();
    for (i, row) in rows.iter().enumerate() {
        for key in &row.thread_keys {
            if let Some(&j) = by_key.get(key) {
                let a = root(&mut parent, i);
                let b = root(&mut parent, j);
                parent[a.max(b)] = a.min(b);
            } else {
                by_key.insert(key, i);
            }
        }
    }
    let mut labels = HashMap::new();
    for i in 0..rows.len() {
        let j = root(&mut parent, i);
        if j != i {
            labels.entry(j).or_insert_with(|| {
                if rows[j].group.is_empty() {
                    rows[j].id.clone()
                } else {
                    rows[j].group.clone()
                }
            });
        }
    }
    for (i, row) in rows.iter_mut().enumerate() {
        if let Some(group) = labels.get(&root(&mut parent, i)) {
            row.group.clone_from(group);
        }
    }
}

fn append(doc: &mut dsl::Document, target: &str, mut page: dsl::Document) -> bool {
    let (Some(current), Some(next)) = (&mut doc.mail_page, page.mail_page.take()) else {
        return false;
    };
    if doc.active_tab != page.active_tab
        || target.is_empty()
        || current.next != target
        || current.key != next.key
        || next.next == target
    {
        return false;
    }
    let mut seen: HashSet<_> = doc.panel.iter().map(|r| r.id.clone()).collect();
    page.panel
        .retain(|row| row.kind == "letter" && seen.insert(row.id.clone()));
    if page.panel.is_empty() && !next.next.is_empty() {
        return false;
    }
    doc.panel.append(&mut page.panel);
    link_threads(&mut doc.panel);
    current.next = next.next;
    // Keep the count of this traversal if newer messages have arrived.
    if current.next.is_empty() {
        current.total = doc.panel.len();
    }
    true
}

impl History {
    fn begin_next(&mut self, doc: &dsl::Document) -> Option<String> {
        if self.loading.is_some() || self.failed {
            return None;
        }
        let target = &doc.mail_page.as_ref()?.next;
        if target.is_empty() {
            return None;
        }
        self.loading = Some(target.clone());
        Some(target.clone())
    }
}

pub(super) fn at_end(end: usize, count: usize) -> bool {
    count > 0 && end >= count
}

impl Desk {
    pub(super) fn older_mail(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(target) = self.history.begin_next(doc) else {
            return;
        };
        let scroll = self.history.instance.clone();
        let ask = target.clone();
        let job = cx
            .background_executor()
            .spawn(async move { client.screen(&ask, "", None) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                if this.history.loading.as_ref() != Some(&target)
                    || !std::rc::Rc::ptr_eq(&this.history.instance, &scroll)
                {
                    return;
                }
                this.history.loading = None;
                let Some(doc) = &mut this.doc else { return };
                if doc.mail_page.as_ref().is_none_or(|p| p.next != target) {
                    return;
                }
                this.history.failed = match result {
                    Ok(Fetched::Changed(d, _)) => !append(Arc::make_mut(doc), &target, d),
                    _ => true,
                };
                if this.history.failed {
                    // Retry only if the same folder still needs this page.
                    let h = &mut this.history;
                    h.failures = h.failures.saturating_add(1);
                    let delay = Duration::from_secs(2 << h.failures.min(5));
                    let generation = h.instance.clone();
                    cx.spawn(async move |owner, cx| {
                        cx.background_executor().timer(delay).await;
                        let _ = owner.update(cx, |this, cx| {
                            if this.history.failed
                                && std::rc::Rc::ptr_eq(&generation, &this.history.instance)
                                && this
                                    .doc
                                    .as_ref()
                                    .and_then(|d| d.mail_page.as_ref())
                                    .is_some_and(|p| p.next == target)
                            {
                                this.history.failed = false;
                                this.older_mail(cx);
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                } else {
                    this.history.failures = 0;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn history_bar(&self, page: &dsl::MailPage, loaded: usize) -> AnyElement {
        let status = if self.history.failed {
            "Не удалось загрузить письма. Повторим автоматически".to_owned()
        } else if self.history.loading.is_some() {
            format!("Показано {loaded} из {} · Открываем следующую страницу…", page.total)
        } else {
            format!("Показано {loaded} из {}", page.total)
        };
        text(
            &status,
            12.,
            if self.history.failed {
                pal::ALERT
            } else {
                pal::MUTED
            },
        )
        .flex_none()
        .w_full()
        .px(px(12.))
        .py(px(6.))
        .border_t_1()
        .border_color(c(pal::BORDER))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{HashSet, History, append, dsl, reader, visible};
    #[test]
    fn scrolling_only_at_end() {
        assert!(!super::at_end(0, 0));
        assert!(!super::at_end(49, 50));
        assert!(super::at_end(50, 50));
        assert!(!super::at_end(50, 100));
    }

    #[test]
    fn one_page_per_request_preserves_selection() {
        fn page(start: usize) -> dsl::Document {
            let mut d = batch(start);
            d.panel.truncate(1183 - start);
            let p = d.mail_page.as_mut().unwrap();
            p.total = 1182;
            p.next = if start + 50 <= 1182 {
                format!("next-{}", start + 50)
            } else {
                String::new()
            };
            d
        }
        let mut d = page(1);
        let mut h = History::default();
        d.active_panel = "letter-31".into();
        for start in (51..=1182).step_by(50) {
            assert_eq!(d.panel.len(), start - 1);
            if start == 451 {
                assert!(visible(&d, &HashSet::new(), "absent", reader::Filter::All).is_empty());
                h.failed = true;
                assert!(h.begin_next(&d).is_none());
                h.failed = false;
            }
            let target = h.begin_next(&d).unwrap();
            assert_eq!(target, format!("next-{start}"));
            assert!(h.begin_next(&d).is_none());
            h.loading = None;
            assert!(append(&mut d, &target, page(start)));
        }
        assert!(h.begin_next(&d).is_none());
        assert_eq!(d.panel.len(), 1182);
        assert_eq!(d.panel.last().unwrap().id, "letter-1182");
        assert_eq!(d.active_panel, "letter-31");
    }

    fn batch(start: usize) -> dsl::Document {
        let panel = (start..start + 50)
            .map(|id| dsl::PanelItem {
                id: format!("letter-{id}"),
                kind: "letter".into(),
                title: format!("Письмо {id}"),
                thread_keys: if id == 50 || id == 51 {
                    vec!["reply".into()]
                } else {
                    vec![id.to_string()]
                },
                ..Default::default()
            })
            .collect();
        dsl::Document {
            panel,
            active_tab: "mail-client:folder~work".into(),
            mail_page: Some(dsl::MailPage {
                key: "connection".into(),
                total: 250,
                next: if start < 201 {
                    format!("next-{}", start + 50)
                } else {
                    String::new()
                },
            }),
            ..Default::default()
        }
    }

    #[test]
    fn two_hundred_fifty_letters_preserve_selection_and_join_threads() {
        let mut d = batch(1);
        d.active_panel = "letter-31".into();
        for start in [51, 101, 151, 201] {
            let target = format!("next-{start}");
            assert!(append(&mut d, &target, batch(start)));
            assert!(!append(&mut d, &target, batch(start)));
        }
        assert_eq!(d.panel.len(), 250);
        assert!(d.mail_page.as_ref().unwrap().next.is_empty());
        assert_eq!(d.panel.last().unwrap().id, "letter-250");
        assert_eq!(d.active_panel, "letter-31");
        assert_eq!(d.panel[49].group, d.panel[50].group);
        assert!(!d.panel[49].group.is_empty());
        let rows = visible(&d, &HashSet::new(), "", reader::Filter::All);
        assert_eq!(rows.len(), 249);
        assert_eq!(rows[49].count, 2);
        assert!(rows[30].selected);
    }

    #[test]
    fn opening_a_letter_keeps_the_pending_page_and_poll_preserves_progress() {
        let mut h = History::default();
        let mut folder = batch(1);
        let tab = folder.active_tab.clone();
        let id = "mail-client:letter~selected";
        folder.panel_kind = "mail".into();
        folder.panel[0].id = id.into();
        h.applied(&mut folder, None, &tab);
        let cursor = h.begin_next(&folder).unwrap();
        let mut letter = dsl::Document {
            active_tab: tab.clone(),
            heading: "Тема письма".into(),
            ..Default::default()
        };
        super::dock::panel(&mut letter, id, Some(&folder));
        h.applied(&mut letter, Some(&folder), id);
        assert!(h.begin_next(&letter).is_none());
        assert_eq!(h.loading.take(), Some(cursor.clone()));
        assert!(append(&mut letter, &cursor, batch(51)));
        assert_eq!(letter.active_panel, id);
        assert_eq!(letter.components[0].text, "Тема письма");
        let next = h.begin_next(&letter).unwrap();
        h.applied(&mut folder, Some(&letter), &tab);
        assert_eq!(folder.panel.len(), 100);
        assert_eq!(h.loading.take(), Some(next.clone()));
        assert!(append(&mut folder, &next, batch(101)));
        assert_eq!(folder.panel.len(), 150);
        assert_eq!(h.begin_next(&folder).as_deref(), Some("next-151"));
    }

    #[test]
    fn late_or_failed_pages_do_not_replace_the_list() {
        let mut d = batch(1);
        let mut foreign = batch(51);
        foreign.active_tab = "mail-client:folder~home".into();
        assert!(!append(&mut d, "next-51", foreign));
        let mut stale = batch(51);
        stale.mail_page.as_mut().unwrap().key = "different".into();
        assert!(!append(&mut d, "next-51", stale));
        assert!(!append(&mut d, "next-51", Default::default()));
        assert_eq!(d.panel.len(), 50);
        assert!(append(&mut d, "next-51", batch(51)));
        let mut h = History {
            head: 50,
            ..Default::default()
        };
        let mut updated = batch(1);
        updated.panel[0].starred = true;
        h.applied(&mut updated, Some(&d), "mail-client:folder~work");
        assert!(updated.panel[0].starred);
        assert_eq!(updated.panel.len(), 100);
        assert_eq!(updated.mail_page.unwrap().next, "next-101");
    }
}
