mod advice;
mod commands;
mod diagram_agent;
mod diagram_objects;
mod diagram_task;
mod diagrams;
mod embedded_images;
mod gallery;
mod inspector;
mod snippet;
pub(super) use gallery::GALLERY;
mod drafts;
mod export;
mod properties;
use super::*;
use crate::dsl::{WikiPage, WikiWorkspace};
use gpui_kit::component::input::{
    Editor as MarkdownEditor, EditorState, InputEvent, TextDecoration,
};
use gpui_kit::base::Side;

const ROOT: &str = "tasks:personal~wiki";
fn scope(project: &str) -> String {
    if project.is_empty() {
        String::new()
    } else {
        format!("@{project}")
    }
}
fn view(id: &str) -> String {
    format!("{ROOT}:view:{id}")
}
pub(in crate::view) fn delete_page_action(p: &WikiPage) -> dsl::Action {
    dsl::Action {
        action: "desk_wiki_delete".into(),
        target: format!("{}~{}", p.version, p.id),
        label: "Удалить страницу".into(),
        style: "destructive".into(),
        confirm: format!(
            "Удалить страницу «{}» и её историю версий? Дочерние страницы останутся и поднимутся на уровень выше.",
            p.title
        ),
        confirm_ok: "Удалить страницу".into(),
        ..Default::default()
    }
}

