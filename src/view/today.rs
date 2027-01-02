//! Один выбранный день. Сроки остаются датами, интервалы приходят из календаря.
use super::*;
use gpui_kit::component::input::InputEvent;
mod timeline;
mod transfer;

pub(super) const MENU: f32 = 242.;
const TODAY: &str = "tasks:personal~today";
const TASKS: &str = "tasks:personal";
const WIKI: &str = "tasks:personal~wiki";
const ADD: &str = "tasks:personal~project";
#[derive(Default)]
pub(super) struct State {
    search: Option<Entity<InputState>>,
    done: bool,
    alpha: bool,
    hidden: Option<usize>,
    dismissed: String,
    popup: Option<transfer::Popup>,
}

fn signal_time(label: &str) -> String {
    let Some(clock) = label.get(..8) else {
        return label.to_owned();
    };
    if clock.is_ascii() && clock.as_bytes()[2] == b':' && clock.ends_with(":00") {
        return format!("{}{}", &clock[..5], &label[8..]);
    }
    label.to_owned()
}
fn dot(color: &str) -> Div {
    div()
        .size(px(8.))
        .flex_none()
        .rounded_full()
        .bg(rgb(planner::color_sample(color).unwrap_or(pal::FAINT)))
}
fn icon(path: &'static str, size: f32) -> Icon {
    Icon::default().path(path).size(px(size)).flex_none()
}
fn sheet(light: u32, dark: u32) -> Hsla {
    if appearance::color(pal::CARD) == pal::CARD {
        c(light)
    } else {
        c(dark)
    }
}
fn link(id: impl Into<String>, a: &dsl::Action, cx: &mut Context<Desk>) -> Stateful<Div> {
    let act = a.clone();
    div()
        .id(eid(id))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .role(if a.action == "$goto" { accesskit::Role::Link } else { accesskit::Role::Button })
        .when(!a.label.is_empty(), |d| d.aria_label(s(&a.label)))
        .focus_visible(|d| d.bg(c(pal::ACCENT_BG)).underline())
        .on_click(cx.listener(move |desk, _, win, cx| {
            if !desk.busy {
                desk.run(act.clone(), HashMap::new(), false, win, cx)
            }
        }))
}
fn menu_link(id: impl Into<String>, target: &str, cx: &mut Context<Desk>) -> Stateful<Div> {
    let target = target.to_owned();
    div()
        .id(eid(id))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .role(accesskit::Role::Link)
        .focus_visible(|d| d.bg(c(pal::ACCENT_BG)).underline())
        .on_click(cx.listener(move |desk, _, _, cx| {
            if !desk.busy {
                if target == TODAY {
                    desk.today.hidden = None;
                }
                desk.navigate(target.clone(), cx)
            }
        }))
}
pub(super) fn project_rows(doc: &dsl::Document) -> impl Iterator<Item = &dsl::PanelItem> {
    doc.panel.iter().filter(|p| {
        p.id.starts_with(TASKS)
            && p.id.contains('@')
            && (p.group == "Проекты" || p.id.starts_with("tasks:personal@"))
    })
}
fn is_today(doc: &dsl::Document) -> bool {
    doc.components
        .first()
        .is_some_and(|c| c.style == "today-week")
}
fn current_section(doc: &dsl::Document) -> &'static str {
    if doc.active_panel == "memory" {
        return "memory";
    }
    if is_today(doc) {
        return TODAY;
    }
    if doc.screen.starts_with(wiki::GALLERY){return wiki::GALLERY;}
    if doc.wiki.is_some() || doc.screen.starts_with(WIKI) {
        return WIKI;
    }
    if doc.screen.starts_with("tasks:personal~hub:summary") || doc.screen.starts_with("tasks:personal~manage") {
        return "project";
    }
    if doc.screen.starts_with("tasks:personal~hub:calendar") {
        return "work";
    }
    if doc.screen.starts_with("tasks:personal~hub:shared") {
        return "overview";
    }
    TASKS
}
fn active_project(doc: &dsl::Document, p: &dsl::PanelItem) -> bool {
    if doc.active_panel == "memory" {
        return false;
    }
    let selected = doc
        .active_panel
        .rsplit_once('@')
        .or_else(|| doc.screen.rsplit_once('@'))
        .map(|(_, id)| id)
        .or_else(|| {
            doc.wiki.as_ref().map(|w| {
                if w.current.id.is_empty() {
                    w.project.as_str()
                } else {
                    w.current.project.as_str()
                }
            })
        });
    match selected {
        Some("") => p.id == if current_section(doc) == wiki::GALLERY { wiki::GALLERY } else { WIKI },
        Some(id) => p.id.rsplit_once('@').is_some_and(|(_, other)| id == other),
        None => false,
    }
}
fn matching_links<'a>(
    rows: &'a [dsl::Component],
    q: &str,
    matches: &mut Vec<(&'a str, &'a dsl::Action)>,
) {
    for row in rows {
        if matches.len() >= 12 {
            return;
        }
        let label = if row.subtitle.is_empty() {
            &row.title
        } else {
            &row.subtitle
        };
        if !label.is_empty()
            && (label.to_lowercase().contains(q) || row.caption.to_lowercase().contains(q))
            && let Some(a) = row
                .actions
                .iter()
                .find(|a| a.action == "$goto" && a.target.starts_with(TASKS))
            && !matches.iter().any(|(_, other)| other.target == a.target)
        {
            matches.push((label, a))
        }
        matching_links(&row.children, q, matches);
    }
}
impl Desk {
    pub(super) fn init_today(
        &mut self,
        doc: &dsl::Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !is_today(doc) {
            self.today.popup = None;
            if !doc.screen.starts_with(TASKS) && doc.active_panel != "memory" {
                self.today.search = None;
            }
            return;
        }
        self.init_workspace_navigation(window, cx)
    }
    pub(super) fn init_workspace_navigation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.today.search.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск по разделу"));
            cx.subscribe(&input, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
            self.today.search = Some(input);
        }
    }
    pub(super) fn workspace_navigation(
        &self,
        doc: &dsl::Document,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let short = self.short_nav;
        let wiki = doc.wiki.is_some();
        let q = self
            .today
            .search
            .as_ref()
            .filter(|_| !wiki && doc.active_panel != "memory")
            .map(|s| s.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let section_id = if self.openspec.open {openspec::ALL} else if self.code.open {"code"} else {current_section(doc)};
        let today = section_id == TODAY;
        let count = doc
            .components
            .iter()
            .find(|row| row.style == "today-open")
            .map(|row| row.children.len())
            .or_else(|| {
                doc.panel
                    .iter()
                    .find(|p| p.id == TODAY)
                    .and_then(|p| p.meta.parse().ok())
            });

        let mut menu = v_flex()
            .flex_none()
            .w(px(MENU))
            .h_full()
            .border_r_1()
            .border_color(c(pal::BORDER))
            .bg(sheet(0xF7F6F2, pal::MENU))
            .px(px(13.))
            .py(px(if short { 7. } else { 17. }))
            .gap(px(if short { 1. } else { 4. }))
            .id("today-panel")
            .child(
                h_flex()
                    .flex_none()
                    .px(px(8.))
                    .mb(px(if short { 4. } else { 14. }))
                    .child(
                        text("Задачи и Вики", 17., pal::TEXT)
                            .font_family("Sema Wiki")
                            .font_weight(FontWeight::BOLD)
                            .flex_1(),
                    )
                    .child(
                        Button::new("day-sidebar")
                            .ghost()
                            .small()
                            .icon(icon("icons/menu.svg", 16.))
                            .tooltip("Скрыть панель")
                            .accessibility_label("Скрыть панель")
                            .on_click(cx.listener(|d, _, _, cx| d.set_sidebar_visible(false, cx))),
                    ),
            )
            .child({
                let tools = div().px(px(6.)).mb(px(if short { 4. } else { 12. })).h(px(34.)).flex_none().w_full();
                if section_id==wiki::GALLERY{
                    tools.when_some(self.wiki.gallery_search.as_ref(),|d,input|d.child(Input::new(input)))
                }else if let Some(w) = &doc.wiki {
                    tools.child(self.wiki_tree_tools(w, cx))
                } else if section_id == "memory" {
                    let target = self.wiki_return.clone().unwrap_or_else(|| WIKI.into());
                    let label = if target.starts_with(TODAY) {
                        "К сводке дня"
                    } else if target.contains('@') {
                        "К проекту"
                    } else if target.starts_with(WIKI) {
                        "Назад в Вики"
                    } else {
                        "К задачам"
                    };
                    tools.child(
                        menu_link("memory-back", &target, cx)
                            .flex()
                            .h_full()
                            .items_center()
                            .gap(px(7.))
                            .child(icon("icons/chevron-left.svg", 15.))
                            .child(text(label, 14., pal::ACCENT)),
                    )
                } else {
                    tools.when_some(self.today.search.as_ref(), |d, input| {
                        d.child(Input::new(input))
                    })
                }
            });
        let nav = |path,
                   label: &str,
                   target: &str,
                   active: bool,
                   count: Option<usize>,
                   cx: &mut Context<Self>| {
            let ink = if active { pal::ACCENT } else { pal::TEXT };
            menu_link(format!("day-nav-{target}"), target, cx)
                .aria_label(s(label))
                .flex()
                .items_center()
                .gap(px(14.))
                .flex_none()
                .rounded(px(8.))
                .px(px(12.))
                .h(px(if short { 29. } else { 36. }))
                .text_color(c(ink))
                .when(active, |d| d.bg(c(pal::ACCENT_BG)))
                .hover(|d| d.bg(c(pal::SUBTLE)))
                .child(icon(path, 16.))
                .child(
                    text(label, 15., ink)
                        .flex_1()
                        .truncate()
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD)),
                )
                .when_some(count, |d, n| d.child(text(&n.to_string(), 14., ink)))
        };
        let scoped = !(self.code.open && self.code.all_projects || self.openspec.open && self.openspec.all_projects)
            && project_rows(doc).any(|p|active_project(doc,p));
        menu = menu
            .child(text("Все проекты", 13., pal::MUTED).font_weight(FontWeight::SEMIBOLD).px(px(10.)).flex_none())
            .child(nav(
                "icons/sun-moon.svg",
                "Сегодня",
                TODAY,
                today,
                count,
                cx,
            ))
            .child(nav(
                "icons/list-checks.svg",
                "Все задачи",
                TASKS,
                !scoped && section_id == TASKS,
                None,
                cx,
            ))
            .child(nav(
                "icons/book-open.svg",
                "Вики",
                WIKI,
                !scoped && section_id == WIKI,
                None,
                cx,
            ))
            .child(div().id("wiki-open-code").focusable().tab_stop(true)
                .role(accesskit::Role::Link).aria_label("Код").focus_visible(|d| d.underline())
                .flex().items_center().gap(px(14.)).flex_none()
                .rounded(px(8.)).px(px(12.)).h(px(if short {29.} else {36.})).cursor_pointer()
                .when(self.code.open && self.code.all_projects,|d|d.bg(c(pal::ACCENT_BG)))
                .hover(|d|d.bg(c(pal::SUBTLE))).child(icon("icons/git-branch.svg",16.))
                .child(text("Код",15.,if self.code.open && self.code.all_projects {pal::ACCENT}else{pal::TEXT}))
                .on_click(cx.listener(|this,_,win,cx|{
                    if !this.busy && !(this.code.open && this.code.all_projects) {
                        let path=this.code.all_paths().into_iter().next();
                        this.open_project_code(path,true,win,cx)
                    }
                })))
            .child(nav(
                "icons/list-checks.svg", "Замысел", openspec::ALL,
                self.openspec.open && self.openspec.all_projects, None, cx,
            ))
            .child(nav("icons/blocks.svg","Схемы",wiki::GALLERY,!scoped && section_id==wiki::GALLERY,None,cx))
            .child(nav(
                "icons/brain.svg",
                "Память",
                "memory",
                section_id == "memory",
                None,
                cx,
            ));
        let section = |name: &str| {
            text(name, 13., pal::MUTED)
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .px(px(10.))
                .mt(px(if short { 6. } else { 15. }))
                .mb(px(if short { 3. } else { 8. }))
        };
        // Поиск, основные переходы и Ассистент закреплены даже в коротком окне.
        let mut middle = v_flex().id("workspace-links").w_full().flex_1().min_h_0()
            .gap(px(if short { 1. } else { 4. })).overflow_y_scroll();
        let mut list = v_flex().flex_none().w_full().gap(px(if short { 1. } else { 4. }));
        list = list.child(
            h_flex()
                .items_center()
                .justify_between()
                .child(section(&format!("Мои проекты · {}", project_rows(doc).count())))
                .child(
                    menu_link("day-create-project", ADD, cx)
                        .aria_label("Создать проект")
                        .tooltip(|win,cx| gpui_kit::component::tooltip::Tooltip::new("Создать проект").build(win,cx))
                        .mt(px(if short { 4. } else { 16. }))
                        .p(px(if short { 5. } else { 9. }))
                        .child(icon("icons/plus.svg", 15.)),
                ),
        );
        for (i, p) in project_rows(doc).enumerate() {
            if !p.title.to_lowercase().contains(&q) {
                continue;
            }
            let selected = !(self.code.open && self.code.all_projects || self.openspec.open && self.openspec.all_projects) && active_project(doc, p);
            let full_title = p.title.clone();
            list = list.child(
                menu_link(format!("day-project-{i}"), &p.id, cx)
                    .aria_label(s(&p.title))
                    .tooltip(move |win,cx| gpui_kit::component::tooltip::Tooltip::new(full_title.clone()).build(win,cx))
                    .when(selected, |d| d.bg(c(pal::ACCENT_BG)))
                    .flex()
                    .h(px(if short { 29. } else { 35. }))
                    .flex_none()
                    .items_center()
                    .px(px(12.))
                    .gap(px(14.))
                    .rounded(px(8.))
                    .hover(|d| d.bg(c(pal::SUBTLE)))
                    .child(
                        div()
                            .text_color(rgb(planner::color_sample(&p.meta).unwrap_or(pal::FAINT)))
                            .child(icon("icons/folder.svg", 16.)),
                    )
                    .child(
                        text(
                            &p.title,
                            15.,
                            if selected { pal::ACCENT } else { pal::TEXT },
                        )
                        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .truncate()
                        .flex_1()
                        .min_w_0(),
                    ),
            );
        }
        if !today && !q.is_empty() {
            let mut results = vec![];
            matching_links(&doc.components, &q, &mut results);
            if !results.is_empty() {
                list = list.child(section("На этом экране"));
                for (i, (label, a)) in results.into_iter().enumerate() {
                    list = list.child(
                        link(format!("workspace-result-{i}"), a, cx)
                            .aria_label(s(label))
                            .px(px(11.))
                            .py(px(8.))
                            .flex_none()
                            .rounded(px(8.))
                            .hover(|d| d.bg(c(pal::SUBTLE)))
                            .child(text(label, 14., pal::TEXT).truncate()),
                    );
                }
            } else if !project_rows(doc).any(|p| p.title.to_lowercase().contains(&q)) {
                list = list.child(text("Совпадений нет", 14., pal::MUTED).p(px(10.)));
            }
        }
        middle = middle.child(list);
        if let Some(w) = &doc.wiki && section_id!=wiki::GALLERY && !self.code.open && !self.openspec.open {
            middle = middle.child(self.wiki_tree(doc, w, cx));
        }
        menu.child(middle)
            .child(
                div()
                    .flex_none()
                    .mx(px(10.))
                    .my(px(if short { 4. } else { 11. }))
                    .h(px(1.))
                    .bg(c(pal::BORDER)),
            )
            .child(nav(
                "icons/messages-square.svg",
                "Ассистент",
                "ask",
                false,
                None,
                cx,
            ))
            .into_any_element()
    }
    fn today_tasks(&self, doc: &dsl::Document, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let week = &doc.components[0];
        let mut header = h_flex().w_full().gap(px(8.)).child(
            text(&doc.heading, 33., pal::TEXT)
                .font_family("Sema Wiki")
                .font_weight(FontWeight::BOLD)
                .flex_1()
                .min_w_0(),
        );
        let mut body = v_flex().w_full().min_w_0();
        if let Some(add) = doc.toolbar_actions.first() {
            header = header.child(
                link("day-add", add, cx)
                    .bg(c(pal::ACCENT))
                    .rounded(px(9.))
                    .px(px(15.))
                    .py(px(8.))
                    .hover(|d| d.opacity(0.9))
                    .child(text("＋  Задача", 15., pal::CARD).font_weight(FontWeight::SEMIBOLD)),
            );
            let mut quick = h_flex()
                .w_full()
                .rounded(px(10.))
                .bg(sheet(0xF5F7FB, pal::SURFACE))
                .border_1()
                .border_color(c(pal::BORDER))
                .px(px(12.))
                .py(px(8.))
                .gap(px(6.))
                .child(
                    link("day-quick-add", add, cx)
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(8.))
                        .child(text("⊕", 20., pal::ACCENT))
                        .child(text("Добавить задачу", 14., pal::MUTED).truncate())
                        .hover(|d| d.underline()),
                );
            if let Some(plan) = week.menu.get(3) {
                quick = quick.child(text("или", 14., pal::MUTED)).child(
                    link("day-quick-plan", plan, cx)
                        .flex_1()
                        .min_w_0()
                        .child(text("запланировать время", 14., pal::MUTED).truncate())
                        .hover(|d| d.underline()),
                );
            }
            let mut subtitle = week.title.clone();
            if let Some(ch) = subtitle.chars().next() {
                subtitle.replace_range(..ch.len_utf8(), &ch.to_uppercase().to_string())
            }
            body = body
                .child(header)
                .child(text(&subtitle, 16., pal::MUTED).mt(px(1.)).mb(px(17.)))
                .child(if self.capture.is_some(){self.capture_view(cx)}else{quick.into_any_element()});
        }
        let mut matches = 0;
        for (i, section) in doc.components[1..3].iter().enumerate() {
            let done = i == 1;
            let mut tasks: Vec<_> = section
                .children
                .iter()
                .filter(|t| {
                    t.title.to_lowercase().contains(q)
                        || t.caption.to_lowercase().contains(q)
                        || t.actions
                            .iter()
                            .skip(2)
                            .any(|a| a.label.to_lowercase().contains(q))
                })
                .collect();
            matches += tasks.len();
            if self.today.alpha {
                tasks.sort_by_key(|t| t.title.to_lowercase())
            } else {
                tasks.sort_by_key(|t| (t.meta.is_empty(), t.meta.clone()))
            }
            if done {
                if tasks.is_empty() {
                    continue;
                }
                let expanded = self.today.done || !q.is_empty();
                body = body.child(
                    h_flex()
                        .id("day-done")
                        .cursor_pointer()
                        .py(px(12.))
                        .gap(px(10.))
                        .child(icon(
                            if expanded {
                                "icons/chevron-down.svg"
                            } else {
                                "icons/chevron-right.svg"
                            },
                            14.,
                        ))
                        .child(
                            text(&section.title, 15., pal::MUTED).font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(text(&tasks.len().to_string(), 14., pal::MUTED))
                        .on_click(cx.listener(|d, _, _, cx| {
                            d.today.done = !d.today.done;
                            cx.notify()
                        })),
                );
                if !expanded {
                    continue;
                }
            } else {
                body = body.child(
                    h_flex()
                        .w_full()
                        .mt(px(17.))
                        .mb(px(8.))
                        .gap(px(12.))
                        .child(
                            text("Задачи", 20., pal::TEXT)
                                .font_family("Sema Wiki")
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(text(&tasks.len().to_string(), 16., pal::MUTED).flex_1())
                        .child(
                            Button::new("day-sort")
                                .ghost()
                                .small()
                                .label(if self.today.alpha {
                                    "↕   По названию"
                                } else {
                                    "↕   По сроку"
                                })
                                .on_click(cx.listener(|d, _, _, cx| {
                                    d.today.alpha = !d.today.alpha;
                                    cx.notify()
                                })),
                        ),
                );
                if tasks.is_empty() && q.is_empty() {
                    body = body.child(
                        text("На этот день открытых задач нет.", 15., pal::MUTED).py(px(14.)),
                    )
                }
            }
            for (j, t) in tasks.into_iter().enumerate() {
                let [edit, toggle, links @ ..] = t.actions.as_slice() else {
                    continue;
                };
                let check = link(format!("day-check-{i}-{j}"), toggle, cx)
                    .aria_label(s(&format!("{} · {}", if done { "Вернуть в работу" } else { "Завершить задачу" }, t.title)))
                    .mt(px(3.))
                    .flex_none()
                    .size(px(18.))
                    .rounded_full()
                    .border_1()
                    .border_color(c(if done { pal::ACCENT } else { pal::FAINT }))
                    .hover(|d| d.bg(c(pal::ACCENT_BG)))
                    .when(done, |d| d.child(text("✓", 12., pal::ACCENT).text_center()));
                let title = link(format!("day-task-{i}-{j}"), edit, cx)
                    .aria_label(s(&t.title))
                    .flex_1()
                    .min_w_0()
                    .child(
                        text(&t.title, 16., if done { pal::MUTED } else { pal::TEXT })
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .hover(|d| d.underline());
                let mut props = h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(px(7.))
                    .child(dot(&t.tint))
                    .child(text(&t.caption, 13., pal::MUTED));
                for (k, a) in links.iter().enumerate() {
                    props = props.child(
                        link(format!("day-note-{i}-{j}-{k}"), a, cx)
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .ml(px(10.))
                            .min_w_0()
                            .max_w_full()
                            .text_color(c(pal::MUTED))
                            .child(icon("icons/files.svg", 13.))
                            .child(text(&a.label, 13., pal::MUTED).truncate())
                            .hover(|d| d.underline()),
                    );
                }
                body = body.child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap(px(14.))
                        .border_b_1()
                        .border_color(c(pal::BORDER))
                        .py(px(9.))
                        .child(check)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(4.))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap(px(8.))
                                        .items_start()
                                        .child(title)
                                        .when(!t.meta.is_empty(), |d| {
                                            d.child(text(&signal_time(&t.meta), 14., pal::MUTED))
                                        }),
                                )
                                .child(props),
                        ),
                );
            }
        }
        if matches == 0 && !q.is_empty() {
            body = body.child(text("Нет подходящих задач.", 15., pal::MUTED))
        }
        if self.today.hidden.is_none() && q.is_empty() {
            body = body.when_some(self.day_hint(&doc.components[3], cx), |d, h| d.child(h))
        }
        body.into_any_element()
    }
    pub(super) fn today_view(
        &self,
        doc: &dsl::Document,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let visibility = rail::workspace_visibility(self.sidebar_visible, width);
        let show = visibility.unwrap_or(false);
        let split = width - px(rail::RAIL + if show { MENU } else { 0. }) >= px(780.);
        let mut row = h_flex()
            .relative()
            .size_full()
            .bg(c(pal::CARD))
            .child(self.rail(doc, visibility, false, cx));
        let q = self
            .today
            .search
            .as_ref()
            .filter(|_| show)
            .map(|s| s.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        if show {
            row = row.child(self.workspace_navigation(doc, cx))
        }
        let week = &doc.components[0];
        let tasks = self.today_tasks(doc, &q, cx);
        let schedule = self.today_schedule(week, &doc.components[3], &q, cx);
        let mut crumb = h_flex()
            .flex_none()
            .w_full()
            .h(px(51.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .px(px(17.))
            .gap(px(10.))
            .text_color(c(pal::MUTED));
        for (i, a) in week.menu.iter().take(2).enumerate() {
            crumb = crumb.child(link(format!("day-arrow-{i}"), a, cx).p(px(4.)).child(icon(
                if i == 0 {
                    "icons/chevron-left.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                16.,
            )))
        }
        crumb = crumb
            .child(menu_link("day-home", TASKS, cx).ml(px(10.)).child(text(
                "Моё пространство",
                14.,
                pal::MUTED,
            )))
            .child(text("/", 14., pal::FAINT))
            .child(text(&doc.heading, 14., pal::MUTED))
            .child(div().flex_1());
        if let Some(a) = week.menu.get(2) {
            crumb = crumb.child(link("day-full-cal", a, cx).child(icon("icons/calendar.svg", 17.)))
        }
        let mut main = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(crumb)
            .children(self.bars(cx));
        let left = div()
            .w_full()
            .flex_none()
            .px(px(if split { 32. } else { 18. }))
            .py(px(21.))
            .child(tasks);
        let right = div()
            .w_full()
            .flex_none()
            .px(px(if split { 26. } else { 18. }))
            .py(px(20.))
            .bg(sheet(0xF8F9FB, pal::BG))
            .child(schedule);
        main = if split {
            main.child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id(eid(format!("day-list-{}", week.id)))
                            .w(relative(0.505))
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .child(left),
                    )
                    .child(
                        v_flex()
                            .id(eid(format!("day-schedule-{}", week.id)))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .border_l_1()
                            .border_color(c(pal::BORDER))
                            .bg(sheet(0xF8F9FB, pal::BG))
                            .overflow_y_scroll()
                            .child(right),
                    ),
            )
        } else {
            main.child(
                v_flex()
                    .id(eid(format!("day-combined-{}-{:?}", week.id, self.today.hidden)))
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(left)
                    .child(right),
            )
        };
        row.child(main)
            .when_some(self.today.popup.as_ref(), |d, p| {
                d.child(self.transfer_overlay(doc, p, cx))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TASKS, TODAY, WIKI, active_project, current_section, dsl, matching_links, project_rows,
    };
    #[test]
    fn project_route_keeps_current_filters_and_mode() {
        for base in [
            "tasks:personal",
            "tasks:personal~working",
            "tasks:personal~hub:board:filter",
            "tasks:personal~hub:calendar:month",
            "tasks:personal~hub:list:search",
        ] {
            let target = format!("{base}@ABC");
            let doc = dsl::Document {
                screen: target.clone(),
                active_panel: target.clone(),
                panel: vec![
                    dsl::PanelItem {
                        id: target.clone(),
                        group: "Проекты".into(),
                        ..Default::default()
                    },
                    dsl::PanelItem {
                        id: "tasks:personal~project".into(),
                        group: "Проекты".into(),
                        ..Default::default()
                    },
                    dsl::PanelItem {
                        id: "tasks:personal@OTHER".into(),
                        group: "Проекты".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            };
            let rows: Vec<_> = project_rows(&doc).collect();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].id, target);
            assert!(active_project(&doc, rows[0]));
            assert!(!active_project(&doc, rows[1]));
            assert_eq!(
                current_section(&doc),
                if base.contains("calendar") {
                    "work"
                } else {
                    TASKS
                }
            );
        }
        let mut doc = dsl::Document {
            screen: WIKI.into(),
            ..Default::default()
        };
        assert_eq!(current_section(&doc), WIKI);
        doc.components.push(dsl::Component {
            style: "today-week".into(),
            ..Default::default()
        });
        assert_eq!(current_section(&doc), TODAY);
        doc.active_panel = "memory".into();
        assert_eq!(current_section(&doc), "memory");
    }

    #[test]
    fn all_diagrams_select_the_gallery_base_not_the_wiki_base() {
        let gallery=super::wiki::GALLERY;
        let doc=dsl::Document { screen:gallery.into(), wiki:Some(Default::default()), ..Default::default() };
        for (target,selected) in [(gallery,true),(WIKI,false)] {
            let item=dsl::PanelItem { id:target.into(), ..Default::default() };
            assert_eq!(active_project(&doc,&item),selected);
        }
    }

    #[test]
    fn wiki_page_and_memory_use_distinct_selection() {
        let mut doc = dsl::Document {
            screen: format!("{WIKI}:page:1"),
            wiki: Some(Default::default()),
            ..Default::default()
        };
        let base = dsl::PanelItem {
            id: WIKI.into(),
            ..Default::default()
        };
        let item = dsl::PanelItem {
            id: format!("{WIKI}@alpha"),
            ..Default::default()
        };
        assert!(active_project(&doc, &base));
        let w = doc.wiki.as_mut().unwrap();
        w.current.id = "1".into();
        w.current.project = "alpha".into();
        assert!(active_project(&doc, &item));
        assert!(!active_project(&doc, &base));
        doc.active_panel = "memory".into();
        assert!(!active_project(&doc, &item));
        assert_eq!(current_section(&doc), "memory");
    }

    #[test]
    fn search_offers_navigation_only_and_ignores_duplicate_actions() {
        let row = dsl::Component {
            subtitle: "Проверить сборку".into(),
            actions: vec![
                dsl::Action {
                    action: "personal_finish".into(),
                    target: "TASK~1".into(),
                    ..Default::default()
                },
                dsl::Action {
                    action: "$goto".into(),
                    target: "tasks:personal~edit:TASK".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let items = vec![dsl::Component {
            children: vec![row.clone(), row],
            ..Default::default()
        }];
        let mut hits = vec![];
        matching_links(&items, "проверить", &mut hits);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1.action, "$goto");
    }

    #[test]
    fn zero_seconds_only_are_compacted() {
        assert_eq!(super::signal_time("13:00:00"), "13:00");
        assert_eq!(super::signal_time("13:10:00 +2"), "13:10 +2");
        assert_eq!(super::signal_time("13:00:01"), "13:00:01");
    }
}