fn params(p: &WikiPage) -> HashMap<String, String> {
    HashMap::from([
        ("title".into(), p.title.clone()),
        ("body".into(), p.body.clone()),
        ("parent".into(), p.parent.clone()),
        ("project".into(), p.project.clone()),
        ("favorite".into(), p.favorite.to_string()),
    ])
}
#[derive(Default)]
pub(super) struct State {
    editor: Option<Editor>,
    image_cache: std::cell::RefCell<embedded_images::Cache>,
    search: Option<Entity<InputState>>,
    closed: HashSet<String>,
    picker: &'static str,
    extras: bool,
    revision: usize,
    snippet: Option<snippet::Active>,
    link_form: Option<usize>,
    focus_mode: bool,
    expanded: bool,
    templates: bool,
    form: Option<properties::Form>,
    prop_error: bool,
    source: bool,
    line_numbers: bool,
    tasks_open: bool,
    diagram_edit: Option<diagrams::Draft>,
    draw_fullscreen: Option<diagrams::Fullscreen>,
    draw_menu: Option<diagrams::DrawMenu>,
    diagram_objects: diagram_objects::Objects,
    diagram_proposal: diagram_agent::ProposalState,
    zoom: std::collections::HashMap<usize, i32>,
    show_code: HashSet<usize>,
    pub(super) new_canvas: Option<diagrams::Kind>,
    pub(super) gallery_search: Option<Entity<InputState>>,
    process_target: Option<(String, String)>,
    process_window: Option<diagrams::Draft>,
    process_history: Vec<String>,
    code_target: Option<(String, i64, usize)>,
    advice: advice::Advice,
    reading: bool,
    dismissed: Option<(usize, u64)>,
    choice: usize,
    section: Option<(String, String)>,
}
impl State {
    pub(super) fn cancel_process_transition(&mut self) {
        self.process_window = None;
        self.process_target = None;
    }
    // Only carry an explicit editor request to its intended destination.
    pub(super) fn take_destination(&mut self, target: &str) -> Self {
        let mut next = Self::default();
        let base = target.split('@').next().unwrap_or("");
        if base == "tasks:personal~wiki:new" {
            next.new_canvas = self.new_canvas.take();
        } else if let Some(id) = base.strip_prefix("tasks:personal~wiki:edit:") {
            next.process_target = self
                .process_target
                .take()
                .filter(|(wanted, _)| wanted == id);
            if next.process_target.is_some() {
                next.process_window = self.process_window.take();
                next.process_history = std::mem::take(&mut self.process_history);
            }
            next.code_target = self
                .code_target
                .take()
                .filter(|(wanted, _, _)| wanted == id);
            next.section = self.section.take().filter(|(wanted, _)| wanted == id);
        }
        next
    }
    pub(super) fn leave_page(&mut self) {
        self.editor = None;
        self.snippet = None;
        self.image_cache.get_mut().clear();
        self.reading = false;
        self.templates = false;
        self.choice = 0;
        self.dismissed = None;
        self.form = None;
        self.prop_error = false;
        self.source = false;
        self.picker = "";
        self.extras = false;
        self.revision = 0;
        self.link_form = None;
        self.tasks_open = false;
        self.show_code.clear();
        self.zoom.clear();
        self.diagram_edit = None;
        self.draw_fullscreen = None;
        self.draw_menu = None;
        self.diagram_objects = Default::default();
        self.diagram_proposal.clear();
        self.advice.clear();
        self.expanded = false;
        self.focus_mode = false;
    }
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
}
struct Editor {
    recovery: Option<WikiPage>,
    page: WikiPage,
    title: Entity<TextareaState>,
    body: Entity<EditorState>,
    previews: Rc<embedded_images::EditorPreviews>,
    dirty: bool,
    saving: bool,
    serial: u64,
    after: Option<String>,
    error: Option<String>,
}
fn wiki_saved_title(title: &str) -> String {
    title
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Editor {
    fn snapshot(&self, cx: &App) -> WikiPage {
        WikiPage {
            title: wiki_saved_title(&self.title.read(cx).value()),
            body: self.body.read(cx).value().to_string(),
            ..self.page.clone()
        }
    }
}
impl Desk {
    fn wiki_draft_root(&self) -> std::path::PathBuf {
        let Some(peer) = self
            .client
            .as_ref()
            .map(Client::profile_peer)
            .filter(|peer| *peer != "local")
        else {
            return self.profile.data.clone();
        };
        let namespace = peer
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        self.profile.data.join("server-profiles").join(namespace)
    }

    pub(super) fn preserve_profile_wiki(&self, cx: &App) -> Option<String> {
        let editor = self
            .wiki
            .editor
            .as_ref()
            .filter(|editor| editor.dirty || editor.saving)?;
        let draft = editor.snapshot(cx);
        let _ = drafts::save(&self.wiki_draft_root(), &draft, &self.screen);
        Some(format!(
            "{}
{}",
            draft.title, draft.body
        ))
    }

    pub(super) fn init_wiki(
        &mut self,
        doc: &dsl::Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(w) = &doc.wiki else { return };
        if doc.screen.starts_with(GALLERY) && self.wiki.gallery_search.is_none() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск по схемам"));
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            self.wiki.gallery_search = Some(search);
        }
        if self.wiki.search.is_none() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск по Вики"));
            cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
            self.wiki.search = Some(search);
        }
        if !doc.screen.contains("~wiki:view:") {
            self.start_article_editor(doc, w, window, cx);
        }
    }
    fn start_article_editor(
        &mut self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &w.current;
        if p.id.is_empty() || self.wiki.editor.as_ref().is_some_and(|e| e.page.id == p.id) {
            return;
        }
        let title = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .soft_wrap(true)
                .submit_on_enter(true)
                .placeholder("Название страницы")
                .default_value(p.title.clone())
        });
        let body = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("sema-wiki")
                .line_number(self.wiki.line_numbers)
                // Поля заголовка и текста начинаются с общего левого отступа.
                .gutter_side(Side::Right)
                .soft_wrap(true)
                .folding(true)
                .smart_indent(false)
                .placeholder("Начните писать…")
                .default_value(p.body.clone())
        });
        let requested = self.wiki.code_target.is_some();
        let code_target = self
            .wiki
            .code_target
            .take()
            .filter(|(id, version, at)| {
                *id == p.id && *version == p.version && p.body.is_char_boundary(*at)
            })
            .map(|(_, _, at)| at);
        let section = self.wiki.section.take().filter(|(id, _)| id == &p.id);
        let previews = embedded_images::EditorPreviews::new(&body);
        let decorations = body.update(cx, |field, cx| {
            field.set_spacer_provider(Some(previews.clone()), cx);
            let placeholders = previews.clone();
            field.set_fold_placeholder_renderer(Some(Rc::new(move |row| placeholders.render(row))), cx);
            field.set_highlighter_factory(
                std::rc::Rc::new(|_| Some(Box::new(properties::WikiLines))),
                cx,
            );
            let start = section
                .as_ref()
                .and_then(|(_, name)| heading_offset(&p.body, name))
                .or(code_target)
                .unwrap_or_else(|| properties::end(&p.body));
            field.set_selections(vec![(start..start, false)], cx);
            properties::fold(field, false, cx);
            field.create_decorations_collection(markdown_styles(&p.body, start..start, false), cx)
        });
        let mut last = (0..0, 0, false);
        cx.observe(&body, move |this, field, cx| {
            let Some(e) = this.wiki.editor.as_ref().filter(|e| e.body == field) else {
                return;
            };
            let b = field.read(cx);
            let key = (b.selected_range(), e.serial, this.wiki.source);
            if key != last {
                last = key;
                let spans = markdown_styles(&b.value(), last.0.clone(), last.2);
                decorations.set(spans, cx);
                cx.notify()
            }
        })
        .detach();
        cx.subscribe_in(&title, window, |this, field, ev: &InputEvent, win, cx| {
            if let Some(e) = &this.wiki.editor
                && e.title == *field
            {
                match ev {
                    InputEvent::Change => this.wiki_changed(cx),
                    InputEvent::PressEnter { shift: false, .. } => {
                        e.body.update(cx, |field, cx| field.focus(win, cx))
                    }
                    _ => {}
                }
            }
        })
        .detach();
        let mut previous_len = p.body.len();
        let mut has_meeting = properties::document_tags(&p.body)
            .iter()
            .any(|t| t.to_lowercase() == "встреча");
        cx.subscribe_in(
            &body,
            window,
            move |this, field, ev: &InputEvent, win, cx| {
                if matches!(ev, InputEvent::Change)
                    && this.wiki.editor.as_ref().is_some_and(|e| e.body == *field)
                {
                    let len = field.read(cx).value().len();
                    if len > previous_len + 256
                        && !this.wiki.source
                        && field.read(cx).value().contains("](data:image/")
                    {
                        field.update(cx, |b, cx| properties::fold(b, false, cx));
                    }
                    previous_len = len;
                    this.wiki_changed(cx);
                    let present = properties::document_tags(&field.read(cx).value())
                        .iter()
                        .any(|t| t.to_lowercase() == "встреча");
                    if present && !has_meeting {
                        let field = field.clone();
                        cx.spawn_in(win, async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(350))
                                .await;
                            let _ = this.update_in(cx, |this, win, cx| {
                                if this.wiki.editor.as_ref().is_some_and(|e| e.body == field)
                                    && let Some(raw) =
                                        properties::meeting_header(&field.read(cx).value())
                                {
                                    this.wiki.expanded = true;
                                    this.change_properties(Some(raw), win, cx);
                                }
                            });
                        })
                        .detach();
                    }
                    has_meeting = present;
                }
            },
        )
        .detach();
        let recovery = drafts::load(&self.wiki_draft_root(), p, &doc.screen, &w.pages);
        if recovery.is_none() {
            if p.title.is_empty() {
                title.update(cx, |field, cx| field.focus(window, cx))
            } else {
                body.update(cx, |field, cx| field.focus(window, cx))
            }
        }
        self.wiki.editor = Some(Editor {
            recovery,
            page: p.clone(),
            title,
            body,
            previews,
            dirty: false,
            saving: false,
            serial: 0,
            after: None,
            error: None,
        });
        if let Some((id, key)) = self.wiki.process_target.take() {
            if id == p.id
                && self
                    .wiki
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.recovery.is_none())
            {
                self.open_process_key(&key, window, cx);
            }
            self.wiki.process_window = None;
        } else if let Some(at) = code_target
            && self
                .wiki
                .editor
                .as_ref()
                .is_some_and(|e| e.recovery.is_none())
            && let Some(b) = diagrams::blocks(&p.body)
                .into_iter()
                .find(|b| b.code.start == at)
        {
            self.start_diagram(b, window, cx)
        } else if requested {
            self.error = Some("Документ изменился. Откройте нужную схему ещё раз.".into());
            self.wiki.reading = true;
        } else if let Some(kind) = self.wiki.new_canvas.take()
            && doc.screen.starts_with("tasks:personal~wiki:new")
            && p.version == 0
            && p.body.is_empty()
            && self
                .wiki
                .editor
                .as_ref()
                .is_some_and(|e| e.recovery.is_none())
        {
            let block = diagrams::Block {
                kind,
                code: 0..0,
                range: 0..0,
            };
            if kind == diagrams::Kind::Draw {
                match diagrams::draw_edit::starter() {
                    Ok(xml) => {
                        self.start_native_diagram(block, xml, Some(String::new()), window, cx)
                    }
                    Err(error) => {
                        self.error = Some(error);
                        cx.notify();
                    }
                }
            } else {
                self.open_canvas(
                    block,
                    kind.template().into(),
                    Some(String::new()),
                    window,
                    cx,
                );
            }
        }
    }
    fn wiki_changed(&mut self, cx: &mut Context<Self>) {
        let draft_root = self.wiki_draft_root();
        let Some(e) = &mut self.wiki.editor else {
            return;
        };
        if e.recovery.is_some() {
            return;
        }
        e.dirty = true;
        e.serial += 1;
        e.error = None;
        let serial = e.serial;
        if e.page.version == 0 && !e.saving {
            let _ = drafts::save(&draft_root, &e.snapshot(cx), &self.screen);
        }
        let id = e.title.entity_id();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(850))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .wiki
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.serial == serial && e.title.entity_id() == id && e.dirty)
                {
                    this.save_wiki(cx)
                }
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn wiki_before_navigation(&mut self, target: &str, cx: &mut Context<Self>) -> bool {
        if self.wiki.diagram_edit.is_some() {
            self.error = Some("Завершите редактирование схемы или нажмите «Отмена».".into());
            cx.notify();
            return true;
        }
        let Some(e) = &mut self.wiki.editor else {
            return false;
        };
        let p = e.snapshot(cx);
        if !e.saving && p.version == 0 && p.title.is_empty() && p.body.trim().is_empty() {
            return false;
        }
        if !e.dirty && !e.saving && !(p.version == 0 && target == view(&p.id)) {
            return false;
        }
        e.after = Some(target.to_owned());
        self.save_wiki(cx);
        true
    }
    fn save_wiki(&mut self, cx: &mut Context<Self>) {
        let draft_root = self.wiki_draft_root();
        let Some(e) = &mut self.wiki.editor else {
            return;
        };
        if e.saving || e.recovery.is_some() {
            return;
        }
        let mut p = e.snapshot(cx);
        if p.title.is_empty() {
            if p.version == 0 && p.body.trim().is_empty() {
                e.after = None;
                e.dirty = false;
                cx.notify();
                return;
            }
            p.title = "Без названия".into();
        }
        let backed_up = drafts::save(&draft_root, &p, &self.screen).is_ok();
        let Some(client) = self.client.clone() else {
            self.wiki.process_window = None;
            self.wiki.process_target = None;
            e.error = Some("Нет соединения".into());
            e.after = None;
            cx.notify();
            return;
        };
        e.saving = true;
        e.dirty = false;
        e.error = None;
        let token = e.title.entity_id();
        let req = ActionRequest {
            action: "desk_wiki_save".into(),
            target: format!("{}~{}", p.id, p.version),
            screen: self.screen.clone(),
            filter: String::new(),
            params: params(&p),
        };
        let task = cx
            .background_executor()
            .spawn(async move { client.action(&req) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(e) = &mut this.wiki.editor else {
                    return;
                };
                if e.title.entity_id() != token {
                    return;
                }
                e.saving = false;
                let result = result.map_err(|err| err.to_string()).and_then(|d| {
                    d.wiki
                        .filter(|w| {
                            w.current.id == p.id
                                && (w.current.version == p.version + 1
                                    || (w.current.version == p.version
                                        && w.current.body == p.body
                                        && w.current.title == p.title
                                        && w.current.project == p.project
                                        && w.current.favorite == p.favorite
                                        && w.current.parent == p.parent))
                        })
                        .ok_or_else(|| "Не удалось подтвердить версию страницы".to_string())
                });
                match result {
                    Ok(w) => {
                        if !e.dirty {
                            drafts::clear(&draft_root, &p)
                        }
                        e.page.version = w.current.version;
                        e.page.updated = w.current.updated;
                        e.page.created = w.current.created;
                        if let Some(doc) = &mut this.doc {
                            Arc::make_mut(doc).wiki = Some(w)
                        }
                        if e.dirty {
                            this.save_wiki(cx)
                        } else if let Some(target) = e.after.take() {
                            this.navigate(target, cx)
                        }
                    }
                    Err(msg) => {
                        this.wiki.process_window = None;
                        this.wiki.process_target = None;
                        e.error = Some(if backed_up {
                            format!("{msg} · Черновик на устройстве")
                        } else {
                            msg
                        });
                        e.dirty = true;
                        e.after = None;
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn wiki_update(&mut self, p: WikiPage, cx: &mut Context<Self>) {
        self.wiki.picker = "";
        if let Some(e) = &mut self.wiki.editor {
            if e.recovery.is_some() {
                return;
            }
            e.page.favorite = p.favorite;
            e.page.project = p.project;
            e.page.parent = p.parent;
            self.wiki_changed(cx)
        } else if !self.busy {
            self.post(
                dsl::Action {
                    action: "desk_wiki_save".into(),
                    target: format!("{}~{}", p.id, p.version),
                    ..Default::default()
                },
                params(&p),
                cx,
            )
        }
    }
}
fn projects(doc: &dsl::Document) -> Vec<(String, String)> {
    let mut out = Vec::new();
    out.extend(doc.panel.iter().filter_map(|i| {
        i.id.strip_prefix("tasks:personal~wiki@")
            .map(|id| (id.to_owned(), i.title.clone()))
    }));
    out.push((String::new(), "Общая база".into()));
    out
}
fn candidates(w: &WikiWorkspace, p: &WikiPage) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "Без родителя".into())];
    let map: HashMap<_, _> = w
        .pages
        .iter()
        .map(|x| (x.id.as_str(), x.parent.as_str()))
        .collect();
    for x in w.pages.iter().filter(|x| x.project == p.project) {
        let mut id = x.id.as_str();
        for _ in 0..=map.len() {
            if id == p.id {
                break;
            }
            if id.is_empty() {
                out.push((x.id.clone(), x.title.clone()));
                break;
            }
            id = map.get(id).copied().unwrap_or("");
        }
    }
    out
}
impl Desk {
    pub(in crate::view) fn wiki_delete_control(
        &self,
        id: String,
        action: dsl::Action,
        unsaved: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(eid(id))
            .small()
            .ghost()
            .icon(Icon::default().path(reader::TRASH))
            .tooltip("Удалить страницу")
            .accessibility_label("Удалить страницу")
            .disabled(self.busy || unsaved)
            .on_click(cx.listener(move |this, _, win, cx| {
                this.run(action.clone(), HashMap::new(), false, win, cx)
            }))
    }

    fn wiki_nav(
        &self,
        id: String,
        label: &str,
        target: String,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let full_title = label.to_owned();
        div()
            .id(eid(id))
            .flex_1()
            .min_w(px(0.))
            .rounded_md()
            .py(px(6.))
            .px(px(8.))
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(accesskit::Role::Link)
            .aria_label(s(label))
            .focus_visible(|d| d.underline())
            .tooltip(move |win, cx| {
                gpui_kit::component::tooltip::Tooltip::new(full_title.clone()).build(win, cx)
            })
            .hover(|el| el.bg(c(pal::SURFACE)))
            .when(active, |el| el.bg(c(pal::ACCENT_BG)))
            .child(text(label, 14., if active { pal::ACCENT } else { pal::TEXT }).truncate())
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
            .into_any_element()
    }
    fn wiki_toggle(&self, id: String, title: &str, cx: &mut Context<Self>) -> Button {
        let action = if self.wiki.closed.contains(&id) {
            "Развернуть"
        } else {
            "Свернуть"
        };
        Button::new(eid(format!("fold-{id}")))
            .accessibility_label(s(&format!("{action} · {title}")))
            .tooltip(action)
            .ghost()
            .small()
            .label(if self.wiki.closed.contains(&id) {
                "▸"
            } else {
                "▾"
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.wiki.closed.remove(&id) {
                    this.wiki.closed.insert(id.clone());
                }
                cx.notify()
            }))
    }
    pub(super) fn wiki_tree_tools(&self, w: &WikiWorkspace, cx: &mut Context<Self>) -> AnyElement {
        let mut tools = h_flex().w_full().items_center().gap(px(4.));
        if let Some(search) = &self.wiki.search {
            tools = tools.child(div().flex_1().min_w_0().child(Input::new(search)));
        }
        tools
            .child(self.wiki_new(&w.project, cx))
            .into_any_element()
    }

    pub(super) fn wiki_tree(
        &self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let q = self
            .wiki
            .search
            .as_ref()
            .map(|search| search.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let mut list = v_flex().id("wiki-tree").flex_none().w_full().gap(px(3.));
        let mut pages = w.pages.iter().collect::<Vec<_>>();
        pages.sort_by_cached_key(|x| x.title.to_lowercase());
        let link = |p: &WikiPage, prefix: &str, cx: &mut Context<Self>| {
            self.wiki_nav(
                format!("{prefix}{}", p.id),
                &p.title,
                view(&p.id),
                w.current.id == p.id,
                cx,
            )
        };
        if q.is_empty() {
            if pages.iter().any(|p| p.favorite) {
                list = list.child(
                    text("Избранное", 13., pal::MUTED)
                        .font_weight(FontWeight::SEMIBOLD)
                        .mt(px(18.))
                        .mb(px(5.)),
                );
                for p in pages.iter().filter(|p| p.favorite) {
                    list = list.child(
                        h_flex()
                            .child(text("★", 14., pal::WARN))
                            .child(link(p, "fav", cx)),
                    )
                }
            }
            list = list.child(
                text("Страницы", 13., pal::MUTED)
                    .font_weight(FontWeight::SEMIBOLD)
                    .pl(px(10.))
                    .mt(px(12.))
                    .mb(px(5.)),
            );
            let mut children: HashMap<(&str, &str), Vec<&WikiPage>> = HashMap::new();
            for p in pages {
                children.entry((&p.project, &p.parent)).or_default().push(p)
            }
            let groups: Vec<_> = projects(doc)
                .into_iter()
                .filter(|(id, _)| children.contains_key(&(id.as_str(), "")))
                .collect();
            let grouped = groups.len() > 1;
            for (project, name) in groups {
                if grouped {
                    let key = format!("project-{project}");
                    list = list.child(
                        h_flex()
                            .child(self.wiki_toggle(key.clone(), &name, cx))
                            .child(text(&name, 13., pal::MUTED).truncate().flex_1().min_w_0()),
                    );
                    if self.wiki.closed.contains(&key) {
                        continue;
                    }
                }
                let mut stack = vec![(None::<&WikiPage>, 0usize)];
                while let Some((page, depth)) = stack.pop() {
                    let parent = page.map_or("", |p| p.id.as_str());
                    if let Some(p) = page {
                        let mut row = h_flex().pl(px(depth.min(6) as f32 * 13.));
                        if children.contains_key(&(project.as_str(), parent)) {
                            row = row.child(self.wiki_toggle(parent.to_owned(), &p.title, cx))
                        } else {
                            row = row.child(div().w(px(24.)))
                        }
                        list = list.child(row.child(link(p, "page", cx)));
                        if self.wiki.closed.contains(parent) {
                            continue;
                        }
                    }
                    if let Some(group) = children.get(&(project.as_str(), parent)) {
                        stack.extend(group.iter().rev().map(|p| (Some(*p), depth + 1)))
                    }
                }
            }
        } else {
            let mut found = false;
            for p in pages.iter().filter(|p| properties::matches_page(p, &q)) {
                found = true;
                list = list.child(h_flex().child(link(p, "hit", cx)))
            }
            if !found {
                list = list.child(text("Страниц не найдено", 13., pal::MUTED))
            }
        }
        list.into_any_element()
    }
    fn wiki_new(&self, project: &str, cx: &mut Context<Self>) -> Button {
        let target = format!("{ROOT}:new{}", scope(project));
        Button::new("new-wiki")
            .ghost()
            .small()
            .icon(Icon::default().path("icons/plus.svg"))
            .tooltip("Новая страница")
            .accessibility_label("Новая страница")
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
    }
}
fn heading_offset(body: &str, target: &str) -> Option<usize> {
    let mut start = properties::end(body);
    let mut fenced = false;
    for line in body[start..].split_inclusive('\n') {
        let text = line.trim();
        if text.starts_with("```") || text.starts_with("~~~") {
            fenced = !fenced
        }
        let level = text.bytes().take_while(|b| *b == b'#').count();
        if !fenced
            && (1..=6).contains(&level)
            && text[level..].starts_with(' ')
            && text[level..].trim() == target
        {
            return Some(start);
        }
        start += line.len();
    }
    None
}
fn linked(raw: &str, w: &WikiWorkspace) -> String {
    let mut rest = raw;
    let mut out = String::new();
    while let Some((before, tail)) = rest.split_once("[[") {
        let Some((name, after)) = tail.split_once("]]") else {
            break;
        };
        out.push_str(before);
        let mut matches = w.pages.iter().filter(|x| {
            let target = name.split(['|', '#']).next().unwrap_or("");
            x.project == w.current.project
                && (x.title == target
                    || x.properties
                        .get("aliases")
                        .is_some_and(|names| names.iter().any(|a| a == target)))
        });
        if let Some(p) = matches.next()
            && matches.next().is_none()
            && !name.contains(['[', ']', '\n', '\\'])
        {
            let label = name.split_once('|').map_or(name, |(_, l)| l);
            let suffix = name
                .split('|')
                .next()
                .and_then(|n| n.split_once('#'))
                .map(|(_, h)| {
                    format!(
                        "/{}",
                        h.as_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>()
                    )
                })
                .unwrap_or_default();
            out.push_str(&format!("[{label}](https://wiki.invalid/{}{suffix})", p.id));
        } else {
            out.push_str(&format!("[[{name}]]"))
        }
        rest = after;
    }
    out.push_str(rest);
    out.replace("![", "\\![")
}
// Позиции из дерева Markdown исключают код и учитывают вложенные списки.
// Храним байтовый индекс самого флажка, чтобы сохранить отступ и вид маркера.
fn task_marks(body: &str) -> Vec<(usize, bool)> {
    use markdown::mdast::Node;
    fn collect(node: &Node, body: &str, marks: &mut Vec<(usize, bool)>) {
        if let Node::ListItem(item) = node
            && let (Some(done), Some(pos)) = (item.checked, item.position.as_ref())
            && let Some(line) = body.get(pos.start.offset..).and_then(|v| v.lines().next())
            && let Some(index) = line.find('[')
            && matches!(line.as_bytes().get(index + 1), Some(b' ' | b'x' | b'X'))
        {
            marks.push((pos.start.offset + index + 1, done));
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, body, marks);
            }
        }
    }
    let mut marks = Vec::new();
    if let Ok(tree) = markdown::to_mdast(body, &markdown::ParseOptions::gfm()) {
        collect(&tree, body, &mut marks);
    }
    marks
}

fn check(line: &str) -> Option<bool> {
    match line.get(..6)? {
        "- [ ] " => Some(false),
        "- [x] " | "- [X] " => Some(true),
        _ => None,
    }
}
fn single_diagram(body: &str) -> Option<diagrams::Block> {
    let start = diagram_objects::body_start(body);
    if !body[start..].contains("```") && !body[start..].contains("~~~") {
        return None;
    }
    let mut blocks = diagrams::blocks(body).into_iter();
    let block = blocks.next()?;
    if blocks.next().is_some()
        || !body.get(start..block.range.start)?.trim().is_empty()
        || !body.get(block.range.end..)?.trim().is_empty()
    {
        return None;
    }
    Some(block)
}

impl Desk {
    fn wiki_markdown(
        &self,
        w: &WikiWorkspace,
        raw: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let images = embedded_images::standalone_images(raw);
        if images.is_empty() {
            return self.wiki_markdown_text(w, raw, index, cx);
        }
        let mut page = v_flex().min_w_0().w_full().gap(px(8.));
        let mut at = 0;
        for image in images {
            if !raw[at..image.range.start].trim().is_empty() {
                page = page.child(self.wiki_markdown_text(
                    w,
                    &raw[at..image.range.start],
                    index + at,
                    cx,
                ));
            }
            let decoded =
                self.wiki
                    .image_cache
                    .borrow_mut()
                    .get(&w.current.id, w.current.version, &image);
            at = image.range.end;
            if let Some(decoded) = decoded {
                let ratio = decoded.width as f32 / decoded.height as f32;
                let width = (decoded.width as f32).min(880.).min(680. * ratio);
                page = page.child(
                    v_flex()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .max_w(px(width))
                                .aspect_ratio(ratio)
                                .child(
                                    gpui::img(decoded.image)
                                        .absolute()
                                        .inset_0()
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Contain),
                                ),
                        )
                        .when(!image.alt.trim().is_empty(), |block| {
                            block.child(text(&image.alt, 12., pal::MUTED).whitespace_normal())
                        }),
                );
            } else {
                page = page.child(
                    text(
                        if image.alt.trim().is_empty() {
                            "Встроенное изображение недоступно."
                        } else {
                            &image.alt
                        },
                        13.,
                        pal::MUTED,
                    )
                    .whitespace_normal(),
                );
            }
        }
        if !raw[at..].trim().is_empty() {
            page = page.child(self.wiki_markdown_text(w, &raw[at..], index + at, cx));
        }
        page.into_any_element()
    }

    fn wiki_markdown_text(
        &self,
        w: &WikiWorkspace,
        raw: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let owner = cx.weak_entity();
        let ids = w
            .pages
            .iter()
            .filter(|x| x.project == w.current.project)
            .map(|p| p.id.clone())
            .collect::<HashSet<_>>();
        gpui_kit::component::text::TextView::markdown(
            eid(format!(
                "wiki-{}-{}-{index}",
                w.current.id, w.current.version
            )),
            linked(&diagrams::hide_legacy_markup(raw), w),
        )
        .selectable(true)
        .on_link_click(move |url, _, _, cx| {
            if let Some(id) = url.strip_prefix("https://wiki.invalid/") {
                let (id, section) = id.split_once('/').unwrap_or((id, ""));
                if ids.contains(id) {
                    let _ = owner.update(cx, |this, cx| {
                        if !section.is_empty()
                            && section.is_ascii()
                            && section.len() % 2 == 0
                            && let Ok(bytes) = (0..section.len())
                                .step_by(2)
                                .map(|i| u8::from_str_radix(&section[i..i + 2], 16))
                                .collect::<Result<Vec<_>, _>>()
                            && let Ok(name) = String::from_utf8(bytes)
                        {
                            this.wiki.section = Some((id.to_owned(), name));
                            this.navigate(format!("{ROOT}:edit:{id}"), cx)
                        } else {
                            this.navigate(view(id), cx)
                        }
                    });
                }
            } else if url.starts_with("https://") || url.starts_with("http://") {
                cx.open_url(url)
            }
        })
        .into_any_element()
    }
    fn wiki_read(
        &self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = &w.current;
        let mut page = v_flex()
            .gap(px(10.))
            .flex_none()
            .w_full()
            .min_w_0()
            .px(gpui_kit::component::Size::default().input_px())
            .text_size(px(18.))
            .line_height(px(30.))
            .child(
                text(
                    if p.title.is_empty() {
                        "Без названия"
                    } else {
                        &p.title
                    },
                    36.,
                    pal::TEXT,
                )
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .line_height(px(45.))
                .font_weight(FontWeight::BOLD)
                .mb(px(4.)),
            );
        page = page.child(self.property_panel(doc, p, false, cx));
        let content_start = diagram_objects::body_start(&p.body);
        if p.body[content_start..].trim().is_empty() {
            page = page.child(text(
                "Нажмите «Изменить», чтобы добавить текст.",
                15.,
                pal::FAINT,
            ))
        }
        let mut offset = content_start;
        let mut start = offset;
        let origin = offset;
        let mut marks = task_marks(&p.body[origin..]).into_iter().peekable();
        let mut snippets = snippet::blocks(&p.body, origin).into_iter().peekable();
        let mut diagrams = diagrams::blocks(&p.body).into_iter().peekable();
        for line in p.body[offset..].split_inclusive('\n') {
            if let Some(code) = snippets.next_if(|item| item.range.start < offset + line.len()) {
                if start < offset {
                    page = page.child(self.wiki_markdown(w, &p.body[start..offset], start, cx));
                }
                start = code.range.end;
                page = page.child(self.article_code(code, cx));
            }
            if let Some(block) = diagrams.next_if(|b| b.range.start < offset + line.len()) {
                if start < offset {
                    page = page.child(self.wiki_markdown(w, &p.body[start..offset], start, cx))
                }
                page = page.child(self.diagram_card(p, &block, cx));
                start = block.range.end;
            }
            if let Some((index, done)) =
                marks.next_if(|(index, _)| origin + index < offset + line.len())
            {
                if start < offset {
                    page = page.child(self.wiki_markdown(w, &p.body[start..offset], start, cx))
                }
                let pos = origin + index;
                let expected = if done { p.body.as_bytes()[pos] } else { b' ' };
                page = page.child(
                    h_flex()
                        .gap(px(6.))
                        .child(
                            Button::new(eid(format!("check-{offset}")))
                                .ghost()
                                .small()
                                .label(if done { "☑" } else { "☐" })
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    if let Some(e) = &this.wiki.editor {
                                        e.body.update(cx, |b, cx| {
                                            if b.value().as_bytes().get(pos) != Some(&expected) {
                                                return;
                                            }
                                            let selections = b.selections();
                                            b.set_selections(vec![(pos..pos + 1, false)], cx);
                                            b.replace(if done { " " } else { "x" }, win, cx);
                                            b.set_selections(selections, cx)
                                        });
                                        this.wiki_changed(cx)
                                    } else if let Some(w) =
                                        this.doc.as_ref().and_then(|d| d.wiki.as_ref())
                                    {
                                        let mut p = w.current.clone();
                                        if p.body.as_bytes().get(pos) == Some(&expected) {
                                            p.body.replace_range(
                                                pos..pos + 1,
                                                if done { " " } else { "x" },
                                            );
                                            this.wiki_update(p, cx)
                                        }
                                    }
                                })),
                        )
                        .child(div().flex_1().min_w(px(0.)).child(self.wiki_markdown(
                            w,
                            line[pos - offset + 2..].trim_start(),
                            pos,
                            cx,
                        ))),
                );
                start = offset + line.len();
            }
            offset += line.len();
        }
        if start < p.body.len() {
            page = page.child(self.wiki_markdown(w, &p.body[start..], start, cx))
        }
        page.into_any_element()
    }
    fn wiki_source_button(
        &self,
        editor: &Editor,
        diagram_page: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let body = editor.body.clone();
        Button::new("source")
            .tooltip("Переключить исходный текст страницы")
            .small()
            .ghost()
            .label(match (self.wiki.source, diagram_page) {
                (false, _) => "Markdown",
                (true, true) => "Схема",
                (true, false) => "Оформление",
            })
            .on_click(cx.listener(move |this, _, win, cx| {
                let source = !this.wiki.source;
                let portable = if source {
                    match diagrams::portable_markdown(&body.read(cx).value()) {
                        Ok(portable) => portable,
                        Err(error) => {
                            this.error = Some(error);
                            cx.notify();
                            return;
                        }
                    }
                } else {
                    None
                };
                this.wiki.source = source;
                this.wiki.form = None;
                this.error = None;
                let show_diagram = diagram_page && !source;
                body.update(cx, |b, cx| {
                    if let Some(portable) = portable {
                        b.set_value(portable, win, cx);
                    }
                    properties::fold(b, source, cx);
                    if !show_diagram {
                        b.focus(win, cx);
                    }
                });
                cx.notify();
            }))
    }

    fn wiki_tools(
        &self,
        e: &Editor,
        diagram_page: bool,
        legacy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut tools = h_flex()
            .flex_wrap()
            .gap(px(3.))
            .px(px(14.))
            .py(px(6.))
            .bg(c(pal::BG))
            .border_b_1()
            .border_color(c(pal::BORDER));
        if legacy || diagram_page && !self.wiki.source {
            return tools
                .child(div().flex_1())
                .child(self.wiki_source_button(e, diagram_page, cx))
                .into_any_element();
        }
        for (icon, hint, left, right) in [
            ("icons/heading-2.svg", "Заголовок второго уровня", "## ", ""),
            ("icons/bold.svg", "Полужирный", "**", "**"),
            ("icons/italic.svg", "Курсив", "*", "*"),
            ("icons/strikethrough.svg", "Зачёркнутый", "~~", "~~"),
            ("icons/list.svg", "Маркированный список", "- ", ""),
            ("icons/list-checks.svg", "Чек-лист", "- [ ] ", ""),
            ("icons/code.svg", "Код", "`", "`"),
            ("icons/link.svg", "Ссылка на страницу", "[[", "]]"),
            ("icons/quote.svg", "Цитата", "> ", ""),
        ] {
            tools = tools.child(
                Button::new(eid(hint))
                    .ghost()
                    .small()
                    .icon(Icon::default().path(icon))
                    .tooltip(hint)
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if let Some(e) = &this.wiki.editor {
                            e.body.update(cx, |b, cx| {
                                let selected = b.selected_value();
                                let start = b.selected_range().start + left.len();
                                b.replace(format!("{left}{selected}{right}"), win, cx);
                                b.set_selections(vec![(start..start + selected.len(), false)], cx);
                                b.focus(win, cx);
                            });
                            this.wiki_changed(cx);
                        }
                    })),
            )
        }
        let body = e.body.clone();
        let value = body.read(cx).value();
        if value.contains("```") || value.contains("~~~") {
            let existing = diagrams::blocks(&value)
                .into_iter()
                .filter(|b| b.kind != diagrams::Kind::Mermaid)
                .collect::<Vec<_>>();
            if !existing.is_empty() {
                tools = tools.child(self.edit_canvases(existing, cx));
            }
        }
        tools = tools
            .child(self.insert_diagram(cx))
            .child(
                Button::new("wiki-preview")
                    .small()
                    .ghost()
                    .icon(Icon::default().path("icons/eye.svg"))
                    .tooltip("Просмотр · ⌘E")
                    .on_click(cx.listener(|this, _, win, cx| this.toggle_wiki_read(win, cx))),
            )
            .child(div().flex_1())
            .child(self.wiki_source_button(e, diagram_page, cx))
            .child(
                Button::new("numbers")
                    .small()
                    .ghost()
                    .label(if self.wiki.line_numbers {
                        "✓ №"
                    } else {
                        "№"
                    })
                    .tooltip("Номера строк")
                    .on_click(cx.listener(|this, _, win, cx| {
                        this.wiki.line_numbers = !this.wiki.line_numbers;
                        if let Some(e) = &this.wiki.editor {
                            e.body.update(cx, |b, cx| {
                                b.set_line_number(this.wiki.line_numbers, win, cx)
                            })
                        }
                    })),
            );
        tools.into_any_element()
    }
    fn legacy_page_content(
        &self,
        workspace: &WikiWorkspace,
        page: &WikiPage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut content = v_flex()
            .id(eid(format!("wiki-protected-diagrams-{}", page.id)))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_y_scroll()
            .gap(px(8.));
        let mut start = diagram_objects::body_start(&page.body);
        for block in diagrams::blocks(&page.body) {
            if let Some(prose) = page
                .body
                .get(start..block.range.start)
                .filter(|text| !text.trim().is_empty())
            {
                content = content.child(self.wiki_markdown(workspace, prose, start, cx));
            }
            content = content.child(self.diagram_card(page, &block, cx));
            start = block.range.end;
        }
        if let Some(prose) = page
            .body
            .get(start..)
            .filter(|text| !text.trim().is_empty())
        {
            content = content.child(self.wiki_markdown(workspace, prose, start, cx));
        }
        content.into_any_element()
    }

    fn wiki_write(
        &self,
        doc: &dsl::Document,
        e: &Editor,
        page: &WikiPage,
        workspace: &WikiWorkspace,
        diagram: Option<&diagrams::Block>,
        legacy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .gap(px(4.))
            .child(
                Textarea::new(&e.title)
                    .appearance(false)
                    .bordered(false)
                    .aria_label("Название страницы")
                    .w_full()
                    .min_w_0()
                    .text_size(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(45.))
                    .p(px(0.))
                    .flex_shrink_0(),
            )
            .when(!self.wiki.source, |v| {
                v.child(self.property_panel(doc, page, true, cx))
            })
            .when(diagram.is_none() && !legacy, |view| {
                view.children(self.completion_bar(cx))
            })
            .child(if legacy {
                self.legacy_page_content(workspace, page, cx)
            } else if let Some(block) = diagram {
                div()
                    .id(eid(format!("wiki-diagram-editor-{}", page.id)))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(self.diagram_card(page, block, cx))
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .overflow_hidden()
                    .when(!self.wiki.source, |view| {
                        use gpui_kit::component::input::{GutterColumn, InputHitArea};

                        let body = e.body.clone();
                        let previews = e.previews.clone();
                        view.capture_any_mouse_down(move |event, _, cx| {
                            if event.button == MouseButton::Left
                                && let Some(hit) = body.read(cx).hit_test(event.position)
                                && matches!(hit.area, InputHitArea::Gutter { column: Some(GutterColumn::FoldIcons), .. })
                                && hit.row.is_some_and(|row| previews.has_row(row))
                            {
                                cx.stop_propagation();
                            }
                        })
                    })
                    .child(
                        MarkdownEditor::new(&e.body)
                            .gutter_style(
                                gpui_kit::component::input::GutterStyle::default()
                                    .with_gap(px(14.))
                                    .with_line_number_font_size(px(13.))
                                    .with_line_number_color(c(pal::FAINT))
                                    .with_active_line_number_color(c(pal::ACCENT)),
                            )
                            .h(relative(1.))
                            .font_family("Sema Wiki")
                            .appearance(false)
                            .bordered(false)
                            .w_full()
                            .text_size(px(18.))
                            .line_height(px(30.)),
                    )
                    .into_any_element()
            })
            .into_any_element()
    }
    pub(super) fn wiki_page(
        &self,
        doc: &dsl::Document,
        w: &WikiWorkspace,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let edit = self.wiki.editor.as_ref();
        let p = edit.map_or_else(|| w.current.clone(), |e| e.snapshot(cx));
        let focus = self.wiki.focus_mode;
        let visibility = rail::workspace_visibility(self.sidebar_visible, width);
        let visible = !focus && visibility.unwrap_or(false);
        let mut row = h_flex()
            .size_full()
            .bg(c(pal::CARD))
            .capture_key_down(cx.listener(Self::wiki_key));
        if !focus {
            row = row.child(self.rail(doc, visibility, false, cx));
        }
        if visible {
            row = row.child(self.workspace_navigation(doc, cx))
        }
        let mut main = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .children(self.bars(cx));
        // Пока пользователь не выбрал версию, не монтируем поля и переключатели.
        if let Some(draft) = edit.and_then(|e| e.recovery.as_ref()) {
            let conflict = draft.version != p.version;
            let mut versions = v_flex()
                .id("compare-draft")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .p(px(8.))
                .gap(px(12.))
                .child(text("Несохранённый черновик", 21., pal::TEXT))
                .child(text(
                    &format!("Черновик · версия {} · {}", draft.version, draft.title),
                    15.,
                    pal::ACCENT,
                ))
                .child(text(&draft.body, 15., pal::TEXT));
            if p.version > 0 {
                versions = versions
                    .child(text(
                        &format!("На сервере · версия {} · {}", p.version, p.title),
                        15.,
                        pal::ACCENT,
                    ))
                    .child(text(&p.body, 15., pal::TEXT));
            }
            let actions = h_flex()
                .flex_wrap()
                .gap(px(8.))
                .p(px(8.))
                .child(
                    Button::new("recover")
                        .small()
                        .label(if conflict {
                            "Заменить текущую версию черновиком"
                        } else {
                            "Восстановить черновик"
                        })
                        .on_click(cx.listener(|this, _, win, cx| {
                            if let Some(e) = &mut this.wiki.editor
                                && let Some(draft) = e.recovery.take()
                            {
                                if e.page.version == 0 {
                                    e.page.id = draft.id;
                                }
                                e.page.project = draft.project;
                                e.page.parent = draft.parent;
                                e.page.favorite = draft.favorite;
                                e.title
                                    .update(cx, |field, cx| field.set_value(draft.title, win, cx));
                                e.body.update(cx, |b, cx| {
                                    b.set_value(draft.body, win, cx);
                                    properties::fold(b, this.wiki.source, cx)
                                });
                                this.wiki_changed(cx);
                            }
                        })),
                )
                .child(
                    Button::new("keep-server")
                        .small()
                        .label("Удалить черновик")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let draft_root = this.wiki_draft_root();
                            if let Some(e) = &mut this.wiki.editor
                                && let Some(draft) = e.recovery.take()
                            {
                                drafts::clear(&draft_root, &draft);
                                cx.notify();
                            }
                        })),
                );
            return row
                .child(main.child(versions).child(actions))
                .into_any_element();
        }
        if self.wiki.diagram_edit.is_some() {
            return row
                .child(main.child(self.diagram_editor(
                    width
                        - px(if visible {
                            320.
                        } else if focus {
                            0.
                        } else {
                            60.
                        }),
                    cx,
                )))
                .into_any_element();
        }
        let mut bar = h_flex()
            .flex_wrap()
            .gap(px(if width < px(1010.) { 1. } else { 5. }))
            .px(px(8.))
            .py(px(5.))
            .border_b_1()
            .border_color(c(pal::BORDER));
        if !visible && !focus {
            bar = bar.child(self.wiki_new(&p.project, cx))
        }
        let home = format!("{ROOT}{}", scope(&p.project));
        bar = bar.child(
            Button::new("wiki-home")
                .small()
                .ghost()
                .label("‹ Вики")
                .tooltip("К страницам проекта")
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(home.clone(), cx))),
        );
        let mut menu = v_flex()
            .id("location")
            .max_h(px(205.))
            .overflow_y_scroll()
            .bg(c(pal::CARD))
            .px(px(8.));
        for (kind, items, value) in [
            ("Проект", projects(doc), &p.project),
            ("Родитель", candidates(w, &p), &p.parent),
        ] {
            if kind == "Родитель" && value.is_empty() && (edit.is_none() || self.wiki.reading)
            {
                continue;
            }
            let name = items
                .iter()
                .find(|(id, _)| id == value)
                .map(|(_, n)| n.as_str())
                .unwrap_or(kind);
            bar = bar.child(text("/", 14., pal::FAINT));
            bar = bar.child(
                Button::new(eid(kind))
                    .small()
                    .ghost()
                    .label(s(&format!(
                        "{}  ⌄",
                        name.chars()
                            .take(if width < px(1010.) { 13 } else { 24 })
                            .collect::<String>()
                    )))
                    .tooltip(format!("{kind} · {name}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wiki.picker = if this.wiki.picker == kind { "" } else { kind };
                        cx.notify()
                    })),
            );
            if self.wiki.picker == kind {
                for (id, name) in items {
                    if &id == value {
                        continue;
                    }
                    let mut next = p.clone();
                    if kind == "Проект" {
                        if id != p.project {
                            next.parent.clear()
                        }
                        next.project = id.clone()
                    } else {
                        next.parent = id.clone()
                    }
                    menu = menu.child(
                        Button::new(eid(format!("location-{id}")))
                            .ghost()
                            .label(s(&name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.wiki_update(next.clone(), cx)
                            })),
                    )
                }
            }
        }
        let target = if edit.is_some() {
            if p.title.is_empty() && p.version == 0 && p.body.trim().is_empty() {
                ROOT.to_owned()
            } else {
                view(&p.id)
            }
        } else {
            format!("{ROOT}:edit:{}", p.id)
        };
        let mut star = p.clone();
        star.favorite = !star.favorite;
        bar = bar
            .child(
                text(&p.title, 14., pal::TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1()
                    .min_w(px(0.))
                    .truncate(),
            )
            .child(
                Button::new("wiki-focus")
                    .ghost()
                    .icon(Icon::default().path(if focus {
                        "icons/minimize-2.svg"
                    } else {
                        "icons/maximize-2.svg"
                    }))
                    .tooltip(if focus {
                        "Вернуть панели"
                    } else {
                        "На весь экран"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.focus_mode = !this.wiki.focus_mode;
                        cx.notify()
                    })),
            )
            .child(
                Button::new("star")
                    .ghost()
                    .label(if p.favorite { "★" } else { "☆" })
                    .tooltip("Избранное")
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.wiki_update(star.clone(), cx)),
                    ),
            )
            .child(self.wiki_advice_button(cx))
            .when(p.version > 0, |bar| {
                let action = delete_page_action(&p);
                let unsaved = edit.is_some_and(|e| e.dirty || e.saving || e.recovery.is_some());
                bar.child(self.wiki_delete_control("wiki-delete".into(), action, unsaved, cx))
            })
            .when(p.version > 0, |bar| {
                let route = inspector::route(&p.id);
                bar.child(
                    Button::new("wiki-history")
                        .small()
                        .ghost()
                        .icon(Icon::default().path("icons/clock.svg"))
                        .tooltip("История версий")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.navigate(route.clone(), cx)),
                        ),
                )
            })
            .child(
                Button::new("wiki-more")
                    .small()
                    .ghost()
                    .icon(Icon::default().path("icons/ellipsis.svg"))
                    .tooltip("Связи и действия со страницей")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wiki.extras = !this.wiki.extras;
                        this.wiki.picker = "";
                        cx.notify()
                    })),
            )
            .child(
                Button::new("mode")
                    .ghost()
                    .icon(
                        Icon::default().path(if edit.is_some() && !self.wiki.reading {
                            "icons/book-open.svg"
                        } else {
                            "icons/pencil.svg"
                        }),
                    )
                    .tooltip(if edit.is_some() && !self.wiki.reading {
                        "Готово · перейти к чтению"
                    } else {
                        "Изменить статью · ⌘E"
                    })
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if this.wiki.reading && this.wiki.editor.is_some() {
                            this.toggle_wiki_read(win, cx)
                        } else {
                            this.navigate(target.clone(), cx)
                        }
                    })),
            );
        let bar = bar.on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _, cx| {
                this.wiki.picker = "";
                this.wiki.extras = true;
                cx.stop_propagation();
                cx.notify()
            }),
        );
        main = main.child(bar).children(self.wiki_advice_panel(cx));
        if !self.wiki.picker.is_empty() {
            main = main.child(menu)
        }
        let diagram = edit.and_then(|_| single_diagram(&p.body));
        let legacy = edit.is_some() && diagrams::has_legacy_blocks(&p.body);
        if let Some(e) = edit.filter(|_| !self.wiki.reading) {
            main = main.child(self.wiki_tools(e, diagram.is_some(), legacy, cx));
        }
        let mut foot = h_flex()
            .flex_wrap()
            .gap(px(9.))
            .px(px(8.))
            .py(px(5.))
            .border_t_1()
            .border_color(c(pal::BORDER));
        let content = if let Some(e) = edit {
            if let Some(msg) = &e.error {
                foot = foot
                    .child(text(msg, 13., pal::ALERT).w_full())
                    .child(
                        Button::new("retry")
                            .small()
                            .label("Повторить")
                            .on_click(cx.listener(|this, _, _, cx| this.save_wiki(cx))),
                    )
                    .child(
                        Button::new("discard")
                            .small()
                            .label("Отменить правки")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let draft_root = this.wiki_draft_root();
                                if let Some(e) = this.wiki.editor.take() {
                                    drafts::clear(&draft_root, &e.page);
                                    this.navigate(
                                        if e.page.version > 0 {
                                            view(&e.page.id)
                                        } else {
                                            ROOT.into()
                                        },
                                        cx,
                                    )
                                }
                            })),
                    );
            } else {
                foot = foot.child(text(
                    if e.saving {
                        "Сохраняю…"
                    } else if e.dirty {
                        "Есть изменения"
                    } else if p.version == 0 {
                        "Автосохранение"
                    } else if p.title.is_empty() {
                        "✓  Сохранено как «Без названия»"
                    } else {
                        "✓  Сохранено"
                    },
                    13.,
                    pal::MUTED,
                ))
            }
            if self.wiki.reading {
                let mut preview = w.clone();
                preview.current = p.clone();
                self.wiki_read(doc, &preview, cx)
            } else {
                self.wiki_write(
                    doc,
                    e,
                    &p,
                    w,
                    diagram.as_ref().filter(|_| !self.wiki.source),
                    legacy,
                    cx,
                )
            }
        } else {
            foot = foot.child(text(&doc.subheading, 13., pal::MUTED));
            self.wiki_read(doc, w, cx)
        };
        foot = foot.child(div().flex_1()).child(text(
            &format!(
                "Слов  {}",
                p.body[properties::end(&p.body)..]
                    .split_whitespace()
                    .count()
            ),
            13.,
            pal::FAINT,
        ));
        let viewport = div().flex_1().min_h_0().min_w_0().w_full().p(px(8.));
        main = if edit.is_some() && !self.wiki.reading {
            main.child(viewport.overflow_hidden().child(content))
        } else {
            main.child(
                viewport
                    .id(eid(format!("wiki-doc-{}", p.id)))
                    .overflow_y_scroll()
                    .child(content),
            )
        }
        .child(foot);
        if self.wiki.extras {
            let tools = h_flex()
                .flex_wrap()
                .gap(px(5.))
                .child(
                    Button::new("wiki-settings")
                        .ghost()
                        .icon(Icon::default().path("icons/settings.svg"))
                        .tooltip("Настройки")
                        .on_click(cx.listener(|this, _, win, cx| this.show_centre(win, cx))),
                )
                .child(
                    Button::new("wiki-export")
                        .ghost()
                        .icon(Icon::default().path("icons/save.svg"))
                        .tooltip("Сохранить копию Markdown на диске")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let page = if let Some(e) = &this.wiki.editor {
                                if e.recovery.is_some() {
                                    return;
                                }
                                e.snapshot(cx)
                            } else if let Some(w) =
                                this.doc.as_ref().and_then(|doc| doc.wiki.as_ref())
                            {
                                w.current.clone()
                            } else {
                                return;
                            };
                            this.export_wiki(page, cx);
                        })),
                );
            let narrow = width < px(if visible { 1070. } else { 760. });
            let side = self.article_panel(doc, w, tools.into_any_element(), cx);
            if narrow {
                return row
                    .child(div().flex_1().min_w_0().h_full().child(side))
                    .into_any_element();
            }
            return row
                .child(main)
                .child(div().w(px(340.)).flex_none().h_full().child(side))
                .into_any_element();
        }
        row.child(main).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{WikiWorkspace, candidates, check, linked};
    fn sample() -> WikiWorkspace {
        serde_json::from_str(r#"{"Project":"","Current":{"ID":"a","Version":1,"Title":"План"},"Pages":[{"ID":"a","Title":"План"},{"ID":"b","Title":"Шаг","Parent":"a"},{"ID":"c","Title":"Итог","Parent":"b"},{"ID":"d","Title":"Сводка"},{"ID":"e","Title":"Сводка","Project":"другой"}],"Backlinks":null}"#).unwrap()
    }
    #[test]
    fn only_a_standalone_diagram_replaces_the_visual_body_editor() {
        let draw = "~~~drawio\n<mxGraphModel/>\n~~~";
        let page = format!("---\ntags: [план]\n---\n\n  {draw}\n\n");
        let block = super::single_diagram(&page).unwrap();
        assert_eq!(block.kind, super::diagrams::Kind::Draw);
        assert!(super::single_diagram("~~~sema\n{}\n~~~").is_some());
        assert!(super::single_diagram(&format!("{draw}\n\nОписание")).is_none());
        assert!(super::single_diagram(&format!("Описание\n\n{draw}")).is_none());
        assert!(super::single_diagram(&format!("{draw}\n\n{draw}")).is_none());
        assert!(super::single_diagram("~~~text\nЗаметка\n~~~").is_none());
    }

    #[test]
    fn long_title_stays_a_single_logical_line_when_saved() {
        let title = "Память кода — доступ для Codex и Pi и проверка записи";
        assert_eq!(super::wiki_saved_title(title), title);
        assert_eq!(
            super::wiki_saved_title("  Память кода — доступ для Codex и Pi\r\nи проверка записи  "),
            title
        );
    }

    #[test]
    fn editor_starts_without_line_numbers_or_open_properties() {
        let state = super::State::default();
        assert!(!state.line_numbers);
        assert!(!state.expanded);
        assert!(!state.tasks_open);
    }
    #[test]
    fn nested_pages_do_not_allow_cycles() {
        let w = sample();
        assert_eq!(
            candidates(&w, &w.current),
            vec![
                ("".into(), "Без родителя".into()),
                ("d".into(), "Сводка".into())
            ]
        );
    }
    #[test]
    fn wiki_links_are_unique_and_local() {
        let mut w = sample();
        assert_eq!(
            linked("См. [[Сводка]] и [[Нет]]", &w),
            "См. [Сводка](https://wiki.invalid/d) и [[Нет]]"
        );
        w.pages[4].project.clear();
        assert_eq!(linked("[[Сводка]]", &w), "[[Сводка]]");
    }
    #[test]
    fn markdown_tracks_logical_lines_and_cyrillic_offsets() {
        let body = "## План

Текст **жирный** и [[Сводка]]
- [x] Согласовано";
        let a = super::markdown_styles(body, 0..0, false);
        let b = super::markdown_styles(body, 20..20, false);
        assert!(a[0].style.color.unwrap().a > 0.);
        assert_eq!(b[0].style.color.unwrap().a, 0.);
        assert!(
            b.iter()
                .any(|span| &body[span.range.clone()] == "жирный"
                    && span.style.font_weight.is_some())
        );
        assert!(
            b.iter()
                .any(|span| &body[span.range.clone()] == "Сводка" && span.style.color.is_some())
        );
        assert!(
            b.iter()
                .any(|span| &body[span.range.clone()] == "Согласовано"
                    && span.style.strikethrough.is_some())
        );
        assert_eq!(
            a.iter().map(|s| &s.range).collect::<Vec<_>>(),
            b.iter().map(|s| &s.range).collect::<Vec<_>>()
        );
    }
    #[test]
    fn markers_follow_selection() {
        let text = "До **пятницы** сверить [[Встреча]] и `релиз`.";
        let pos = text.find("пятницы").unwrap() + 2;
        let spans = super::markdown_styles(text, pos..pos, false);
        let alpha = |s: &str| {
            spans
                .iter()
                .find(|x| &text[x.range.clone()] == s)
                .unwrap()
                .style
                .color
                .unwrap()
                .a
        };
        assert!(alpha("**") > 0.);
        assert_eq!(alpha("[["), 0.);
        let link = spans
            .iter()
            .find(|x| &text[x.range.clone()] == "[[")
            .unwrap();
        assert_eq!(link.style.font_weight, Some(super::FontWeight::THIN));
        assert!(
            super::markdown_styles(text, pos..pos, true)
                .iter()
                .all(|d| d.style.font_weight != Some(super::FontWeight::THIN))
        );
        assert_eq!(alpha("`"), 0.);
    }
    #[test]
    fn section_skips_code() {
        let s = "---\ntags: []\n---\n```\n## План\n```\n## План\n";
        assert_eq!(super::heading_offset(s, "План"), s.rfind("## План"));
    }
    #[test]
    fn read_tasks_ignore_code_and_follow_utf8_offsets() {
        let body = "Пример\n~~~\n- [ ] код\n~~~\n- План\n  * [X] шаг\n+ [ ] итог";
        assert_eq!(
            super::task_marks(body),
            vec![
                (body.find("X]").unwrap(), true),
                (body.rfind(" ]").unwrap(), false)
            ]
        );
    }
    #[test]
    fn checklist_markers() {
        assert_eq!(check("- [x] Проверить"), Some(true));
        assert_eq!(check("- [ ] Проверить"), Some(false));
        assert_eq!(check("Текст"), None);
    }
}

// Декорации используют байтовые границы исходного текста. Перемещение курсора
// не меняет ни Markdown, ни стек отмены.
fn markdown_styles(
    body: &str,
    selected: std::ops::Range<usize>,
    source: bool,
) -> Vec<TextDecoration> {
    let mut spans = Vec::new();
    let mut offset = 0;
    let mut fenced = false;
    let front = properties::end(body);
    for raw in body.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        let base = offset;
        offset += raw.len();
        if base < front {
            continue;
        }
        let visible =
            |a: usize, b: usize| source || selected.start <= base + b && selected.end >= base + a;
        // GPUI учитывает вес шрифта при переносе и построении карты каретки.
        let marker_for = |a, b| HighlightStyle {
            font_weight: (!visible(a, b)).then_some(FontWeight::THIN),
            color: Some(if visible(a, b) {
                c(pal::FAINT)
            } else {
                hsla(0., 0., 0., 0.)
            }),
            ..Default::default()
        };
        let marker = marker_for(0, line.len());
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let accent = HighlightStyle {
            color: Some(c(pal::ACCENT)),
            ..Default::default()
        };
        let mut paint = |a, b, style| {
            if a < b {
                spans.push(TextDecoration::new(base + a..base + b, style))
            }
        };
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            let indent = line.len() - line.trim_start().len();
            paint(indent, indent + 3, marker);
            continue;
        }
        if fenced {
            paint(0, line.len(), accent);
            continue;
        }
        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            paint(0, hashes + 1, marker);
            paint(hashes + 1, line.len(), bold);
        } else if line.starts_with("> ") {
            paint(
                0,
                line.len(),
                HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    color: Some(c(pal::MUTED)),
                    ..Default::default()
                },
            );
        } else if let Some(done) = check(line) {
            paint(0, 5, accent);
            if done {
                paint(
                    6,
                    line.len(),
                    HighlightStyle {
                        color: Some(c(pal::MUTED)),
                        strikethrough: Some(Default::default()),
                        ..Default::default()
                    },
                )
            }
        }
        let mut protected = Vec::new();
        for (start, end, style) in [
            ("`", "`", accent),
            (
                "~~",
                "~~",
                HighlightStyle {
                    strikethrough: Some(Default::default()),
                    ..Default::default()
                },
            ),
            (
                "==",
                "==",
                HighlightStyle {
                    background_color: Some(hsla(0.13, 0.9, 0.55, 0.28)),
                    ..Default::default()
                },
            ),
            ("**", "**", bold),
            ("[[", "]]", accent),
            (
                "*",
                "*",
                HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
            ),
        ] {
            let mut cursor = 0;
            while let Some(i) = line[cursor..].find(start) {
                let a = cursor + i;
                let b = a + start.len();
                if protected
                    .iter()
                    .any(|r: &std::ops::Range<usize>| r.contains(&a))
                    || start == "*" && (line[b..].starts_with('*') || line[..a].ends_with('*'))
                {
                    cursor = b;
                    continue;
                }
                let Some(j) = line[b..].find(end) else { break };
                let stop = b + j;
                cursor = stop + end.len();
                if j == 0 || line[..a].ends_with('\\') {
                    continue;
                }
                if start == "`" {
                    protected.push(a..cursor)
                }
                let inline = marker_for(a, cursor);
                paint(a, b, inline);
                paint(b, stop, style);
                paint(stop, cursor, inline);
            }
        }
    }
    spans
}

impl Desk {
    pub(super) fn project_color(
        &self,
        f: &dsl::Field,
        key: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.values.get(&key).unwrap_or(&f.value);
        let mut panel = v_flex().gap(px(4.));
        let mut row = h_flex().gap(px(3.)).flex_wrap();
        let expanded = self.more.contains("new-project/palette");
        for (i, color) in f.options.iter().enumerate() {
            if !expanded && i >= 7 && selected != color {
                continue;
            }
            if expanded && (i == 7 || (i > 7 && (i - 7) % 12 == 0)) {
                panel = panel.child(row);
                row = h_flex().gap(px(3.)).flex_wrap();
            }
            let title = f.option_labels.get(i).unwrap_or(color);
            let mut item = Button::new(eid(format!("project-color-{i}")))
                .ghost()
                .small()
                .tooltip(s(title))
                .accessibility_label(s(title))
                .rounded_full()
                .when(selected == color, |b| {
                    b.border_2().border_color(c(pal::TEXT))
                });
            if let Some(rgb) = planner::color_sample(color) {
                item = item
                    .size(px(27.))
                    .p(px(3.))
                    .child(div().size(px(19.)).rounded_full().bg(gpui_kit::rgb(rgb)));
            } else {
                item = item.label("Без цвета")
            }
            let (k, value) = (key.clone(), color.clone());
            row = row.child(item.on_click(cx.listener(move |this, _, _, cx| {
                this.more.remove("new-project/palette");
                this.values.insert(k.clone(), value.clone());
                cx.notify()
            })));
        }
        if f.options.len() > 7 {
            row = row.child(
                Button::new("expand-palette")
                    .ghost()
                    .small()
                    .label(if expanded {
                        "Свернуть"
                    } else {
                        "Ещё цвета"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.more.remove("new-project/palette") {
                            this.more.insert("new-project/palette".into());
                        }
                        cx.notify()
                    })),
            );
        }
        panel.child(row).into_any_element()
    }
}

#[cfg(test)]
mod gallery_navigation {
    use super::{State, diagrams::Kind};
    #[test]
    fn only_keep_selected_editor_for_the_requested_page() {
        let mut state = State::default();
        state.new_canvas = Some(Kind::Swagger);
        assert_eq!(
            state
                .take_destination("tasks:personal~wiki:new@A")
                .new_canvas,
            Some(Kind::Swagger)
        );
        state.code_target = Some(("page".into(), 3, 22));
        assert_eq!(
            state
                .take_destination("tasks:personal~wiki:edit:page")
                .code_target,
            Some(("page".into(), 3, 22))
        );
        state.code_target = Some(("page".into(), 3, 22));
        assert!(
            state
                .take_destination("tasks:personal~wiki:edit:other")
                .code_target
                .is_none()
        );
    }
}
