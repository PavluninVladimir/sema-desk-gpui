//! Окно Sema Desk: рисует документ UI-DSL компонентами GPUI.
//!
//! Правила рисовальщика (макет 13 на странице «Макеты · Десктоп»):
//! приложение не знает предметной области; незнакомый блок не роняет экран,
//! а показывается строкой «пока виден только в браузере»; свои действия —
//! только со знаком `$`, всё остальное делает Сёма через `/api/action`.

mod appearance;
#[cfg(any(test, target_os = "macos"))]
mod vault_presence;
mod project_library;
mod wiki;
mod mcp_control;
mod roles;
mod model_picker;
mod attachments;
mod chat;
mod files_search;
mod memory_graph;
mod code;
mod openspec;
pub(crate) mod local_waiting;
mod project_fields;
mod assistance;
mod calendar;
mod planner;
mod today;
mod task_list;
mod task_editor;
mod task_capture;
mod workspace_tabs;
mod local_secrets;
mod project_secret_editor;
mod profile_navigation;
mod pi_catalog;
mod work_board;
mod calendar_sidebar;
mod calendar_sync;
mod invitations;
mod annual;
mod quick_event;
mod event_fields;
mod mail_return;
mod history;
mod sender;
mod mail_menu;
mod folders;
mod rail;
mod alerts;
mod update_dialog;
pub use update_dialog::show_update_progress;
mod agenda;
mod letter;
#[cfg(target_os = "macos")]
mod html_letter;
mod signatures;
mod mail_parts;
mod reader;
mod selection;
mod mark_read;
mod dock;
mod workspace;
pub use workspace::{open_menu_waiting, Workspace, current_data, quit, select_space};
use crate::api::{ActionRequest, Client, Fetched};
use crate::dsl;
use crate::link::{Endpoint, Link};
use crate::server::Embedded;
use crate::spaces::Profile;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Светлая палитра Desk. Для тёмных тем цвета задаёт appearance.
mod pal {
    pub const BG: u32 = 0xFAFAFB;
    pub const READER: u32 = 0xFAFAFB;
    pub const CARD: u32 = 0xFFFFFF;
    pub const MENU: u32 = 0xF7F6F2;
    pub const SURFACE: u32 = 0xEFF1F5;
    pub const TEXT: u32 = 0x17181C;
    pub const MUTED: u32 = 0x585B64;
    pub const FAINT: u32 = 0x686B74;
    pub const BORDER: u32 = 0xE2E4E9;
    pub const SUBTLE: u32 = 0xEEF0F4;
    pub const OUTSIDE_HOURS: u32 = 0xF9F9F9;
    pub const HOUR_RULE: u32 = 0xF7F7F7;
    pub const SHADED_RULE: u32 = 0xEDEDED;
    pub const DAY_RULE: u32 = 0xE5E5E5;
    pub const ACCENT: u32 = 0x1F4FD8;
    pub const ACCENT_BG: u32 = 0xE8EDFC;
    pub const OK: u32 = 0x2A7449;
    pub const INFO: u32 = 0x2A5FCC;
    pub const WARN: u32 = 0x9C6100;
    pub const ALERT: u32 = 0xBE3320;
    pub const OK_BG: u32 = 0xE4F1E9;
    pub const INFO_BG: u32 = 0xE7EDFB;
    pub const WARN_BG: u32 = 0xFBF0DC;
    pub const ALERT_BG: u32 = 0xFBE7E3;
    pub const SHELF: u32 = 0xFFF9EE;
    pub const SHELF_LINE: u32 = 0xEBDCBF;
}

/// Кнопки, переключатели и поля библиотеки — в цветах Сёмы: основная
/// кнопка синяя, как в браузере, опасная — красная.
pub fn apply_theme(cx: &mut App) {
    Theme::update(cx, |t| {
        t.colors.primary = appearance::solid(pal::ACCENT);
        t.colors.primary_hover = rgb(0x1A45C0).into();
        t.colors.primary_active = rgb(0x163BA6).into();
        t.colors.primary_foreground = appearance::ink(pal::CARD);
        t.colors.danger = appearance::solid(pal::ALERT);
        t.colors.danger_hover = rgb(0xA52C1B).into();
        t.colors.danger_active = rgb(0x8E2617).into();
        t.colors.danger_foreground = appearance::ink(pal::CARD);
        t.colors.button_primary = appearance::solid(pal::ACCENT);
        t.colors.button_primary_hover = rgb(0x1A45C0).into();
        t.colors.button_primary_active = rgb(0x163BA6).into();
        t.colors.button_primary_foreground = appearance::ink(pal::CARD);
        t.colors.button_danger = appearance::solid(pal::ALERT);
        t.colors.button_danger_hover = rgb(0xA52C1B).into();
        t.colors.button_danger_active = rgb(0x8E2617).into();
        t.colors.button_danger_foreground = appearance::ink(pal::CARD);
        t.colors.caret = c(pal::ACCENT);
        t.colors.selection = c(pal::ACCENT_BG);
        t.colors.ring = appearance::solid(pal::ACCENT);
        t.colors.border = c(pal::BORDER);
        t.colors.input = c(pal::BORDER);
        t.colors.switch = c(0xCFCBC1);
        t.colors.background = c(pal::CARD);
        t.colors.foreground = c(pal::TEXT);
        t.colors.accent = c(pal::SURFACE);
        t.colors.accent_foreground = c(pal::TEXT);
    });
}

fn c(hex: u32) -> Hsla {
    rgb(appearance::color(hex)).into()
}

fn eid(s: impl Into<String>) -> ElementId {
    ElementId::Name(SharedString::from(s.into()))
}

fn s(v: &str) -> SharedString {
    SharedString::from(v.to_string())
}

/// Цвет уровня: ok | info | warn | alert. Старые строки несут цвет точки
/// словом или #RRGGBB — его тоже понимаем.
fn level_color(level: &str) -> Option<u32> {
    match level {
        "ok" | "green" | "#28C840" => Some(pal::OK),
        "info" | "blue" | "#007AFF" => Some(pal::INFO),
        "warn" | "orange" | "#FEBC2E" => Some(pal::WARN),
        "alert" | "red" | "#FF3B30" => Some(pal::ALERT),
        "gray" | "grey" => Some(pal::FAINT),
        _ => None,
    }
}

fn level_bg(level: &str) -> u32 {
    match level {
        "ok" | "green" => pal::OK_BG,
        "warn" | "orange" => pal::WARN_BG,
        "alert" | "red" => pal::ALERT_BG,
        "info" | "blue" | "purple" => pal::INFO_BG,
        _ => pal::SURFACE,
    }
}

/// Поле, которое вводится текстом (своя сущность InputState).
fn text_like(kind: &str) -> bool {
    matches!(kind, "text" | "secure" | "date" | "time" | "stepper" | "slider" | "number" | "")
}

enum Phase {
    Starting(String),
    Ready,
    Failed(String),
    MissingKey,
}

enum Pending {
    McpProjectPassword { root: std::path::PathBuf, scope: crate::api::LocalSecrets, title: String },
    Confirm { action: dsl::Action, params: HashMap<String, String> },
    Prompt { action: dsl::Action, params: HashMap<String, String>, input: Entity<InputState> },
}

fn confirmed_screen_change<'a>(
    response: &'a anyhow::Result<Fetched>,
    requested: &'a str,
    current: &str,
) -> Option<&'a str> {
    let Ok(Fetched::Changed(doc, _)) = response else { return None };
    let screen = if doc.screen.is_empty() { requested } else { &doc.screen };
    (screen != current).then_some(screen)
}

pub struct Desk {
    code: code::Code,
    openspec: openspec::OpenSpec,
    pending_waiting: Option<u16>,
    profile: Profile,
    visible: Rc<Cell<bool>>,
    recovery: Option<Entity<InputState>>,
    phase: Phase,
    server: Option<Arc<Mutex<Embedded>>>,
    client: Option<Client>,
    doc: Option<Arc<dsl::Document>>,
    mail_html: SharedString,
    assist: assistance::Assistance,
    schedule_state: calendar_sync::CalendarState,
    etag: Option<String>,
    request_generation: u64,
    memory_load_on_show: Option<String>,
    draft_notice: Option<String>,
    profile_drafts: Vec<String>,
    screen: String,
    filter: String,
    busy: bool,
    error: Option<String>,
    info: Option<String>,
    pending: Option<Pending>,
    /// Раскрытие разделов, выбранное человеком: id → раскрыт.
    sections: HashMap<String, bool>,
    /// Формы, у которых показаны редкие поля («Ещё N полей»).
    more: HashSet<String>,
    extras: Option<Vec<project_fields::Row>>,
    inputs: HashMap<String, Entity<InputState>>,
    areas: HashMap<String, Entity<TextareaState>>,
    letter: Option<letter::Letter>,
    signatures: Option<signatures::Book>,
    dock: dock::Dock,
    expanded_threads: HashSet<String>,
    dates: HashMap<String, Entity<gpui_kit::component::date_picker::DatePickerState>>,
    mail_search: Option<Entity<InputState>>,
    mail_query: String,
    wiki: wiki::State,
    wiki_return: Option<String>,
    wiki_query: String,
    wiki_search: Option<Entity<InputState>>,
    files_search: files_search::Search,
    history: history::History,
    sender: sender::State,
    mail_return: mail_return::MailReturn,
    mail_expanded: bool,
    replies: invitations::delivery::Outbox,
    invitation_tab: Option<bool>,
    proposed_invitation: Option<String>,
    calendar_menu: Option<Arc<dsl::Document>>,
    read_request: Option<String>,
    marking_read: HashSet<String>,
    sidebar_visible: bool,
    short_nav: bool,
    today: today::State,
    calendar_sidebar: calendar_sidebar::Sidebar,
    alerts: alerts::Alerts,
    agenda: agenda::Agenda,
    capture: Option<task_capture::Capture>,
    capture_draft: Option<task_capture::Draft>,
    quick_input: Option<Entity<InputState>>,
    quick_pending: Option<quick_event::Entry>,
    workspace_focus: FocusHandle,
    mail_filter: reader::Filter,
    hidden_calendars: HashSet<String>,
    full_agenda: bool,
    hours_scroll: ScrollHandle,
    closed_mailboxes: HashSet<String>,
    favorite_folders: folders::Favorites,
    attachments: Vec<attachments::Attachment>,
    values: HashMap<String, String>,
    composer: Option<Entity<InputState>>,
    server_version: String,
    phrase: Option<String>,
    phrase_shown: bool,
    /// Вышедший выпуск Sema Desk новее этой сборки.
    update: Option<crate::update::Release>,
    installation: Option<Entity<update_dialog::Installation>>,
    /// Выпуск, отложенный кнопкой «Позже»: до следующего не напоминать.
    update_later: Option<String>,
    /// Идёт проверка, начатая из меню.
    update_checking: bool,
    /// Этот запуск — после обновления без кнопки: сказать об этом в окне.
    updated_quietly: bool,
    /// Версия, которая не поднялась и которую сторож откатил: без кнопки
    /// её больше не ставим.
    update_failed: Option<String>,
    /// Опрос экрана и проверка выпусков запущены (один раз на окно).
    watching: bool,
    /// Связь со встроенным Сёмой в этом запуске — подпись внизу меню.
    link_label: String,
    local_secrets_panel: Option<local_secrets::Panel>,
    project_secret_display: project_secret_editor::Display,
    centre: Option<Entity<Desk>>,
    centre_open: bool,
    centre_requested: bool,
    centre_focus: FocusHandle,
    space_panel: bool,
    centre_search: Option<Entity<InputState>>,
    centre_term: String,
}

/// Окно Сёмы для действий из меню приложения: они приходят без окна.
struct DeskHandle(WeakEntity<Desk>);

impl Global for DeskHandle {}

struct UpdateHandle(WeakEntity<Desk>);
impl Global for UpdateHandle {}

/// Обновление в меню «Сёма». Меню перестраивает `set_menus`, а его зовут и
/// изнутри обработчиков окна (смена связи) — читать само окно оттуда нельзя,
/// поэтому окно кладёт сюда копию своего состояния при каждой перемене.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateMenu {
    /// Вышедший выпуск новее этой сборки.
    pub version: Option<String>,
    /// Ставится ли он сам, без браузера.
    pub installable: bool,
    /// Скачивается и ставится.
    pub busy: bool,
    /// Идёт проверка, начатая из меню.
    pub checking: bool,
}

impl Global for UpdateMenu {}

/// Что делает строка меню обновления.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UpdAct {
    Check,
    Install,
    Progress,
    /// Только надпись: строка серая.
    Info,
}

pub fn update_menu(cx: &App) -> UpdateMenu {
    cx.try_global::<UpdateMenu>().cloned().unwrap_or_default()
}

/// Строки обновления в меню «Сёма», сверху вниз. Итог проверки, причины
/// отказов и просьба перенести приложение — в окне вопроса, а не серыми
/// строками меню: так делают все приложения macOS.
pub fn update_lines(st: &UpdateMenu) -> Vec<(String, UpdAct)> {
    let mut out = Vec::new();
    if st.checking {
        out.push(("Проверяю обновления…".into(), UpdAct::Info));
    } else if !st.busy {
        out.push(("Проверить обновления…".into(), UpdAct::Check));
    }
    if let Some(v) = &st.version {
        if st.busy {
            out.push(("Показать ход обновления…".into(), UpdAct::Progress));
        } else if st.installable {
            out.push((format!("Обновить до {v} и перезапустить"), UpdAct::Install));
        } else {
            out.push((format!("Открыть страницу выпуска {v}"), UpdAct::Install));
        }
    }
    out
}

/// Окно вопроса над окном Сёмы; ответ — номер кнопки. Окна нет — молчим.
/// Действие из меню приходит, пока gpui держит окно у себя (обновить его в
/// этот миг нельзя, `update` отвечает ошибкой), поэтому вопрос задаётся
/// после текущего действия — через `defer`.
fn ask(
    cx: &mut App,
    level: PromptLevel,
    message: String,
    detail: String,
    answers: &'static [&'static str],
    then: impl FnOnce(usize, &mut App) + 'static,
) {
    cx.defer(move |cx| {
        let Some(win) = cx.windows().into_iter().next() else { return };
        let rx = win.update(cx, |_, window, cx| {
            // Системный лист привязан к Desk и не выводит фоновое окно вперёд.
            let buttons = answers.iter().map(|&title| match title {
                "Отмена" | "Позже" => PromptButton::cancel(title),
                _ => PromptButton::from(title),
            }).collect::<Vec<_>>();
            window.prompt(level, &message, Some(&detail), &buttons, cx)
        });
        let Ok(rx) = rx else {
            eprintln!("Sema Desk: окно занято, вопрос «{message}» не показан");
            return;
        };
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok(i) = rx.await {
                cx.update(|cx| then(i, cx));
            }
        })
        .detach();
    });
}

/// «О программе Сёма»: номера приложения и встроенного Сёмы.
pub fn about(cx: &mut App) {
    let server = cx
        .try_global::<DeskHandle>()
        .and_then(|h| h.0.upgrade())
        .map(|d| d.read(cx).server_version.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "не запущен".into());
    let detail = about_text(crate::update::VERSION, &server);
    ask(cx, PromptLevel::Info, "Сёма".into(), detail, &["Готово", "Проверить обновления"], |i, cx| {
        if i == 1 {
            check_update(cx);
        }
    });
}

fn about_text(desk: &str, server: &str) -> String {
    format!(
        "Sema Desk {desk}\nSema Server {server}\n\nНастольное приложение Сёмы: окно на GPUI, внутри — полноценный Sema Server."
    )
}

/// «Настройки» (⌘,) открывают ту же панель, что и кнопка в заголовке.
pub fn open_settings(cx: &mut App) {
    let Some(handle) = cx.try_global::<DeskHandle>().map(|h| h.0.clone()) else { return };
    workspace::return_to_current_space(cx);
    if let Some(win) = cx.windows().into_iter().next() {
        let _ = win.update(cx, |_, window, _| window.activate_window());
    }
    let _ = handle.update(cx, |desk, cx| {
        // Обработчик меню приходит без Window. Открываем панель в кадре
        // основного окна, сохраняя исходный документ и незавершённый ввод.
        if matches!(desk.phase, Phase::Ready) && desk.doc.as_ref().is_some_and(|doc| has_settings(&doc.screens)) {
            desk.centre_requested = true;
            cx.notify();
        }
    });
}

/// Первая часть ошибки, не длиннее 80 знаков: в окне вопроса цепочка
/// причин целиком не нужна, она есть в журнале.
fn short(e: &str) -> String {
    let first = e.split([':', '\n']).next().unwrap_or(e).trim();
    let mut out: String = first.chars().take(80).collect();
    if first.chars().count() > 80 {
        out.push('…');
    }
    out
}

/// Что сказать после проверки, начатой человеком.
#[derive(Debug, PartialEq)]
pub enum CheckSay {
    Install { message: String, detail: String },
    Page { message: String, detail: String },
    Latest { message: String, detail: String },
    Failed { message: String, detail: String },
}

pub fn check_say(found: &Result<Option<(String, bool)>, String>, current: &str, translocated: bool) -> CheckSay {
    match found {
        Ok(Some((v, true))) => CheckSay::Install {
            message: format!("Есть Sema Desk {v}"),
            detail: format!("У вас {current}. Сёма внутри обновится вместе с приложением, данные останутся на месте."),
        },
        Ok(Some((v, false))) => CheckSay::Page {
            message: format!("Есть Sema Desk {v}"),
            detail: if translocated {
                format!("У вас {current}. {}.", crate::update::MOVE_TO_APPLICATIONS)
            } else {
                format!("У вас {current}. Эта сборка сама не обновляется — новая лежит на странице выпуска.")
            },
        },
        Ok(None) => CheckSay::Latest {
            message: "У вас последняя версия".into(),
            detail: format!("Sema Desk {current}."),
        },
        Err(e) => CheckSay::Failed {
            message: "Не удалось проверить обновления".into(),
            detail: format!("{}. Попробуйте позже.", short(e)),
        },
    }
}

/// «Проверить обновления…» из меню.
pub fn check_update(cx: &mut App) {
    let Some(handle) = cx.try_global::<UpdateHandle>().map(|h| h.0.clone()) else { return };
    let _ = handle.update(cx, |desk, cx| desk.check_update_now(cx));
}

/// Приложение поднял сторож после обновления без кнопки: окно не выходит на
/// передний план, а в окне — строка, что Sema Desk обновился сам.
pub struct QuietStart(pub bool);

impl Global for QuietStart {}

/// «Обновлять автоматически» из меню: переключить и, если включили, а новая
/// версия уже найдена, поставить её при первом же случае.
pub fn toggle_auto_update(cx: &mut App) {
    let on = !crate::update::auto();
    if let Err(e) = crate::update::set_auto(on) {
        eprintln!("Sema Desk: выбор «Обновлять автоматически» не сохранился: {e:#}");
    }
    crate::set_menus(cx);
    let Some(handle) = cx.try_global::<UpdateHandle>().map(|h| h.0.clone()) else { return };
    let away = cx.active_window().is_none();
    let _ = handle.update(cx, |desk, cx| {
        desk.try_auto_install(away, cx);
        cx.notify();
    });
}

/// «Обновить до …» из меню: поставить сам или открыть страницу выпуска.
pub fn install_update(cx: &mut App) {
    let Some(handle) = cx.try_global::<UpdateHandle>().map(|h| h.0.clone()) else { return };
    let _ = handle.update(cx, |desk, cx| {
        let Some(r) = desk.update.clone() else { return };
        if r.installable() {
            desk.update_later = None;
            desk.install_update(false, cx);
        } else {
            open_path(&r.page);
        }
    });
}

/// «Связь с Сёмой: …» из меню: запомнить выбор и перезапустить встроенного
/// Сёму на новой связи.
pub fn switch_link(link: Link, cx: &mut App) {
    let Some(handle) = cx.try_global::<DeskHandle>().map(|h| h.0.clone()) else { return };
    let _ = handle.update(cx, |desk, cx| desk.switch_link(link, cx));
}

impl Desk {
    fn new(profile: Profile, visible: Rc<Cell<bool>>, cx: &mut Context<Self>) -> Self {
        let mut desk = Self::blank(profile, visible, cx);
        Self::start_mcp_watch(cx);
        desk.retry(cx);
        desk
    }

    fn updates(profile: Profile, cx: &mut Context<Self>) -> Self {
        cx.set_global(UpdateHandle(cx.weak_entity()));
        Self::start_update_watch(cx);
        Self::start_auto_install_watch(cx);
        let mut desk = Self::blank(profile, Rc::new(Cell::new(false)), cx);
        desk.updated_quietly = cx.try_global::<QuietStart>().is_some_and(|q| q.0);
        desk.update_failed = crate::update::last_rollback();
        desk.update_later = desk.update_failed.clone();
        desk
    }

    fn blank(profile: Profile, visible: Rc<Cell<bool>>, cx: &mut Context<Self>) -> Self {
        let dir = profile.data.clone();
        Desk {
            profile,
            visible,
            recovery: None,
            phase: Phase::Starting("Запускаю Сёму…".into()),
            server: None,
            client: None,
            doc: None,
            mail_html: SharedString::default(),
            assist: assistance::Assistance::default(),
            schedule_state: Default::default(),
            etag: None,
            request_generation: 0,
            memory_load_on_show: None,
            draft_notice: None,
            profile_drafts: Vec::new(),
            screen: String::new(),
            filter: String::new(),
            busy: false,
            error: None,
            info: None,
            pending: None,
            sections: HashMap::new(),
            more: HashSet::new(),
            extras: None,
            inputs: HashMap::new(),
            areas: HashMap::new(),
            letter: None,
            signatures: None,
            dock: Default::default(),
            expanded_threads: HashSet::new(),
            dates: HashMap::new(),
            mail_search: None,
            mail_query: String::new(),
            wiki: Default::default(),
            wiki_return: None,
            wiki_query: String::new(),
            wiki_search: None,
            files_search: Default::default(),
            history: Default::default(),
            sender: Default::default(),
            mail_return: Default::default(),
            replies: Default::default(),
            invitation_tab: None,
            proposed_invitation: None,
            calendar_menu: None,
            read_request: None,
            marking_read: Default::default(),
            sidebar_visible: rail::initial(&dir),
            short_nav: false,
            today: today::State::default(),
            calendar_sidebar: calendar_sidebar::Sidebar::load(Some(&dir)),
            alerts: alerts::Alerts::load(&dir),
            agenda: Default::default(),
            capture: None, capture_draft: None,
            quick_input: None,
            quick_pending: None,
            workspace_focus: cx.focus_handle(),
            mail_filter: reader::Filter::All,
            hidden_calendars: HashSet::new(),
            full_agenda: false,
            hours_scroll: ScrollHandle::new(),
            closed_mailboxes: HashSet::new(),
            favorite_folders: folders::Favorites::read(Some(&dir)),
            mail_expanded: mail_menu::expanded(Some(&dir)),
            attachments: Vec::new(),
            values: HashMap::new(),
            composer: None,
            server_version: String::new(),
            phrase: None,
            phrase_shown: false,
            update: None,
            installation: None,
            update_later: None,
            update_checking: false,
            updated_quietly: false,
            update_failed: None,
            watching: false,
            link_label: String::new(),
            local_secrets_panel: None,
            project_secret_display: Default::default(),
            centre: None,
            code: code::Code::from_space(&dir),
            openspec: openspec::OpenSpec::default(),
            pending_waiting: None,
            centre_open: false,
            centre_requested: false,
            centre_focus: cx.focus_handle(),
            space_panel: false,
            centre_search: None,
            centre_term: String::new(),
        }
    }

    fn started(&mut self, res: anyhow::Result<Embedded>, cx: &mut Context<Self>) {
        match res {
            Ok(emb) => {
                self.client = Some(Client::new(&emb.at, emb.token.clone()));
                self.server_version = emb.version.clone();
                self.link_label = match &emb.at {
                    Endpoint::Port(p) => format!("связь: порт 127.0.0.1:{p}"),
                    #[cfg(unix)]
                    Endpoint::Socket(_) => "связь: файл-сокет".into(),
                };
                let note = emb.note.clone();
                self.phrase = emb.fresh_phrase.clone();
                self.server = Some(Arc::new(Mutex::new(emb)));
                self.phase = Phase::Ready;
                // SEMA_DESK_SCREEN — открыть при запуске экран по адресу
                // (для разработки и проверок), иначе — тот, что выберет Сёма.
                let first = self.waiting_start_screen(cx)
                    .unwrap_or_else(|| std::env::var("SEMA_DESK_SCREEN").unwrap_or_default());
                self.navigate(first, cx);
                if let Some(note) = note { self.info = Some(note); }
                if let Some(updater) = cx.try_global::<UpdateHandle>().map(|h| h.0.clone()) {
                    let _ = updater.update(cx, |this, cx| this.mark_server_started(cx));
                }
                // после смены связи сервер новый, а опрос тот же: второй
                // круг опроса удвоил бы запросы (выпуски проверяются с окна)
                if !self.watching {
                    self.watching = true;
                    self.start_poll(cx);
                }
            }
            Err(e) if e.is::<crate::server::RecoveryError>() => {
                self.phase = Phase::MissingKey;
                self.error = Some(format!("{e:#}"));
            }
            Err(e) if e.is::<crate::keystore::MissingKey>() => self.phase = Phase::MissingKey,
            Err(e) => self.phase = Phase::Failed(format!("{e:#}")),
        }
        cx.notify();
    }

    fn mark_server_started(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Ready;
        let quiet = std::mem::take(&mut self.updated_quietly);
        let result = crate::update::mark_started();
        if let Some(crate::update::StartOutcome::RolledBack(v)) = result {
            self.update_failed = Some(v.clone());
            self.update_later = Some(v.clone());
            ask(cx, PromptLevel::Warning,
                format!("Не удалось запустить Sema Desk {v}"),
                format!("Восстановлена версия {}. Обновление до {v} приостановлено.\n\nПовторить проверку?", crate::update::VERSION),
                &["Повторить проверку", "Позже"],
                |choice, cx| if choice == 0 { check_update(cx) });
        } else if quiet || result.is_some() {
            ask(cx, PromptLevel::Info,
                format!("Sema Desk обновлён до {}", crate::update::VERSION),
                "Обновление установлено. Можно продолжать работу.".into(),
                &["Готово"], |_, _| {});
        }
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.start_profile(None, cx);
    }

    fn start_profile(&mut self, recovery: Option<String>, cx: &mut Context<Self>) {
        self.error = None;
        self.phase = Phase::Starting("Запускаю Сёму…".into());
        let profile = self.profile.clone();
        let task = cx.background_executor().spawn(async move { crate::server::start(&profile, recovery.as_deref()) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                this.started(res, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Запомнить выбранную связь и, если Сёма уже работает на другой,
    /// перезапустить его: сервер останавливается начисто и поднимается
    /// снова на том же каталоге данных.
    fn switch_link(&mut self, link: Link, cx: &mut Context<Self>) {
        let saved = crate::link::save(&self.profile.data, link);
        if let Err(e) = saved {
            self.error = Some(format!("Выбор связи не сохранился: {e:#}"));
            cx.notify();
            return;
        }
        crate::set_menus(cx);
        let running = self.server.as_ref().and_then(|s| s.lock().ok().map(|s| s.at.link()));
        if running == Some(link) || matches!(self.phase, Phase::Starting(_)) {
            cx.notify();
            return;
        }
        self.agenda.close();
        self.agenda.origin=None;
        self.centre = None;
        self.dock = Default::default();
        self.centre_requested = false;
        self.centre_open = false;
        let old = self.server.take();
        let profile = self.profile.clone();
        self.replies.clear();
        self.client = None;
        self.phase = Phase::Starting(
            match link {
                Link::Socket => "Переключаю связь на файл-сокет…",
                Link::Port => "Переключаю связь на порт 127.0.0.1…",
            }
            .into(),
        );
        let task = cx.background_executor().spawn(async move {
            if let Some(mut s) = old.as_ref().and_then(|o| o.lock().ok()) {
                s.stop();
            }
            crate::server::start(&profile, None)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| this.started(res, cx));
        })
        .detach();
        cx.notify();
    }

    /// Ссылка на сам Сёма (`/api/...`) открывается в браузере через
    /// временную дверь: пропуска приложения у браузера нет.
    fn open_in_browser(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let task = cx.background_executor().spawn(async move { client.door(&path) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(url) if this.visible.get() => open_path(&url),
                Ok(_) => {},
                Err(e) => {
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ── переходы и действия ────────────────────────────────────────────

    fn forget_screen_state(&mut self) {
        self.project_secret_display.clear();
        self.project_secret_display.note_hidden = false;
        self.wiki = Default::default();
        self.proposed_invitation=None;
        self.assist.clear();
        self.inputs.clear(); self.extras = None;
        self.areas.clear();
        self.letter=None;self.signatures=None;
        self.more.retain(|key|!key.starts_with("mail-editor/") && !key.starts_with("mail-parts-"));
        self.dates.clear();
        self.attachments.clear();
        self.values.clear();
        self.more.clear();
        self.composer = None;
        self.pending = None;
        self.error = None;
        self.info = None;
        self.draft_notice = None;
        self.etag = None;
    }

    fn observe_profile(&mut self, peer: &str, cx: &mut Context<Self>) {
        if self.client.as_ref().is_some_and(|client| client.profile_peer() != peer) {
            self.reset_profile(&crate::api::ProfileReset(peer.into()).into(), cx);
        }
    }

    fn preserve_profile_input(&mut self, cx: &App) {
        fn collect(desk: &Desk, comps: &[dsl::Component], path: &str, values: &mut Vec<String>, cx: &App) {
            for (i, comp) in comps.iter().enumerate() {
                let path = format!("{path}.{i}");
                if comp.kind == "form" {
                    let form = form_key(comp, &path);
                    for field in &comp.fields {
                        if matches!(field.kind.as_str(), "secure" | "secure_multiline") { continue; }
                        let key = Desk::field_key(&form, &field.name);
                        let value = if form == "mail-editor" && field.name == "body" {
                            desk.letter.as_ref().map(|letter| letter.values(cx).0)
                        } else {
                            desk.inputs.get(&key).map(|input| input.read(cx).value().to_string())
                                .or_else(|| desk.areas.get(&key).map(|input| input.read(cx).value().to_string()))
                        };
                        if let Some(value) = value.filter(|value| !value.is_empty() && *value != field.value) {
                            values.push(format!("{}
{}", field.label, value));
                        }
                    }
                }
                collect(desk, &comp.children, &path, values, cx);
            }
        }
        let mut values = Vec::new();
        if let Some(doc) = &self.doc {
            collect(self, &doc.components, "c", &mut values, cx);
        }
        for input in [&self.composer, &self.quick_input].into_iter().flatten() {
            let value = input.read(cx).value().to_string();
            if !value.is_empty() { values.push(value); }
        }
        if let Some(text) = self.capture.as_ref().and_then(|capture| capture.unsaved_text(cx)) {
            values.push(text);
        }
        if let Some(text) = self.capture_draft.as_ref().map(|draft| draft.unsaved_title()) {
            values.push(text);
        }
        if let Some(text) = self.preserve_profile_wiki(cx) {
            values.push(text);
        }
        if !values.is_empty() {
            self.profile_drafts.push(values.join("

"));
        }
    }

    fn reset_profile(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) -> bool {
        self.reset_profile_at(error, None, cx)
    }

    fn reset_profile_at(&mut self, error: &anyhow::Error, destination: Option<&str>, cx: &mut Context<Self>) -> bool {
        let Some(reset) = error.downcast_ref::<crate::api::ProfileReset>() else {
            return false;
        };
        if self.client.as_ref().is_some_and(|client| client.secret_scope().is_some()) {
            self.forget_screen_state();
            self.doc = None;
            self.busy = false;
            self.error = Some("Профиль изменился. Откройте локальное хранилище заново.".into());
            cx.notify();
            return true;
        }
        self.local_secrets_panel = None;
        // Даже если сервер отключился во время первого перехода из Вики, открываем
        // местную память и не оставляем в окне документ предыдущего профиля.
        let destination = destination.unwrap_or(&self.screen);
        let memory = destination.split([':', '~', '@']).next() == Some("memory");
        let notifications = destination == local_waiting::SCREEN;
        self.preserve_profile_input(cx);
        let Some(client) = self.client.as_mut() else { return false };
        client.set_profile_peer(&reset.0);
        self.forget_screen_state();
        self.doc = None;
        self.mail_html = Default::default();
        self.history = Default::default();
        self.sender = Default::default();
        self.agenda = Default::default();
        self.centre = None;
        self.centre_open = false;
        self.centre_requested = false;
        self.memory_load_on_show = None;
        self.read_request = None;
        self.marking_read.clear();
        self.expanded_threads.clear();
        self.mail_return = Default::default();
        self.mail_query.clear();
        self.mail_search = None;
        self.wiki_query.clear();
        self.wiki_search = None;
        self.wiki_return = None;
        self.files_search = Default::default();
        self.schedule_state = Default::default();
        self.replies.clear();
        self.today = Default::default();
        self.mail_filter = reader::Filter::All;
        self.invitation_tab = None;
        self.hidden_calendars.clear();
        self.closed_mailboxes.clear();
        self.full_agenda = false;
        if !self.space_panel && !self.dock.embedded {
            self.alerts.reset_profile();
        }
        self.capture = None;
        self.capture_draft = None;
        self.calendar_menu = None;
        self.quick_pending = None;
        self.quick_input = None;
        self.sections.clear();
        self.screen.clear();
        self.filter.clear();
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        let screen = if self.space_panel {
            "settings:agents~space-profile"
        } else if memory {
            "memory"
        } else if notifications {
            local_waiting::SCREEN
        } else {
            ""
        };
        self.load(screen.into(), cx);
        true
    }

    fn can_preview_mail(&self) -> bool {
        // Если на экране есть редактор, оставляем его открытым до ответа.
        !self.wiki.editing() && self.inputs.is_empty() && self.areas.is_empty() && self.dates.is_empty()
            && self.attachments.is_empty() && self.values.is_empty()
            && self.letter.is_none() && self.signatures.is_none() && self.composer.is_none()
            && self.quick_input.is_none() && self.quick_pending.is_none()
            && self.files_search.input.is_none() && self.pending.is_none() && !self.assist.open
    }

    // У панели свой документ и свои поля, но тот же клиент и процесс.
    // Смена подключения сбрасывает обе области, сворачивание сохраняет ввод.
    fn show_centre(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_centre_at(None, window, cx);
    }

    fn show_centre_at(
        &mut self,
        screen: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else { return };
        self.close_local_secrets(cx);
        let memory = client.profile_peer() == "local"
            && self.doc.as_ref().is_some_and(|doc| doc.active_panel == "memory");
        if self.centre.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск по настройкам"));
            let child = cx.new(|cx| {
                let mut desk = Self::blank(self.profile.clone(), self.visible.clone(), cx);
                desk.phase = Phase::Ready;
                desk.client = Some(client);
                desk.centre_search = Some(input);
                let initial = screen.unwrap_or(if memory { "settings:memory" } else { "settings" });
                desk.load(initial.into(), cx);
                desk
            });
            // Заголовок с поиском или возвратом зависит от документа панели.
            cx.observe(&child, |_, _, cx| cx.notify()).detach();
            self.centre = Some(child);
        } else if let Some(child) = &self.centre {
            child.update(cx, |desk, cx| {
                // Автоматический переход в «Память» оставляет открытые формы на месте.
                let screen = screen.or((memory && desk.screen == "settings" && !desk.busy)
                    .then_some("settings:memory"));
                if let Some(screen) = screen.filter(|screen| *screen != desk.screen) {
                    desk.navigate(screen.into(), cx);
                }
            });
        }
        self.centre_open = true;
        if let Some(input) = self.centre.as_ref().map(|desk| desk.read(cx))
            .filter(|desk| desk.screen == "settings" || (!memory && desk.doc.is_none()))
            .and_then(|desk| desk.centre_search.clone()) {
            let handle = input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn hide_centre(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.centre_open = false;
        window.focus(&self.centre_focus, cx);
        cx.notify();
    }

    fn find_setting(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.centre_search else { return };
        let term = field.read(cx).value().trim().to_owned();
        if self.screen != "settings" {
            return;
        }
        self.centre_term = term;
        self.error = None;
        self.load("settings".into(), cx);
    }

    fn centre_view(&self, panel: &Entity<Desk>, cx: &mut Context<Self>) -> AnyElement {
        let child = panel.read(cx);
        let mut top = h_flex().p(px(12.)).gap(px(8.)).items_center();
        let in_catalog = child.screen == "settings" || child.doc.is_none();
        if in_catalog {
            if let Some(input) = &child.centre_search {
                top = top.child(div().flex_1().min_w(px(0.)).child(Input::new(input)));
            }
            let target = panel.clone();
            top = top.child(Button::new("centre-find").label("Найти")
                .on_click(cx.listener(move |_, _, _, cx| {
                    target.update(cx, |desk, cx| desk.find_setting(cx));
                })));
        } else {
            let target = panel.clone();
            top = top.child(Button::new("centre-back").label("К разделам").disabled(child.busy)
                .on_click(cx.listener(move |_, _, _, cx| {
                    target.update(cx, |desk, cx| desk.navigate("settings".into(), cx));
                })));
        }
        if self.client.as_ref().is_some_and(|client| client.profile_peer() == "local")
            && self.doc.as_ref().is_some_and(|doc| doc.active_panel == "memory")
            && !in_catalog && !child.screen.starts_with("settings:memory")
        {
            let target = panel.clone();
            top = top.child(Button::new("centre-memory").label("Память").disabled(child.busy)
                .on_click(cx.listener(move |_, _, _, cx| {
                    target.update(cx, |desk, cx| desk.navigate("settings:memory".into(), cx));
                })));
        }
        top = top.child(Button::new("centre-close").label("Закрыть")
            .on_click(cx.listener(|this, _, win, cx| this.hide_centre(win, cx))));
        v_flex().h_full().min_w(px(0.)).border_l_1().border_color(c(pal::BORDER))
            .bg(c(pal::BG)).child(top).child(div().flex_1().min_h(px(0.)).child(panel.clone()))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, win, cx| {
                if ev.keystroke.key == "escape" {
                    this.hide_centre(win, cx);
                    cx.stop_propagation();
                } else if ev.keystroke.key == "enter" {
                    if let Some(child) = this.centre.clone() {
                        let focused = child.read(cx).centre_search.as_ref()
                            .is_some_and(|field| field.read(cx).focus_handle(cx).is_focused(win));
                        if focused {
                            child.update(cx, |desk, cx| desk.find_setting(cx));
                            cx.stop_propagation();
                        }
                    }
                }
            })).into_any_element()
    }

    fn find_wiki(&mut self, clear: bool, cx: &mut Context<Self>) {
        if clear {
            self.wiki_query.clear();
            self.wiki_search = None;
        } else if let Some(input) = &self.wiki_search {
            self.wiki_query = input.read(cx).value().trim().to_string();
        }
        self.load(self.screen.clone(), cx);
    }

    fn find_mail(&mut self, clear: bool, cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let target = doc.active_tab.clone();
        if clear {
            self.mail_search = None;
            self.mail_query.clear();
        } else if let Some(input) = &self.mail_search {
            self.mail_query = input.read(cx).value().trim().to_string();
        }
        if dock::local_list(doc) {self.history.scroll.reset(0);cx.notify();return;}
        self.load(target, cx);
    }

    fn find_files(&mut self, clear: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen != files_search::SCREEN || self.busy {
            return;
        }
        let Some(input) = &self.files_search.input else { return };
        if clear {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.files_search.set_query(&input.read(cx).value());
        self.error = None;
        self.load(files_search::SCREEN.into(), cx);
    }

    fn query_for(&self, screen: &str) -> String {
        if screen == "settings" { self.centre_term.clone() }
        else if screen=="tasks:personal~wiki" || screen.starts_with("tasks:personal~wiki@") {self.wiki_query.clone()}
        else if screen == "inbox" || screen.starts_with("inbox@") || screen.starts_with("mail-client:received~") {
            self.mail_query.clone()
        } else { self.files_search.query_for(screen).to_owned() }
    }

    fn navigate(&mut self, screen: String, cx: &mut Context<Self>) {
        if !self.can_navigate(&screen) {
            if self.client.as_ref().and_then(Client::secret_scope).is_none() {
                if screen.starts_with("settings:") && !self.busy {
                    self.error = None;
                    self.load("settings".into(), cx);
                    return;
                }
                self.error = Some("Управление профилем передано на сервер. Откройте настройки сервера в браузере.".into());
                cx.notify();
            }
            return;
        }
        self.close_local_secrets(cx);
        if screen == openspec::ALL {
            self.open_openspec(true, cx);
            return;
        }
        self.openspec.open = false;
        self.code.open = false;
        if self.wiki_before_navigation(&screen,cx) {return;}
        if !screen.starts_with("tasks:personal~wiki:new"){self.wiki.new_canvas=None;}
        if self.start_letter(&screen,cx){return;}
        if self.client.is_none() { return; }
        self.schedule_state.clear_choice();
        self.schedule_state.year_day=None;
        self.dock.active=None;
        self.agenda.origin=None;
        let screen = self.mail_return.navigate(&self.screen, screen);
        self.read_request = (screen.starts_with("mail-client:letter~") && self.screen != screen).then(||screen.clone());
        let memory = screen.split([':', '~', '@']).next() == Some("memory");
        if memory && self.screen.starts_with("tasks:personal") {
            self.wiki_return = Some(self.screen.clone());
        }
        let returning = self.wiki_return.as_deref() == Some(screen.as_str());
        if !memory {
            self.wiki_return = None;
        }
        if !memory && !returning && (!screen.starts_with("tasks:personal~wiki")
            || self.screen.split_once('@').map(|v| v.1) != screen.split_once('@').map(|v| v.1)) {
            self.wiki_query.clear();
            self.wiki_search=None;
        }
        if !self.mail_return.keep_search(&screen) && !screen.starts_with("mail-client:letter~") {
            self.mail_query.clear();
            self.mail_search = None;
        }
        self.filter.clear();
        if self.can_preview_mail() && self.screen != screen {
            if (screen.starts_with("mail-client:letter~") || screen.starts_with("mail-client:received~"))
                && self.doc.as_mut().is_some_and(|doc| selection::opening(Arc::make_mut(doc), &screen))
            {
                self.forget_screen_state();
                self.screen.clone_from(&screen);
                self.mail_html = SharedString::default();
            } else if let Some(shell) = self.doc.as_ref().and_then(|d| folders::opening(d, &screen)) {
                self.forget_screen_state();
                self.history = Default::default();
                self.mail_filter = reader::Filter::All;
                self.screen.clone_from(&screen);
                self.doc = Some(Arc::new(shell));
            }
        }
        self.load(screen, cx);
    }

    fn load(&mut self, screen: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.project_secret_display.clear();
        if self.screen != screen && self.screen.starts_with("tasks:personal~hub:secrets:edit:") {
            self.project_secret_display.note_hidden = true;
        }
        self.request_generation += 1;
        let generation = self.request_generation;
        self.busy = true;
        cx.notify();
        let filter = self.filter.clone();
        let want = screen.clone();
        let query = self.query_for(&want);
        let task = cx.background_executor().spawn(async move { client.screen_query(&want, &filter, &query, None) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.request_generation == generation
                    && res.as_ref().is_err_and(|e| this.reset_profile_at(e, Some(&screen), cx)) { return; }
                if this.request_generation != generation { return; }
                this.busy = false;
                let memory = screen.split([':', '~', '@']).next() == Some("memory")
                    || screen.starts_with("tasks:personal~wiki");
                if memory && !this.visible.get() {
                    this.memory_load_on_show = Some(screen);
                    return;
                }
                if let Some(confirmed) = confirmed_screen_change(&res, &screen, &this.screen) {
                    if !confirmed.starts_with("calendar:") {
                        this.full_agenda = false;
                        this.quick_input = None;
                    }
                    if !confirmed.starts_with("calendar:new~") {
                        this.quick_pending = None;
                    }
                    if this.wiki_before_navigation(confirmed, cx) { return; }
                    let destination=this.wiki.take_destination(confirmed);
                    this.forget_screen_state();
                    this.wiki=destination;
                }
                match res {
                    Ok(Fetched::Changed(doc, tag)) => {
                        this.sync_screen(doc, tag, screen, cx);
                        this.await_images(generation, cx);
                        this.refresh_day(cx);
                    }
                    Ok(Fetched::Same) => {}
                    Err(e) => {
                        this.wiki.cancel_process_transition();
                        this.error = Some(if this.doc.is_none()
                            && matches!(this.client.as_ref().and_then(Client::secret_scope), Some(crate::api::LocalSecrets::Project(_))) {
                            "Не удалось открыть проект с этим ID на этом Mac. Привязка доступна только для соответствующего локального проекта.".into()
                        } else {
                            format!("{e:#}")
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply(&mut self, mut doc: dsl::Document, asked: String) {
        let built = if doc.screen.is_empty() { asked } else { doc.screen.clone() };
        if self.space_panel {
            doc.panel.clear();
            doc.components.retain(|c| c.kind!="crumb" || c.actions.iter().any(|a|a.target.starts_with("settings:agents")));
            if built=="settings:models~control" {
                doc.subtabs.clear();
                doc.tabs.clear();
                doc.heading="Вызов моделей".into();
                doc.components.retain(|c|c.id=="model-control");
            }
        }
        self.files_search.visit(if doc.active == files_search::SCREEN { &built } else { "" });
        if std::env::var("SEMA_DESK_DEBUG").is_ok() {
            eprintln!("экран: спросил {built:?}, active {:?}, screen {:?}", doc.active, doc.screen);
        }
        if !self.dock.embedded {
            self.alerts.update(&mut doc, self.visible.get());
        }
        if built.starts_with("calendar:colors~") || built.starts_with("calendar:hours~") {
            if let Some(old)=self.doc.as_ref().filter(|d|calendar::navigation(d).is_some()){
                self.calendar_menu=Some(old.clone());
            }
        } else {self.calendar_menu=None;}
        if !self.dock.embedded {dock::panel(&mut doc,&built,self.doc.as_deref());}
        self.history.applied(&mut doc, self.doc.as_deref(), &built);
        self.fill_quick_entry(&built,&mut doc);
        task_capture::prepare(&mut self.capture_draft,&built,&mut doc);
        task_editor::prepare_text_fields(&mut doc);
        if built != self.screen {
            self.project_secret_display.note_hidden = false;
            self.capture=None;
            self.wiki.leave_page();
            self.assist.clear();
            self.inputs.clear(); self.extras = None;
            self.areas.clear();
            self.letter=None;self.signatures=None;
            self.more.retain(|key|!key.starts_with("mail-editor/") && !key.starts_with("mail-parts-"));
            self.dates.clear();
            self.attachments.clear();
            self.values.clear();
            self.composer = None;
        }
        if let Some(first) = calendar::start_hour(&doc) {
            if self.doc.as_deref().and_then(calendar::start_hour).is_none() {
                self.hours_scroll = ScrollHandle::new();
                self.hours_scroll.scroll_to_top_of_item(first);
            }
        }
        if self.doc.as_ref().is_some_and(|old|old.active_tab!=doc.active_tab){
            self.mail_filter=reader::Filter::All;
        }
        self.screen = built;
        self.filter = doc.active_filter.clone();
        // HTML may contain megabytes of decoded inline pictures. Share the
        // immutable document and its display buffer across frames.
        self.mail_html = doc.components.iter_mut().find(|c| c.style == "mail-html")
            .map(|c| SharedString::from(std::mem::take(&mut c.text))).unwrap_or_default();
        self.doc = Some(Arc::new(doc));
    }

    /// Экран перечитывается раз в пять секунд, пока человек ничего не
    /// делает: по ETag сервер отвечает «не изменился», и перерисовывать
    /// нечего. Провод живого обновления (`/api/ws`) — следующий шаг.
    fn start_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            let waiting=this.read_with(cx,|d,_| d.doc.as_deref().and_then(calendar::navigation).is_some_and(|n|n.level=="loading")).unwrap_or(false);
            cx.background_executor().timer(Duration::from_millis(if waiting{800}else{5000})).await;
            let job = match this.update(cx, |this, _| this.poll_job()) {
                Ok(job) => job,
                Err(_) => break,
            };
            let Some((client, screen, filter, query, etag, generation)) = job else {
                // Проверяем профиль и в редакторах, когда обычный опрос экрана приостановлен.
                let Ok(Some((client, generation))) = this.read_with(cx, |d, _| {
                    (d.visible.get() && !d.space_panel && matches!(d.phase, Phase::Ready))
                        .then(|| d.client.clone().map(|client| (client, d.request_generation)))
                        .flatten()
                }) else { continue };
                if let Ok(peer) = cx.background_executor().spawn(async move { client.active_profile_peer() }).await {
                    let _ = this.update(cx, |d, cx| {
                        if d.request_generation == generation { d.observe_profile(&peer, cx); }
                    });
                }
                continue;
            };
            let asked = screen.clone();
            let res = cx
                .background_executor()
                .spawn(async move { if query.is_empty() { client.screen(&screen, &filter, etag.as_deref()) }
                    else { client.screen_query(&screen, &filter, &query, etag.as_deref()) } })
                .await;
            if this
                .update(cx, |this, cx| {
                    if !this.visible.get() || this.busy || this.pending.is_some() || this.screen != asked || generation != this.request_generation {
                        return;
                    }
                    if res.as_ref().is_err_and(|e| this.reset_profile(e, cx)) { return; }
                    this.refresh_day(cx);
                    if res.is_err() && asked == "memory"
                        && this.client.as_ref().is_some_and(|client| client.profile_peer() != "local") {
                        if let Some(doc) = this.doc.as_mut() {
                            let doc = Arc::make_mut(doc);
                            doc.components.clear();
                            doc.filters.clear();
                        }
                        this.etag = None;
                        this.error = Some("Не удалось проверить доступ к памяти на сервере.".into());
                        cx.notify();
                    } else if res.is_err() && (asked.starts_with("tasks:personal~hub:incoming:")
                        || asked.starts_with("tasks:personal~hub:shared")) {
                        this.doc = None;
                        this.etag = None;
                        this.error = Some("Источник недоступен. Не удалось проверить доступ.".into());
                        cx.notify();
                    } else if let Ok(Fetched::Changed(doc, tag)) = res {
                        if asked == "memory"
                            && this.error.as_deref() == Some("Не удалось проверить доступ к памяти на сервере.")
                        {
                            this.error = None;
                        }
                        this.sync_screen(doc, tag, asked, cx);
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
    }

    /// Выпуски Sema Desk на GitHub: первая проверка через минуту после
    /// запуска, дальше раз в шесть часов. Вручную — из меню «Сёма».
    fn start_update_watch(cx: &mut Context<Self>) {
        let first = if std::env::var("SEMA_DESK_UPDATE_URL").is_ok_and(|v| !v.is_empty()) { 3 } else { 60 };
        cx.spawn(async move |this, cx| {
            let mut wait = Duration::from_secs(first);
            loop {
                cx.background_executor().timer(wait).await;
                wait = Duration::from_secs(6 * 3600);
                let res = cx.background_executor().spawn(async move { crate::update::check() }).await;
                if this.update(cx, |this, cx| this.got_release(res, false, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// «Проверить обновления…»: сразу, и отложенный «Позже» выпуск снова виден.
    fn check_update_now(&mut self, cx: &mut Context<Self>) {
        if self.update_checking || self.installation.is_some() {
            return;
        }
        self.update_checking = true;
        self.sync_update_menu(cx);
        let task = cx.background_executor().spawn(async move { crate::update::check() });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                this.update_checking = false;
                this.got_release(res, true, cx);
            });
        })
        .detach();
    }

    fn got_release(&mut self, res: anyhow::Result<Option<crate::update::Release>>, asked: bool, cx: &mut Context<Self>) {
        if self.installation.is_some() || (!asked && self.update_checking) {
            return;
        }
        let mut announce = asked;
        let found = match &res {
            Ok(r) => Ok(r.as_ref().map(|r| (r.version.clone(), r.installable()))),
            Err(e) => Err(format!("{e:#}")),
        };
        match res {
            Ok(Some(r)) => {
                let version = r.version.clone();
                let automatic = crate::update::auto() && r.installable();
                self.update = Some(r);
                if !asked {
                    self.try_auto_install(cx.active_window().is_none(), cx);
                    // Автоматическая установка дождётся ухода из окна.
                    announce = !automatic
                        && self.update_later.as_ref() != Some(&version)
                        && self.update_failed.as_ref() != Some(&version);
                }
                // Пока вопрос открыт, фоновый таймер не должен перезапускать
                // приложение. «Позже» сохраняет отсрочку, согласие снимает её.
                if announce { self.update_later = Some(version); }
            }
            Ok(None) => self.update = None,
            Err(e) => eprintln!("Sema Desk: проверка обновлений: {e:#}"),
        }
        self.sync_update_menu(cx);
        if announce {
            let say = check_say(&found, crate::update::VERSION, crate::update::translocated());
            match say {
                CheckSay::Install { message, detail } => {
                    ask(cx, PromptLevel::Info, message, detail, &["Обновить и перезапустить", "Позже"],
                        |i, cx| if i == 0 { install_update(cx) })
                }
                CheckSay::Page { message, detail } => {
                    ask(cx, PromptLevel::Info, message, detail, &["Открыть страницу выпуска", "Позже"],
                        |i, cx| if i == 0 { install_update(cx) })
                }
                CheckSay::Latest { message, detail } => {
                    ask(cx, PromptLevel::Info, message, detail, &["Готово"], |_, _| {})
                }
                CheckSay::Failed { message, detail } => {
                    ask(cx, PromptLevel::Warning, message, detail, &["Готово"], |_, _| {})
                }
            }
        }
    }

    /// Положить состояние обновления для меню и перестроить меню, если оно
    /// изменилось.
    fn sync_update_menu(&self, cx: &mut Context<Self>) {
        let st = UpdateMenu {
            version: self.update.as_ref().map(|r| r.version.clone()),
            installable: self.update.as_ref().is_some_and(|r| r.installable()),
            busy: self.installation.is_some(),
            checking: self.update_checking,
        };
        if cx.try_global::<UpdateMenu>() != Some(&st) {
            cx.set_global(st);
            crate::set_menus(cx);
        }
    }

    /// Поставить без кнопки, если так выбрано, выпуск ставится сам, его не
    /// отложили «Позже» и окно Сёмы не в фокусе (`away`): перезапуск не
    /// должен случиться у человека под руками. Иначе — дождаться: окно
    /// проверяет это раз в полминуты (`start_auto_install_watch`).
    fn try_auto_install(&mut self, away: bool, cx: &mut Context<Self>) {
        let Some(r) = &self.update else { return };
        let go = away
            && !matches!(self.phase, Phase::Starting(_))
            && !self.update_checking
            && crate::update::auto()
            && r.installable()
            && self.installation.is_none()
            && self.update_later.as_ref() != Some(&r.version)
            && self.update_failed.as_ref() != Some(&r.version);
        if go {
            self.install_update(true, cx);
        }
    }

    fn start_auto_install_watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            let away = cx.update(|cx| cx.active_window().is_none());
            if this.update(cx, |this, cx| this.try_auto_install(away, cx)).is_err() {
                break;
            }
        })
        .detach();
    }

    /// `quiet` — без кнопки: новое приложение поднимется в фоне.
    fn install_update(&mut self, quiet: bool, cx: &mut Context<Self>) {
        let Some(r) = self.update.clone() else { return };
        if self.installation.is_some() {
            return;
        }
        let r_version = r.version.clone();
        let view = cx.new(|_| update_dialog::Installation::new(&r));
        let target = view.downgrade();
        self.installation = Some(view);
        cx.notify();
        self.sync_update_menu(cx);
        show_update_progress(cx);
        // Один снимок вместо очереди событий на каждую порцию архива.
        let latest = Arc::new(Mutex::new(crate::update::Progress::default()));
        let progress = latest.clone();
        let task = cx.background_executor().spawn(async move {
            crate::update::stage(&r, |p| *progress.lock().unwrap() = p)
        });
        cx.spawn(async move |_, cx| loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let value = *latest.lock().unwrap();
            if target.update(cx, |view, cx| view.report(value, cx)).is_err() { break; }
        }).detach();
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                let done = res.and_then(|staged| crate::update::install_and_restart(&staged, quiet));
                match done {
                    Ok(()) => cx.quit(),
                    Err(e) => {
                        if let Some(view) = this.installation.take() {
                            view.update(cx, update_dialog::Installation::dismiss);
                        }
                        this.update_later = Some(r_version.clone());
                        this.sync_update_menu(cx);
                        cx.notify();
                        let detail = e.to_string();
                        if e.is::<crate::update::InterruptedDownload>() {
                            let message = format!("Загрузка Desk {r_version} прервалась");
                            cx.defer(move |cx| ask(cx, PromptLevel::Warning, message, detail,
                                &["Повторить загрузку", "Позже"], |i,cx| if i == 0 {install_update(cx)}));
                        } else {
                            let message = format!("Не удалось установить Sema Desk {r_version}");
                            cx.defer(move |cx| ask(cx, PromptLevel::Warning, message, detail, &["Готово"], |_, _| {}));
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn sync_screen(&mut self, mut doc: dsl::Document, tag: Option<String>, asked: String, cx: &mut Context<Self>) {
        self.draft_notice = None;
        if self.client.as_ref().and_then(Client::secret_scope).is_none()
            && self.screen == asked && (doc.screen.is_empty() || doc.screen == asked)
        {
            if let Some(old) = &self.doc {
                let (reset, notice) = crate::draft::sync(&old.components, &mut doc.components, |key| {
                    self.inputs.get(key).map(|input| input.read(cx).value().to_string())
                });
                for key in reset {
                    self.inputs.remove(&key);
                }
                self.draft_notice = notice;
            }
        }
        // При ручном возврате исходной цифры нужна новая сверка и без записи сервера.
        self.etag = if self.draft_notice.is_some() { None } else { tag };
        self.apply(doc, asked);
        self.acknowledge_letter(cx);
        self.refresh_sender(cx);
    }

    // На загрузку картинок не распространяем пятисекундную паузу обычного опроса.
    fn await_images(&self, generation: u64, cx: &mut Context<Self>) {
        if !self.pictures_loading() { return; }
        cx.spawn(async move |this, cx| {
            for delay in [60, 120, 200, 320, 500, 850, 1500, 2500] {
                cx.background_executor().timer(Duration::from_millis(delay)).await;
                let Ok(Some((client, screen, filter, query, tag, _))) = this.update(cx, |d, _| {
                    if d.request_generation != generation || !d.pictures_loading() { return None; }
                    d.poll_job()
                }) else {break};
                let asked = screen.clone();
                let result = cx.background_executor().spawn(async move {
                    client.screen_query(&screen, &filter, &query, tag.as_deref())
                }).await;
                if let Err(error) = &result {
                    let _ = this.update(cx, |d, cx| {
                        if d.request_generation == generation { d.reset_profile(error, cx); }
                    });
                }
                if let Ok(Fetched::Changed(doc, tag)) = result {
                    let _ = this.update(cx, |d,cx| {
                        if d.request_generation == generation && d.screen == asked && d.pictures_loading() && !d.busy {
                            d.sync_screen(doc, tag, asked, cx);
                            cx.notify();
                        }
                    });
                }
            }
        }).detach();
    }

    fn pictures_loading(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.components.iter().any(|c| c.meta == "mail-images-loading"))
    }

    fn poll_job(&self) -> Option<(Client, String, String, String, Option<String>, u64)> {
        // Reloading a new form replaces the draft's generated ID and initial signal.
        if self.screen.starts_with("tasks:personal~new") || self.wiki.editing() || !self.visible.get() || self.busy || self.pending.is_some() || !matches!(self.phase, Phase::Ready) {
            return None;
        }
        Some((self.client.clone()?, self.screen.clone(), self.filter.clone(), self.query_for(&self.screen), self.etag.clone(), self.request_generation))
    }

    fn run(
        &mut self,
        a: dsl::Action,
        params: HashMap<String, String>,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.info = None;
        if self.client.as_ref().and_then(Client::secret_scope)
            .is_some_and(|scope| !scope.allows_action_on(&self.screen, &a.action, &a.target))
        {
            return;
        }
        if task_capture::available(&self.screen) && task_capture::add(&a) {self.begin_capture(&a,window,cx);return;}
        if !confirmed && !a.confirm.is_empty() {
            self.pending = Some(Pending::Confirm { action: a, params });
            cx.notify();
            return;
        }
        if !a.prompt.is_empty() && !params.contains_key("value") {
            let start = a.value.clone();
            let secure = a.secure;
            let input = cx.new(|cx| InputState::new(window, cx).masked(secure).default_value(start));
            self.pending = Some(Pending::Prompt { action: a, params, input });
            cx.notify();
            return;
        }
        match a.action.as_str() {
            "desk_calendar_delete" | "desk_wiki_delete" | "space_reset_permissions" | "space_pair_device" | "space_profile_select" | "space_full_profile_enable" | "space_full_profile_disable" | "profile_mail_gmail" => {
                if confirmed && !a.confirm.is_empty() {
                    let mut params = params;
                    params.insert("confirmed".into(), "true".into());
                    self.post(a, params, cx);
                }
            }
            "desk_invitation_reply" if params.get("delivery").is_some_and(|s|s=="send") => self.queue_reply(a, params, cx),
            "$mcp_open" if confirmed => self.accept_mcp(a.target, cx),
            "$desk_alerts" | "$push" => self.change_alerts(cx),
            "$close-letter" if self.dock.embedded => {self.dock.closed=true;cx.notify();},
            crate::api::PROJECT_SECRET_REVEAL | crate::api::PROJECT_SECRET_EDIT_VALUE
                if confirmed && !a.confirm.is_empty() => self.access_project_secret(a, window, cx),
            "$vault_copy" if confirmed && !a.confirm.is_empty()
                && self.screen.starts_with("vault@") && a.target.starts_with(&format!("{}:", &self.screen[6..])) => {
                let Some(client) = self.client.clone() else { return };
                let screen = self.screen.clone();
                let generation = self.request_generation;
                let executor = cx.background_executor().clone();
                #[cfg(target_os = "macos")]
                let approval = {
                    let title = self.doc.as_ref().map(|doc| doc.heading.clone()).unwrap_or_default();
                    let target = a.target.clone();
                    executor.spawn(async move { vault_presence::confirm(&title, &target) })
                };
                cx.spawn(async move |this, cx| {
                    #[cfg(target_os = "macos")]
                    {
                        let decision = approval.await;
                        let current = this.update(cx, |this, cx| {
                            if !this.visible.get() || this.screen != screen || this.request_generation != generation { return false; }
                            match decision {
                                vault_presence::Decision::Granted => return true,
                                vault_presence::Decision::Cancelled => this.info = Some("Копирование отменено".into()),
                                vault_presence::Decision::Unavailable => this.error = Some("macOS не подтвердила доступ. Поле не скопировано.".into()),
                            }
                            cx.notify();
                            false
                        });
                        if !matches!(current, Ok(true)) { return; }
                    }
                    let task = executor.spawn(async move { client.vault_field(&a.target) });
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if !this.visible.get() || this.screen != screen || this.request_generation != generation { return; }
                        match result {
                            Ok(value) => {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
                                this.info = Some("Поле скопировано в буфер обмена".into());
                            }
                            Err(_) => this.error = Some("Не удалось скопировать поле".into()),
                        }
                        cx.notify();
                    });
                }).detach();
            }
            "$pi_catalog" if confirmed && !a.confirm.is_empty() && self.screen=="settings" && self.client.as_ref().is_some_and(|c| c.profile_peer()!="local") => {
                if let Some(data)=pi_catalog::export(){
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(data));
                    self.info=Some("Список моделей скопирован без ключей. На сервере откройте «Pi и Codex» и вставьте список.".into());
                }else{self.error=Some("В models.json нет подходящих провайдеров Pi для переноса.".into());}
                cx.notify();
            }
            "$goto" => self.navigate(a.target, cx),
            "$open" if a.target.starts_with("/api/") => self.open_in_browser(a.target, cx),
            "$open" => open_path(&a.target),
            "$file" => self.open_file(a.target, cx),
            "$more" => {
                let screen = self.screen.clone();
                self.load(screen, cx)
            }
            other if other.starts_with('$') => {
                self.info = Some(format!("«{}» Sema Desk пока не умеет — это действие есть в браузере.", a.label));
                cx.notify();
            }
            _ => self.post(a, params, cx),
        }
    }

    fn post(&mut self, a: dsl::Action, params: HashMap<String, String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let req = ActionRequest {
            action: a.action.clone(),
            target: a.target.clone(),
            screen: self.screen.clone(),
            filter: self.filter.clone(),
            params,
        };
        self.project_secret_display.clear();
        if self.screen.starts_with("tasks:personal~hub:secrets:edit:") {
            self.project_secret_display.note_hidden = true;
        }
        self.request_generation += 1;
        let generation = self.request_generation;
        self.busy = true;
        self.pending = None;
        self.error = None;
        cx.notify();
        let current = self.screen.clone();
        let deleting_event = req.action == "desk_calendar_delete";
        let invitation_notice = (req.action=="desk_invitation_reply").then(||{
            if req.params.contains_key("start") {"Ответ с предложением другого времени отправлен организатору."}
            else if req.params.get("delivery").is_some_and(|s|s=="local") {"Отметка сохранена только в вашем календаре."}
            else {"Ответ отправлен организатору."}
        });
        let protected_project_write = client.secret_scope().is_some() && matches!(req.action.as_str(), "knowledge_project_secret_create" | "knowledge_project_secret_update");
        let draft = (client.secret_scope().is_none() && req.params.keys().any(|k| k.starts_with("_rev."))).then(|| req.params.clone());
        let files = if matches!(req.action.as_str(), "mail_draft_save" | "mail_draft_send") {
            self.attachments.clone()
        } else { Vec::new() };
        let task = cx.background_executor().spawn(async move {
            if files.is_empty() { client.action(&req) } else { client.action_with_files(&req, &files) }
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.request_generation != generation { return; }
                if res.as_ref().is_err_and(|e| this.reset_profile(e, cx)) { return; }
                this.busy = false;
                match res {
                    Ok(mut doc) => {
                        this.draft_notice = None;
                        if draft.is_some() && this.screen != current {
                            cx.notify();
                            return;
                        }
                        if let Some(posted) = &draft {
                            if let Some(old) = &this.doc {
                                let reset = crate::draft::reconcile(&old.components, &mut doc.components, |key| {
                                    this.inputs.get(key).map(|input| input.read(cx).value().to_string())
                                }, posted);
                                for key in reset {
                                    this.inputs.remove(&key);
                                }
                            }
                        } else {
                            this.inputs.clear(); this.extras = None;
                            this.areas.clear();
                            this.letter=None;this.signatures=None;
                            this.more.retain(|key|!key.starts_with("mail-editor/") && !key.starts_with("mail-parts-"));
                            this.dates.clear();
                            this.attachments.clear();
                            this.values.clear();
                            if !chat::keeps_composer(&a.action) {
                                this.composer = None;
                            }
                        }
                        this.etag = None;
                        if this.dock.embedded && a.action=="mail_draft_delete" {this.dock.closed=true;}
                        if deleting_event {
                            this.schedule_state.clear_choice();
                            this.info = Some("Событие удалено из календаря.".into());
                        }
                        this.proposed_invitation=None;
                        this.apply(doc, current);
                        if let Some(msg) = invitation_notice {this.info=Some(msg.into());}
                        this.refresh_sender(cx);
                        this.await_images(generation, cx);
                    }
                    Err(_) if protected_project_write => {
                        this.error = Some("Не удалось сохранить запись. Проверьте поля и дату. Если запись недавно изменили, откройте её заново.".into());
                    }
                    Err(e) => {
                        let retry = draft.as_ref().and_then(|params| e.downcast_ref::<crate::draft::Conflict>()?.retry(params));
                        if let Some((message, params)) = retry.filter(|_| this.screen == current) {
                            let mut action = a;
                            action.confirm = message;
                            action.confirm_ok = "Применить мои".into();
                            action.style = "primary".into();
                            this.pending = Some(Pending::Confirm { action, params });
                        } else {
                            this.error = Some(format!("{e:#}"));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_file(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let dir = self.profile.data.join("tmp").join("downloads");
        let task = cx.background_executor().spawn(async move {
            let (bytes, name) = client.file(&id)?;
            crate::spaces::private_dir(&dir)?;
            let safe: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':')).collect();
            let path = dir.join(if safe.is_empty() { format!("file-{id}") } else { safe });
            std::fs::write(&path, bytes)?;
            anyhow::Ok(path)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(path) if this.visible.get() => open_path(&path.to_string_lossy()),
                    Ok(_) => {},
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── поля форм ──────────────────────────────────────────────────────

    fn field_key(form: &str, name: &str) -> String {
        format!("{form}/{name}")
    }

    /// Сущности полей ввода заводятся до рисования: в рисовании окна
    /// документ только читается.
    fn ensure_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.screen == files_search::SCREEN && doc.active == files_search::SCREEN
            && !self.busy && self.files_search.input.is_none()
        {
            self.files_search.input = Some(cx.new(|cx| InputState::new(window, cx)
                .placeholder("Поиск по файлам")));
        }
        if self.assist.open {
            let query=(doc.panel_kind=="mail").then(|| self.mail_search.as_ref().map(|q|q.read(cx).value().to_string()).unwrap_or_default());
            self.assist.init(query,window,cx);
        }
        if self.quick_input.is_none() && calendar::navigation(&doc).is_some_and(|nav|nav.children.len()==3){
            self.quick_input=Some(cx.new(|cx|InputState::new(window,cx).placeholder("+   Создать событие словами, например «Обед в субботу в 13»")));
        }
        self.init_wiki(&doc,window,cx);
        self.init_today(&doc,window,cx);
        if is_workspace(&doc) {
            self.init_workspace_navigation(window,cx);
        }
        if let Some(search) = doc.components.iter().find(|c|c.style=="wiki-search") {
            if self.wiki_search.is_none() || self.wiki_query!=search.text {
                self.wiki_query=search.text.clone();
                self.wiki_search=Some(cx.new(|cx| InputState::new(window,cx)
                    .placeholder("Поиск по названию и тексту").default_value(search.text.clone())));
            }
        }
        if doc.panel_kind == "mail" && self.mail_search.is_none() {
            self.mail_search = Some(cx.new(|cx| InputState::new(window, cx)
                .placeholder("Поиск по почте").default_value(self.mail_query.clone())));
        }
        fn walk(desk: &mut Desk, comps: &[dsl::Component], path: &str, window: &mut Window, cx: &mut Context<Desk>) {
            for (i, comp) in comps.iter().enumerate() {
                let p = format!("{path}.{i}");
                if comp.kind == "form" {
                    let form = form_key(comp, &p);
                    if form=="wiki-page" && desk.wiki.editing(){continue;}
                    if form=="signature-editor"{desk.init_signatures(comp,window,cx);}
                    if form=="mail-editor"{desk.init_letter(comp,window,cx);}
                    for f in &comp.fields {
                        if form=="new-project" && f.kind=="project_fields" {
                            desk.init_extras(&f.value,window,cx);
                            continue;
                        }
                        if form=="mail-editor" && matches!(f.name.as_str(),"body"|"format"){continue;}
                        let key = Desk::field_key(&form, &f.name);
                        if f.kind == "date" && (f.value.is_empty() || f.value.parse::<jiff::civil::Date>().is_ok()) {
                            desk.init_date(key, &f.value, window, cx);
                        } else if f.kind == "timespan" {
                            let (from, to) = f.value.split_once('-').unwrap_or(("", ""));
                            for (suffix, v) in [("_from", from), ("_to", to)] {
                                let k = format!("{key}{suffix}");
                                if !desk.inputs.contains_key(&k) {
                                    let v = v.trim().to_string();
                                    let e = cx.new(|cx| InputState::new(window, cx).default_value(v));
                                    desk.inputs.insert(k, e);
                                }
                            }
                        } else if f.kind == "secure_multiline" {
                            desk.areas.entry(key).or_insert_with(|| cx.new(|cx| {
                                TextareaState::new(window, cx).auto_grow(5, 14)
                            }));
                        } else if f.kind == "textarea" {
                            if form=="personal-task" && matches!(f.name.as_str(),"title"|"comment"|"checks"|"details") {
                                desk.areas.entry(key).or_insert_with(|| {
                                    let (min,hint)=match f.name.as_str(){
                                        "title"=>(1,"Название задачи"),
                                        "comment"=>(1,"Написать комментарий…"),
                                        _=>(3,""),
                                    };
                                    let e=cx.new(|cx| TextareaState::new(window,cx).auto_grow(min,24)
                                        .placeholder(hint).default_value(f.value.clone()));
                                    if f.name=="comment" {
                                        cx.observe(&e,|_,_,cx|cx.notify()).detach();
                                    }
                                    if f.name=="title" && desk.screen.starts_with("tasks:personal~new") && !desk.centre_open && desk.pending.is_none() {
                                        e.update(cx, |field,cx| field.focus(window,cx));
                                    }
                                    e
                                });
                                continue;
                            }
                            desk.areas.entry(key).or_insert_with(|| cx.new(|cx|
                                TextareaState::new(window, cx).auto_grow(if f.name == "body" {7} else {3}, 16)
                                    .default_value(f.value.clone())));
                        } else if text_like(&f.kind) {
                            if !desk.inputs.contains_key(&key) {
                                let v = f.value.clone();
                                let secure = f.kind == "secure";
                                let e = cx.new(|cx| InputState::new(window, cx).masked(secure).default_value(v));
                                if form=="mail-editor" && matches!(f.name.as_str(),"to"|"cc"|"bcc"){
                                    cx.observe(&e,|_,_,cx|cx.notify()).detach();
                                }
                                desk.watch_people(&key, &e, cx);
                                desk.inputs.insert(key, e);
                            }
                        } else if f.kind == "checks" {
                            let on: Vec<&str> = f.value.split(',').map(str::trim).collect();
                            for o in &f.options {
                                let k = format!("{key}.{o}");
                                desk.values.entry(k).or_insert_with(|| on.contains(&o.as_str()).to_string());
                            }
                        } else {
                            desk.values.entry(key).or_insert_with(|| f.value.clone());
                        }
                    }
                }
                walk(desk, &comp.children, &p, window, cx);
            }
        }
        walk(self, &doc.components, "c", window, cx);
        if doc.composer.is_some() && self.composer.is_none() {
            let ph = doc.composer.as_ref().map(|c| c.placeholder.clone()).unwrap_or_default();
            self.composer = Some(cx.new(|cx| InputState::new(window, cx).placeholder(ph)));
        }
    }

    fn collect(&self, form: &str, fields: &[dsl::Field], cx: &App) -> HashMap<String, String> {
        let mut params = HashMap::new();
        for f in fields {
            let key = Self::field_key(form, &f.name);
            let input = |k: &str| self.inputs.get(k).map(|e| e.read(cx).value().to_string()).unwrap_or_default();
            match f.kind.as_str() {
                "project_fields" if form=="new-project" => {
                    if let Some(json) = self.extra_values(cx) { params.insert(f.name.clone(),json); }
                }
                "timespan" => {
                    params.insert(format!("{}_from", f.name), input(&format!("{key}_from")));
                    params.insert(format!("{}_to", f.name), input(&format!("{key}_to")));
                }
                "checks" => {
                    for o in &f.options {
                        let v = self.values.get(&format!("{key}.{o}")).cloned().unwrap_or_else(|| "false".into());
                        params.insert(format!("{}.{o}", f.name), v);
                    }
                }
                "toggle" => {
                    let on = matches!(self.values.get(&key).map(String::as_str), Some("true" | "on" | "1"));
                    params.insert(f.name.clone(), on.to_string());
                }
                "hidden" => { params.insert(f.name.clone(), f.value.clone()); }
                "secure_multiline" => {
                    let value = self.areas.get(&key).map(|a| a.read(cx).value().to_string()).unwrap_or_default();
                    params.insert(f.name.clone(), value);
                }
                "textarea" => {
                    let value = self.areas.get(&key).map(|a| a.read(cx).value().to_string()).unwrap_or_else(|| f.value.clone());
                    crate::draft::collect(f, value, &mut params);
                }
                "date" if self.dates.contains_key(&key) => {
                    let date = self.dates[&key].read(cx).date().start();
                    params.insert(f.name.clone(), date.map(|d|d.to_string()).unwrap_or_default());
                }
                k if text_like(k) => {
                    crate::draft::collect(f, input(&key), &mut params);
                }
                _ => {
                    params.insert(f.name.clone(), self.values.get(&key).cloned().unwrap_or_default());
                }
            }
        }
        if form=="mail-editor" && let Some(l)=&self.letter {
            let (body,format)=l.values(cx);
            params.insert("body".into(),body);
            params.insert("format".into(),format);
            params.insert("signature".into(),l.snapshot.clone());
        }
        params
    }
}

fn form_key(comp: &dsl::Component, path: &str) -> String {
    if comp.id.is_empty() { path.to_string() } else { comp.id.clone() }
}

fn open_path(path: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

// ── рисование ───────────────────────────────────────────────────────────

fn text(v: &str, size: f32, color: u32) -> Div {
    div().text_size(px(size)).text_color(appearance::ink(color)).child(s(v))
}

fn capsule(v: &str, level: &str) -> Div {
    let v=if v.trim().is_empty(){match level {
        "alert"|"red"=>"Нужно действие",
        "warn"|"orange"=>"Внимание",
        "ok"|"green"=>"Готово",
        _=>"Сведения",
    }}else{v};
    let fg = level_color(level).unwrap_or(pal::MUTED);
    div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(10.))
        .bg(c(level_bg(level)))
        .text_size(px(11.))
        .text_color(c(fg))
        .child(s(v))
}

fn dot(color: u32) -> Div {
    div().flex_none().size(px(8.)).rounded_full().bg(c(color))
}

impl Desk {
    fn button(&self, a: &dsl::Action, id: String, small: bool, cx: &mut Context<Self>) -> AnyElement {
        if a.action == crate::api::PROJECT_SECRET_REVEAL {
            return self.project_secret_reveal_button(a, id, cx);
        }
        let act = a.clone();
        let mut b = Button::new(eid(id)).label(s(if a.label.is_empty() { "Открыть" } else { &a.label }));
        if a.target.starts_with("tasks:personal~manage@") && let Some(color)=planner::color_sample(&a.value) {
            b=b.child(div().rounded_full().size(px(12.)).bg(rgb(color)));
        }
        b = match a.style.as_str() {
            "primary" => b.primary(),
            "destructive" | "danger" => b.danger(),
            _ => b.outline(),
        };
        if small {
            b = b.small();
        }
        b.disabled(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| this.run(act.clone(), HashMap::new(), false, window, cx)))
            .into_any_element()
    }

    fn sidebar(&self, doc: &dsl::Document, section: &dsl::Screen, cx: &mut Context<Self>) -> AnyElement {
        let mail = section.id == "inbox";
        let active = if mail && doc.active_tab.starts_with("mail-client:") {
            &doc.active_tab
        } else if doc.active.is_empty() { &self.screen } else { &doc.active };
        let mut items = Vec::new();
        if !mail || self.mail_expanded {
            for child in rail::children(&doc.screens, &section.children) {
                if mail && child.id == "mail-client:folders" {
                    items.push(div().mx(px(10.)).my(px(6.)).h(px(1.)).bg(c(pal::BORDER)).into_any_element());
                }
                if mail && child.id == "mail-client:drafts" {
                    items.push(text("На компьютере",11.,pal::MUTED).font_weight(FontWeight::SEMIBOLD)
                        .pl(px(10.)).pt(px(14.)).pb(px(4.)).into_any_element());
                }
                self.nav_item(child, active, usize::from(mail), &mut items, cx);
            }
            // Старый сервер отдаёт часть папок только во вкладках почты.
            if mail && section.add.is_none() {
                for tab in doc.tabs.iter().skip(1) {
                    if doc.screens.iter().any(|s| s.id == tab.id || contains_screen(s,&tab.id)) { continue; }
                    let nav=dsl::Screen{id:tab.id.clone(),title:tab.title.clone(),..Default::default()};
                    self.nav_item(&nav,active,1,&mut items,cx);
                }
            }
        }
        let header = if mail { self.mail_brand(doc, cx) } else {
            let mut head=h_flex().gap(px(8.)).px(px(16.)).py(px(14.)).items_center()
                .child(text(&section.title,15.,pal::TEXT).font_weight(FontWeight::SEMIBOLD).flex_1().truncate());
            if let Some(add)=section.add.clone() {
                head=head.child(Button::new("context-add").ghost().small()
                    .icon(Icon::default().path("icons/plus.svg").size(px(16.)))
                    .tooltip(s(&add.label)).accessibility_label(s(&add.label)).disabled(self.busy)
                    .on_click(cx.listener(move|this,_,w,cx|this.run(add.clone(),HashMap::new(),false,w,cx))));
            }
            head.into_any_element()
        };
        let version = if self.server_version.is_empty() {
            format!("Desk {}", crate::update::VERSION)
        } else {
            format!("Desk {} · Server {}", crate::update::VERSION, self.server_version)
        };
        v_flex()
            .flex_none()
            .w(px(rail::MENU))
            .h_full()
            .bg(c(pal::MENU))
            .border_r_1()
            .border_color(c(pal::BORDER))
            .child(header)
            .child(
                div()
                    .id(eid(format!("menu-{}",section.id)))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(8.))
                    .child(v_flex().gap(px(1.)).children(items)),
            )
            .child(
                v_flex()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(c(pal::BORDER))
                    .child(text(&version, 11., pal::FAINT))
                    .when(!self.link_label.is_empty(), |d| d.child(text(&self.link_label, 11., pal::FAINT))),
            )
            .into_any_element()
    }

    fn nav_item(
        &self,
        scr: &dsl::Screen,
        active: &str,
        depth: usize,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_navigate(&scr.id) {
            for child in &scr.children {
                self.nav_item(child, active, depth, out, cx);
            }
            return;
        }
        // Подсветку решает сервер (`active`): пока Сёма не настроен, на
        // любой адрес он отвечает мастером первого запуска, и подсвечивать
        // спрошенный раздел было бы неправдой.
        let account = depth == 1 && scr.id.starts_with("inbox@");
        let account_open = account && !self.closed_mailboxes.contains(&scr.id);
        let folder = scr.id.starts_with("mail-client:folder~");
        let favorite = folder && self.favorite_folders.has(&scr.id);
        let title = if folder {folders::abbreviate(&scr.title)}
            else {folders::local_label(&scr.id).unwrap_or(&scr.title)};
        let indent = if folder { 14. + 10. * scr.title.matches('/').count().min(3) as f32 }
            else if account {6.} else {10. + depth as f32 * 9.};
        let inside = contains_screen(scr, active);
        let selected = scr.id == active && !scr.children.iter().any(|child| child.id == active);
        if !scr.no_self || scr.children.is_empty() {
            let id = scr.id.clone();
            let mut row = h_flex()
                .id(eid(format!("nav-{}-{}", depth, scr.id)))
                .gap(px(8.))
                .items_center()
                .pl(px(indent))
                .pr(px(7.))
                .when(account,|d|d.min_h(px(30.)).py(px(6.)).font_weight(FontWeight::SEMIBOLD))
                .when(!account,|d|d.h(px(if folder {26.}else{30.})))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(c(pal::TEXT))
                .hover(|st| st.bg(c(pal::SURFACE)))
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(id.clone(), cx)))
                .when_some(if folder {Some(folders::icon(&scr.icon))}else if account {None}else{nav_icon(&scr.id)}, |d, icon| d.child(Icon::default().path(icon).size(px(16.))))
                .child(div().flex_1().min_w(px(0.)).truncate()
                    .when(account && title.chars().count()>23, |d| d.text_size(px(12.))).child(s(title)));
            if depth > 0 && (title != scr.title || title.chars().count() > 19 || folder && !scr.badge.is_empty()) {
                let name = if folder && !scr.badge.is_empty() {
                    let count = if scr.icon == "file-pen" { "черновиков" } else { "непрочитанных" };
                    format!("{} · {} {}", scr.title, scr.badge, count)
                } else { scr.title.clone() };
                row = row.tooltip(move |win,cx| gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(win,cx));
            }
            if selected {
                row = row.bg(c(if folder{pal::ACCENT_BG}else{pal::CARD})).font_weight(FontWeight::SEMIBOLD)
                    .when(folder,|d|d.text_color(c(pal::ACCENT)));
            }
            if let Some(col) = level_color(&scr.level) {
                if scr.badge.is_empty() {
                    row = row.child(dot(col));
                }
            }
            if !scr.badge.is_empty() {
                row = row.child(text(&scr.badge, 12., if folder{pal::ACCENT}else{level_color(&scr.level).unwrap_or(pal::FAINT)}).flex_none().font_weight(FontWeight::SEMIBOLD));
            }
            if folder && (selected || favorite) {
                let key=scr.id.clone();
                let hint=if favorite{"Открепить папку"}else{"Закрепить вверху ящика"};
                row=row.child(Button::new(eid(format!("favorite-{}",scr.id))).ghost().small()
                    .icon(Icon::default().path("icons/star.svg").size(px(14.))).selected(favorite)
                    .tooltip(hint).accessibility_label(hint)
                    .on_click(cx.listener(move|this,_,_,cx|{
                       cx.stop_propagation();
                       if let Err(e)=this.favorite_folders.toggle(&this.profile.data,&key){
                          this.error=Some(format!("Не удалось сохранить избранное. {e}"));
                       }
                       cx.notify();
                    })));
            }
            if account && !scr.children.is_empty() {
                let icon = if account_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" };
                let hint = if account_open { "Свернуть папки ящика" } else { "Развернуть папки ящика" };
                let owner=scr.id.clone();
                let toggle = Button::new(eid(format!("desk-toggle-{owner}"))).ghost().small()
                    .icon(Icon::default().path(icon)).tooltip(hint).accessibility_label(hint)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.closed_mailboxes.remove(&owner) {
                            this.closed_mailboxes.insert(owner.clone());
                        }
                        cx.notify();
                    }));
                out.push(h_flex().w_full().items_center()
                    .child(row.flex_1().min_w(px(0.))).child(toggle).into_any_element());
            } else {
                out.push(row.into_any_element());
            }
        } else {
            out.push(
                div()
                    .pl(px(10. + depth as f32 * 14.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .child(text(&scr.title, 13., pal::MUTED))
                    .into_any_element(),
            );
        }
        let expanded = if account { account_open } else { scr.open || inside || scr.no_self };
        if !scr.children.is_empty() && expanded {
            let roots=self.doc.as_ref().map_or(&[][..],|doc|doc.screens.as_slice());
            let mut children=rail::children(roots, &scr.children);
            if account {children.sort_by_cached_key(|ch| !self.favorite_folders.has(&ch.id));}
            for ch in children {
                self.nav_item(ch, active, depth + 1, out, cx);
            }
        }
    }

    fn compose_button(&self,a:&dsl::Action,cx:&mut Context<Self>)->Button {
        let act=a.clone();
        Button::new("compose-letter").small().outline().icon(Icon::default().path("icons/square-pen.svg"))
            .when(!self.agenda.open && self.dock.active.is_none(), |b| b.label("Новое письмо"))
            .tooltip("Новое письмо").accessibility_label("Новое письмо").disabled(self.busy)
            .on_click(cx.listener(move|this,_,window,cx|this.run(act.clone(),HashMap::new(),false,window,cx)))
    }

    fn mail_list(&self, doc: &dsl::Document, menu_visible:bool, cx: &mut Context<Self>) -> AnyElement {
        let compose = doc.toolbar_actions.iter().find(|a|mail_menu::is_new(a));
        let server_folder = doc.active_tab.starts_with("mail-client:folder~");
        let compose=compose.filter(|_| !menu_visible);
        let mut column = v_flex().size_full().min_w(px(0.))
            .bg(c(pal::BG)).border_r_1().border_color(c(pal::BORDER))
            .child(h_flex().w_full().items_center().gap(px(6.)).px(px(14.)).pt(px(14.))
                .child(text(&doc.panel_title, 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD).min_w(px(0.)).flex_1().truncate())
                .when_some(compose,|d,a|d.child(if server_folder {
                    let action=a.clone();
                    Button::new("compose-letter").ghost().small().icon(Icon::default().path("icons/square-pen.svg"))
                    .tooltip("Новое письмо").accessibility_label("Новое письмо").disabled(self.busy)
                    .on_click(cx.listener(move|this,_,w,cx|this.run(action.clone(),HashMap::new(),false,w,cx)))
                }else{self.compose_button(a,cx)}))
                .when(self.dock.active.is_some(),|d|d.child(self.agenda_button(cx).small())));
        if let Some(input) = &self.mail_search {
            column = column.child(h_flex().gap(px(4.)).px(px(14.)).py(px(10.))
                .child(div().flex_1().min_w(px(0.)).child(Input::new(input)))
                .child(Button::new("mail-find").ghost().icon(Icon::default().path("icons/search.svg"))
                    .tooltip("Найти письма").on_click(cx.listener(|this,_,_,cx|this.find_mail(false,cx))))
                .when(!self.mail_query.is_empty(),|r| r.child(Button::new("mail-clear").ghost()
                    .icon(Icon::default().path("icons/x.svg")).tooltip("Очистить поиск")
                    .on_click(cx.listener(|this,_,_,cx|this.find_mail(true,cx)))))
                .on_key_down(cx.listener(|this,ev:&KeyDownEvent,_,cx|{
                    if ev.keystroke.key=="enter" || ev.keystroke.key=="escape" {
                        this.find_mail(ev.keystroke.key=="escape",cx);
                        cx.stop_propagation();
                    }
                })));
        }
        if self.dock.editors.iter().any(|e| self.dock.active.as_ref() != Some(e)) {
            column = column.child(div().flex_none().mb(px(10.)).child(self.parked(cx)));
        }
        column=column.child(self.mail_filters(doc,cx));
        let needle=if dock::local_list(doc) {self.mail_query.trim().to_lowercase()}else{String::new()};
        let rows=history::visible(doc,&self.expanded_threads,&needle,self.mail_filter);
        if self.busy && server_folder && doc.panel.is_empty() {
            column=column.child(text("Загружаю письма…", 13., pal::MUTED).p(px(12.)));
        } else if rows.is_empty() && (!needle.is_empty() || self.mail_filter!=reader::Filter::All) {
            let empty=if doc.mail_page.as_ref().is_some_and(|p|!p.next.is_empty()) {"Среди загруженных писем совпадений нет"} else {"Писем не найдено"};
            column=column.child(text(empty,13.,pal::MUTED).p(px(12.)));
        }
        let count=rows.len();
        let state=self.history.scroll.clone();
        let before=state.item_count();
        if before==0 && count>0 {state.reset_with_uniform_height(count,px(86.));}
        else if count!=before {state.splice(before.min(count)..before,count.saturating_sub(before));}
        let owner=cx.weak_entity();
        let snapshot=self.doc.clone().expect("displayed mail document");
        // A render, poll or successful append must never drain the cursor.
        let scroll_owner = owner.clone();
        let expected = Arc::downgrade(&snapshot);
        state.set_scroll_handler(move |event, _, cx| {
            if !history::at_end(event.visible_range.end, event.count) { return; }
            let owner = scroll_owner.clone();
            let expected = expected.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |this, cx| {
                    if this.doc.as_ref().is_some_and(|doc| expected.ptr_eq(&Arc::downgrade(doc))) {
                        this.older_mail(cx);
                    }
                });
            });
        });
        let body=gpui_kit::list(state,move|i,_,cx|{
            let Some(&history::Row{index,count,nested,more,day,unread,selected})=rows.get(i) else{return div().into_any_element()};
            let item=&snapshot.panel[index];
            owner.update(cx,|this,cx|{
            let result=v_flex().w_full().when(day,|d|d.child(text(&item.day_label.to_uppercase(),11.,pal::MUTED).px(px(14.)).pt(px(12.)).pb(px(6.))));
            let target = item.id.clone();
            let group=item.group.clone();
            let open=this.expanded_threads.contains(&group);


            let initials: String = item.title.split_whitespace().take(2)
                .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
                .flat_map(char::to_uppercase).collect();
            let (ink,bg)=match initials.chars().next().unwrap_or(' ') as usize % 3 {
                1 => (pal::OK,pal::OK_BG),
                2 => (pal::WARN,pal::WARN_BG),
                _ => (pal::ACCENT,pal::ACCENT_BG)
            };
            let result = result.child(h_flex().id(eid(format!("mail-{i}"))).items_start().pl(px(if nested{34.}else{14.})).pr(px(14.)).py(px(10.)).gap(px(10.))
                .border_b_1().border_color(c(pal::SUBTLE)).cursor_pointer()
                .when(selected,|d| d.bg(c(pal::ACCENT_BG)))
                .when(!selected, |d| d.hover(|d| d.bg(c(pal::SURFACE))))
                // The connector lives in the existing gutter and never shrinks the subject.
                .relative()
                .when(nested || more,|d|d.child(div().absolute().left(px(16.)).w(px(2.))
                    .top(px(if nested{-1.}else{42.})).bg(c(pal::ACCENT).opacity(0.42))
                    .when(more,|line|line.bottom(px(-1.)))
                    .when(!more,|line|line.h(px(28.)))))
                .when(nested,|d|d.child(div().absolute().left(px(17.)).top(px(25.)).h(px(2.)).w(px(12.))
                    .bg(c(pal::ACCENT).opacity(0.42)).rounded_full()))
                .when(item.kind=="letter", |d| d.child(div().flex_none().size(px(32.)).rounded_full()
                    .flex().items_center().justify_center().bg(c(if selected {pal::CARD} else {bg}))
                    .overflow_hidden().child(this.sender.avatar(&item.sender_key,&initials,ink))))
                .child(v_flex().min_w(px(0.)).flex_1().gap(px(3.))
                .child(h_flex().w_full().gap(px(6.)).items_center()
                    .when(unread,|d|d.child(dot(pal::ACCENT)))
                    .child(text(&item.title, 13., pal::TEXT).font_weight(if !server_folder || unread {FontWeight::SEMIBOLD}else{FontWeight::MEDIUM}).min_w(px(0.)).flex_1().truncate())
                    .when(item.starred,|d|d.child(Icon::default().path("icons/flag.svg").size(px(13.)).text_color(c(pal::WARN))))
                    .child(text(&item.meta,11.,if unread{pal::ACCENT}else{pal::MUTED}).flex_none()))
                .when(count > 1 || !item.subtitle.is_empty(), |d| {
                    let hint = if open { "Свернуть переписку" } else { "Развернуть переписку" };
                    d.child(h_flex().w_full().items_center().gap(px(6.))
                        .child(text(&item.subtitle, 13., if server_folder && unread { pal::ACCENT } else { pal::TEXT })
                            .min_w(px(0.)).flex_1().truncate())
                        .when(count > 1, |row| row.child(
                            Button::new(eid(format!("thread-{i}"))).ghost().small()
                                .h(px(21.)).px(px(2.)).flex_none()
                                .icon(Icon::default().path(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).size(px(13.)))
                                .label(s(&count.to_string()))
                                .tooltip(hint).accessibility_label(hint)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if !this.expanded_threads.remove(&group) {
                                        this.expanded_threads.insert(group.clone());
                                    }
                                    cx.notify()
                                }))
                        )))
                })
                .when(!item.preview.is_empty(),|d| {
                    if item.level=="warn" {
                        let preview=item.preview.strip_prefix("Без проекта · ").unwrap_or("");
                        d.child(h_flex().gap(px(6.)).items_center().min_w_0().child(capsule("Без проекта","warn"))
                            .child(text(preview,12.,pal::MUTED).min_w_0().flex_1().truncate()))
                    } else { d.child(text(&item.preview,12.,pal::MUTED).truncate()) }
                }))
                .on_click(cx.listener(move |this,_,_,cx| this.navigate(target.clone(),cx))));
            result.into_any_element()
            }).unwrap_or_else(|_|div().into_any_element())
        }).flex_1().min_h(px(0.)).w_full();
        column=column.child(body);
        if let Some(page)=&doc.mail_page {
            column=column.child(self.history_bar(page,doc.panel.len()));
        }
        column.into_any_element()
    }

    fn panel(&self, doc: &dsl::Document, cx: &mut Context<Self>) -> AnyElement {
        let mut items: Vec<AnyElement> = Vec::new();
        let mut group = String::new();
        if doc.active_panel == "memory" {
            if let Some(target) = self.wiki_return.clone().filter(|x| x != "tasks:personal~wiki") {
                let label = if target.contains('@') { "‹ К проекту" } else { "‹ Назад в Вики" };
                items.push(Button::new("memory-back").ghost().label(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                    .into_any_element());
            }
        }
        for (i, it) in doc.panel.iter().enumerate() {
            if it.kind == "heading" {
                items.push(
                    div()
                        .pt(px(12.))
                        .pb(px(4.))
                        .px(px(10.))
                        .child(text(&it.title.to_uppercase(), 11., pal::FAINT).font_weight(FontWeight::SEMIBOLD))
                        .into_any_element(),
                );
                continue;
            }
            if !self.can_navigate(&it.id) {
                continue;
            }
            if !it.group.is_empty() && it.group != group {
                group = it.group.clone();
                items.push(
                    div()
                        .pt(px(12.))
                        .pb(px(4.))
                        .px(px(10.))
                        .child(text(&group.to_uppercase(), 11., pal::FAINT).font_weight(FontWeight::SEMIBOLD))
                        .into_any_element(),
                );
            }
            let selected = it.id == doc.active_panel || it.id == self.screen;
            let id = it.id.clone();
            let mut row = v_flex()
                .id(eid(format!("panel-{i}")))
                .pl(px(10. + it.depth as f32 * 14.))
                .pr(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|st| st.bg(c(pal::SURFACE)))
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(id.clone(), cx)))
                .child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).text_size(px(13.)).child(s(&it.title)))
                        .when(!it.meta.is_empty(), |d| d.child(text(&it.meta, 11., pal::FAINT)))
                        .when_some(level_color(&it.level), |d, col| d.child(dot(col))),
                )
                .when(!it.subtitle.is_empty(), |d| d.child(text(&it.subtitle, 12., pal::MUTED)));
            if selected {
                row = row.bg(c(pal::CARD));
            }
            items.push(row.into_any_element());
        }
        v_flex()
            .flex_none()
            .w(px(rail::MENU))
            .h_full()
            .border_r_1()
            .border_color(c(pal::BORDER))
            .when(!doc.panel_title.is_empty(), |d| {
                d.child(div().px(px(16.)).pt(px(16.)).pb(px(4.)).child(
                    text(&doc.panel_title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD),
                ))
            })
            .child(
                div()
                    .id("panel")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(8.))
                    .py(px(8.))
                    .child(v_flex().gap(px(1.)).children(items)),
            )
            .into_any_element()
    }

    fn tabs(&self, list: &[dsl::Filter], active: &str, prefix: &str, filter: bool, cx: &mut Context<Self>) -> AnyElement {
        let prefix_is_workspace=prefix=="workspace-tab";
        let work_tabs = !filter && (self.screen.starts_with("tasks:personal") || self.screen.starts_with("memory"));
        let calendar = prefix == "tab" && list.iter().any(|t| t.id.starts_with("calendar:month"));
        let mut row = h_flex().gap(px(4.)).flex_wrap().when(calendar, |r| r
            .p(px(3.)).rounded(px(20.)).bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER)));
        for (i, t) in list.iter().enumerate() {
            let native = prefix_is_workspace
                && matches!(t.id.as_str(), openspec::PROJECT_TAB | workspace_tabs::PASSWORDS_TAB | "local:project-code");
            if !filter && !native && !self.can_navigate(&t.id) {
                continue;
            }
            let on = t.id == active || (!active.starts_with("local:project-") && !filter && t.id == self.screen);
            let id = t.id.clone();
            let mut tab = h_flex()
                .id(eid(format!("{prefix}-{i}")))
                .gap(px(6.))
                .items_center()
                .h(px(28.))
                .px(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(c(if on { pal::TEXT } else { pal::MUTED }))
                .hover(|st| st.bg(c(pal::SURFACE)))
                .child(s(&t.title))
                .on_click(cx.listener(move |this, _, win, cx| {
                    if prefix_is_workspace && id == workspace_tabs::PASSWORDS_TAB {
                        if let Some(scope) = this.current_project_passwords_scope()
                            && !this.local_project_secrets_visible(&scope)
                        {
                            this.open_local_secrets(scope, win, cx);
                        }
                    } else if prefix_is_workspace && id == openspec::PROJECT_TAB {
                        if !this.openspec.open || this.openspec.all_projects {
                            this.open_openspec(false, cx);
                        }
                    } else if prefix_is_workspace && id == "local:project-code" {
                        if !this.code.open {
                            let path=this.code.linked_paths(&this.screen).into_iter().next();
                            this.open_project_code(path,false,win,cx);
                        }
                    } else if filter {
                        this.filter = id.clone();
                        let screen = this.screen.clone();
                        this.load(screen, cx);
                    } else {
                        this.navigate(id.clone(), cx);
                    }
                }));
            if work_tabs {
                tab = tab.focusable().tab_stop(true)
                    .role(accesskit::Role::Tab)
                    .aria_label(s(&t.title)).aria_selected(on)
                    .focus_visible(|d| d.underline())
                    .rounded(px(0.)).h(px(36.)).text_size(px(14.)).border_b_2()
                    .border_color(if on {c(pal::ACCENT)} else {c(pal::BORDER)})
                    .font_weight(FontWeight::MEDIUM)
                    .when(on, |t| t.text_color(c(pal::ACCENT)));
            } else if calendar {
                tab = tab.rounded(px(16.)).px(px(15.)).when(on, |el| el.bg(c(pal::SURFACE)).font_weight(FontWeight::SEMIBOLD));
            } else if on {
                tab = tab.bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER)).font_weight(FontWeight::MEDIUM);
            }
            if !t.badge.is_empty() {
                tab = tab.child(capsule(&t.badge, &t.level));
            }
            row = row.child(tab);
        }
        if calendar { return div().flex().items_start().child(row).into_any_element(); }
        row.into_any_element()
    }

    fn bars(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = self.reply_bars(cx);
        if let Some(phrase) = &self.phrase {
            let shown = self.phrase_shown;
            let body = if shown {
                text(phrase, 15., pal::TEXT).font_family("Menlo").into_any_element()
            } else {
                text(
                    "Sema Desk завёл ключ шифрования этого Сёмы и положил его в хранилище ключей системы. Запишите фразу восстановления: без неё копию базы не открыть.",
                    13.,
                    pal::TEXT,
                )
                .into_any_element()
            };
            out.push(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(c(pal::WARN_BG))
                    .child(div().flex_1().min_w(px(0.)).child(body))
                    .child(if shown {
                        Button::new("phrase-done")
                            .primary()
                            .small()
                            .label("Записал")
                            .on_click(cx.listener(|this, _, _, cx| {
                                match crate::keystore::confirm(&this.profile) {
                                    Ok(()) => { this.phrase = None; this.phrase_shown = false; }
                                    Err(e) => this.error = Some(format!("Не удалось сохранить подтверждение: {e}")),
                                }
                                cx.notify();
                            }))
                            .into_any_element()
                    } else {
                        Button::new("phrase-show")
                            .outline()
                            .small()
                            .label("Показать фразу")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.phrase_shown = true;
                                cx.notify();
                            }))
                            .into_any_element()
                    })
                    .into_any_element(),
            );
        }
        match &self.pending {
            Some(Pending::McpProjectPassword { title, .. }) => {
                let question = format!("Запрос MCP. Открыть форму создания пароля для проекта «{title}»?");
                out.push(h_flex().gap(px(12.)).items_center().p(px(12.)).rounded(px(8.))
                    .bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER))
                    .child(div().flex_1().min_w_0().child(text(&question, 13., pal::TEXT)))
                    .child(Button::new("mcp-project-cancel").outline().small().label("Отмена")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending = None;
                            cx.notify();
                        })))
                    .child(Button::new("mcp-project-open").primary().small().label("Открыть форму")
                        .on_click(cx.listener(|this, _, win, cx| this.accept_mcp_project_password(win, cx))))
                    .into_any_element());
            }
            Some(Pending::Confirm { action, params }) => {
                let a = action.clone();
                let p = params.clone();
                let ok = if action.confirm_ok.is_empty() { action.label.clone() } else { action.confirm_ok.clone() };
                let danger = !matches!(action.style.as_str(), "primary");
                let mut yes = Button::new("confirm-ok").small().label(s(&ok));
                yes = if danger { yes.danger() } else { yes.primary() };
                out.push(
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(pal::CARD))
                        .border_1()
                        .border_color(c(pal::BORDER))
                        .child(div().flex_1().min_w(px(0.)).child(text(&action.confirm, 13., pal::TEXT)))
                        .child(
                            Button::new("confirm-cancel").outline().small().label("Отмена").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.pending = None;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(yes.on_click(cx.listener(move |this, _, window, cx| {
                            this.pending = None;
                            this.run(a.clone(), p.clone(), true, window, cx)
                        })))
                        .into_any_element(),
                );
            }
            Some(Pending::Prompt { action, params, input }) => {
                let a = action.clone();
                let p = params.clone();
                let field = input.clone();
                out.push(
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(pal::CARD))
                        .border_1()
                        .border_color(c(pal::BORDER))
                        .child(text(&action.prompt, 13., pal::TEXT))
                        .child(div().flex_1().min_w(px(120.)).child(Input::new(input)))
                        .child(
                            Button::new("prompt-cancel").outline().small().label("Отмена").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.pending = None;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(Button::new("prompt-ok").primary().small().label(s(&action.label)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                let mut params = p.clone();
                                params.insert("value".into(), field.read(cx).value().to_string());
                                this.pending = None;
                                this.run(a.clone(), params, true, window, cx)
                            }),
                        ))
                        .into_any_element(),
                );
            }
            None => {}
        }
        if !self.profile_drafts.is_empty() {
            out.push(h_flex().gap(px(12.)).items_center().p(px(12.)).rounded(px(8.)).bg(c(level_bg("info")))
                .child(text("После смены подключения остался черновик.", 13., pal::TEXT).flex_1())
                .child(Button::new("copy-profile-drafts").outline().small().label("Скопировать текст")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(this.profile_drafts.join("

")));
                    })))
                                    .child(Button::new("discard-profile-drafts").ghost().small().label("Удалить черновик")
                    .on_click(cx.listener(|_, _, _, cx| {
                        let desk = cx.entity().downgrade();
                        ask(cx, PromptLevel::Warning, "Удалить несохранённый текст?".into(),
                            "Удалится текст черновика после смены подключения.".into(),
                            &["Удалить черновик", "Отмена"], move |choice, cx| {
                                if choice == 0 {
                                    let _ = desk.update(cx, |this, cx| {
                                        this.profile_drafts.clear();
                                        cx.notify();
                                    });
                                }
                            });
                    })))
                .into_any_element());
        }
        if let Some(message) = &self.draft_notice {
            out.push(div().p(px(12.)).rounded(px(8.)).bg(c(level_bg("info")))
                .child(text(message, 13., pal::TEXT)).into_any_element());
        }
        for (msg, level, key) in [(&self.error, "alert", "error"), (&self.info, "info", "info")] {
            if let Some(m) = msg {
                let k = key;
                out.push(
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(level_bg(level)))
                        .child(div().flex_1().min_w(px(0.)).child(text(m, 13., level_color(level).unwrap_or(pal::TEXT))))
                        .child(Button::new(eid(format!("{k}-close"))).outline().small().label("Закрыть").on_click(
                            cx.listener(move |this, _, _, cx| {
                                if k == "error" {
                                    this.error = None;
                                } else {
                                    this.info = None;
                                }
                                cx.notify();
                            }),
                        ))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn ready(&self, doc: &dsl::Document, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        if self.openspec.open {return self.openspec_view(doc,width,cx);}
        if self.code.open {return self.code_view(doc,width,cx);}
        if self.centre_search.is_none() && !self.dock.embedded
            && let Some(page)=self.task_editor(doc,width,cx) {return page;}
        if self.centre_search.is_none() && !self.dock.embedded
            && let [week,open,done,schedule]=doc.components.as_slice()
            && week.style=="today-week" && open.style=="today-open"
            && done.style=="today-done" && schedule.style=="today-schedule" {
            return self.today_view(doc,width,cx);
        }
        if self.centre_search.is_none() && !self.dock.embedded
            && let Some(nav)=calendar::navigation(doc)
            && let Some(screen)=self.planner(doc,nav,width,cx) {return screen;}
        if self.centre_search.is_none() && !self.dock.embedded
            && let Some(history)=self.wiki_history(doc,width,cx) {return history;}
        if let Some(w)=&doc.wiki && doc.screen.starts_with(wiki::GALLERY) && self.centre_search.is_none(){
            return self.diagram_gallery(doc,w,width,cx);
        }
        if let Some(w)=&doc.wiki && !w.current.id.is_empty() && self.centre_search.is_none() {
            return self.wiki_page(doc,w,width,cx);
        }
        let heading = if doc.heading.is_empty() { &doc.title } else { &doc.heading };
        let mail = doc.panel_kind == "mail";
        let chat = chat::is_chat(doc);
        let compact=mail && agenda::compact(width);
        let section = rail::context(doc, &self.screen);
        let panel = !mail && !doc.panel.is_empty();
        let previous = self.calendar_menu.as_deref().and_then(|d| Some((d,calendar::navigation(d)?)));
        let local_secrets = self.client.as_ref().and_then(Client::secret_scope).is_some();
        let workspace = !local_secrets && is_workspace(doc) && self.centre_search.is_none() && !self.dock.embedded;
        let menu = if workspace {
            rail::workspace_visibility(self.sidebar_visible, width)
        } else {
            (section.is_some() || panel || previous.is_some()).then_some(self.sidebar_visible && !(compact && self.agenda.open))
        };
        let show_menu = menu.unwrap_or(false);
        let nav_width = rail::RAIL + if !show_menu {0.} else if workspace {today::MENU} else if previous.is_some() {
            f32::from(self.calendar_sidebar.width(width))
        } else {rail::MENU};
        let pane_width = width - px(nav_width);
        let page_heading = !mail && !chat && !self.dock.embedded && self.centre_search.is_none()
            && doc.active != "calendar" && !doc.active_tab.starts_with("mail-client:");
        let writing=doc.components.iter().find(|c|c.id=="mail-editor");
        let reading=doc.components.iter().find(|c|reader::commands(c));
        let mut toolbar = h_flex().gap(px(if mail{3.}else{8.})).items_center().flex_wrap().max_w_full();
        if let Some(button) = self.project_local_secret_button(cx) {
            toolbar = toolbar.child(button);
        }
        if writing.is_some() {
            let title=if heading.is_empty(){"Новое письмо"}else{heading};
            toolbar=toolbar.child(text(title,20.,pal::TEXT).font_weight(FontWeight::SEMIBOLD).min_w(px(0.)).truncate().flex_1());
        }
        if writing.is_some() || self.dock.embedded {toolbar=toolbar.child(self.editor_tools(cx));}
        if let Some(comp)=reading {
            let roomy=width-px(nav_width+if self.agenda.open{agenda::WIDTH}else{0.})>=px(950.);
            toolbar=toolbar.child(self.reply_bar(doc,comp,roomy,cx)).child(div().flex_1());
        }
        if self.busy && mail && writing.is_none() && !doc.panel.is_empty() {
            toolbar = toolbar.child(text("Загрузка…", 12., pal::FAINT));
        }
        if self.busy && !mail && writing.is_none() {
            toolbar = toolbar.child(text("Сёма думает…", 12., pal::FAINT));
        }
        if let Some(st) = &doc.status {
            toolbar = toolbar.child(capsule(&st.text, if st.level.is_empty() { &st.color } else { &st.level }));
        }
        let calendar_nav = calendar::navigation(doc);
        if calendar_nav.is_none() {
            if let Some(select) = memory_graph::eyes_select(doc) {
                toolbar = toolbar.child(self.inline_select(&select, "memory-eyes".into(), cx));
            }
            if chat {
                toolbar = toolbar.child(self.chat_controls(doc, cx));
            }
            for (i, a) in doc.toolbar_actions.iter().enumerate() {
                if a.action == "$goto" && !self.can_navigate(&a.target) {continue;}
                if self.capture.is_some() && task_capture::add(a) {continue;}
                if mail_menu::is_new(a) {
                    if !mail && writing.is_none(){ toolbar=toolbar.child(self.compose_button(a,cx)); }
                    continue;
                }
                toolbar = toolbar.child(self.button(a, format!("tool-{i}"), false, cx));
            }
            if chat {
                toolbar = toolbar.when_some(self.chat_menu(doc, cx), |toolbar, menu| toolbar.child(menu));
            }
            for (i, a) in doc.toolbar_menu.iter().enumerate().filter(|_| !chat) {
                if a.action=="mail_draft_delete" && (writing.is_some()||self.dock.embedded){continue;}
                if let Some(path)=reader::icon(a) {
                    let act=a.clone();
                    toolbar=toolbar.child(Button::new(eid(format!("mail-op-menu-{i}"))).ghost().icon(Icon::default().path(path))
                        .tooltip(s(&a.label)).accessibility_label(s(&a.label)).disabled(self.busy)
                        .on_click(cx.listener(move|this,_,w,cx|this.run(act.clone(),HashMap::new(),false,w,cx))));
                } else if mail && matches!(a.action.as_str(),"refresh"|"desk_refresh_mail") {
                    let action=a.clone();
                    toolbar=toolbar.child(Button::new("mail-refresh").ghost().icon(Icon::default().path("icons/refresh-cw.svg"))
                        .tooltip("Обновить почту").accessibility_label("Обновить почту").disabled(self.busy)
                        .on_click(cx.listener(move|this,_,win,cx|this.run(action.clone(),HashMap::new(),false,win,cx))));
                } else {
                    toolbar = toolbar.child(self.button(a, format!("toolmenu-{i}"), false, cx));
                }
            }

            if self.screen=="settings:system" && !self.dock.embedded {
                toolbar = toolbar.child(self.mcp_picker(cx));
            }
            if doc.active != "settings" && !self.dock.embedded && self.centre_search.is_none() && has_settings(&doc.screens) {
                let gear = Button::new("centre-open");
                let gear = if page_heading || doc.active == "calendar" || mail || doc.active_tab.starts_with("mail-client:") {
                    gear.ghost().icon(Icon::default().path("icons/settings.svg"))
                        .tooltip("Настройки").accessibility_label("Настройки")
                } else { gear.label("⚙ Настройки") };
                toolbar = toolbar.child(gear
                    .track_focus(&self.centre_focus)
                    .on_click(cx.listener(|this, _, win, cx| this.show_centre(win, cx))));
            }
        }
        const MOVE_PICKER: &str = "desk-folder-picker";
        let picking = self.more.contains(MOVE_PICKER);
        if mail && doc.components.iter().any(|c| c.id == "mail-move") {
            toolbar = toolbar.child(Button::new("desk-move-letter").ghost()
                .icon(Icon::default().path("icons/folder.svg")).selected(picking)
                .tooltip("Переместить в папку").accessibility_label("Переместить в папку")
                .on_click(cx.listener(|this,_,_,cx| {
                    if !this.more.remove(MOVE_PICKER) { this.more.insert(MOVE_PICKER.into()); }
                    cx.notify();
                })));
        }
        let assist_mode = if writing.is_some() {Some("write")} else if doc.components.iter().any(|c|c.id=="calendar-event"){Some("event")} else if mail && !matches!(doc.active_tab.as_str(),"mail-client:drafts"|"mail-client:sent"){Some("mail")} else {None};
        if let Some(mode)=assist_mode {toolbar=toolbar.child(self.assist_button(mode,cx));}
        if mail {toolbar=toolbar.child(self.agenda_button(cx));}
        let letter_head=mail&&writing.is_none()&&doc.components.iter().any(|c|matches!(c.style.as_str(),"mail-body"|"mail-html"));
        let mut crumb: Option<AnyElement> = None;
        let mut comps: Vec<AnyElement> = Vec::new();
        if let Some(settings) = self.repo_settings(&doc.screen, cx) { comps.push(settings); }
        let mut skip=0;
        if letter_head {
            let (summary,consumed)=self.mail_heading(doc,cx);
            comps.push(summary);
            skip=consumed;
        }
        for (i, comp) in doc.components.iter().enumerate().skip(skip) {
            if mail && comp.id == "mail-move" {
                if picking { comps.insert(0, self.comp(comp, format!("c.{i}"), cx)); }
                continue;
            }
            if comp.kind == "crumb" && crumb.is_none() {
                if !self.dock.embedded && !letter_head {crumb = Some(self.crumb(comp, cx));}
                continue;
            }
            if calendar_nav.is_some() && comp.style == "calendar-nav" || reader::commands(comp) { continue; }
            if comp.kind == "cards" && !comp.children.is_empty() && comp.children.iter().all(|c|c.kind=="metric") {
                let cols = metric_columns(pane_width - px(56.), comp.children.len());
                comps.push(div().grid().w_full().min_w(px(0.)).grid_cols(cols)
                    .grid_rows((comp.children.len() as u16).div_ceil(cols)).gap(px(12.))
                    .children(comp.children.iter().map(|ch|self.metric(ch))).into_any_element());
            } else if comp.style == "calendar-year" {
                comps.push(self.year_grid(comp, format!("c.{i}"), pane_width - px(56.), cx));
            } else {
                comps.push(self.comp(comp, format!("c.{i}"), cx));
            }
        }
        if comps.is_empty() && crumb.is_none() {
            comps.push(text("Здесь пока пусто.", 13., pal::MUTED).into_any_element());
        }
        if let Some(origin)=self.agenda.origin.clone().filter(|_|!mail){
            crumb=Some(Button::new("back-to-mail").ghost().small().label("‹ К письмам")
                .on_click(cx.listener(move|this,_,_,cx|{
                    this.agenda.origin=None;
                    this.load(origin.clone(),cx)
                })).into_any_element());
        }
        let workspace_tabs = if workspace { self.workspace_tabs(doc,cx) } else { None };
        let fixed_tabs = workspace_tabs.is_some();
        let header = v_flex().flex_none()
            .when(writing.is_some()||mail,|d|d.bg(c(pal::CARD)).border_b_1().border_color(c(pal::BORDER)))
            .px(px(if mail||writing.is_some(){12.}else{28.}))
            .pt(px(if writing.is_some()||mail{11.}else{18.}))
            .pb(px(10.))
            .gap(px(4.))
            .when(workspace, |d| d.px(px(32.)).pt(px(22.)).pb(px(14.)).gap(px(12.)))
            .when_some(crumb, |d, cr| d.child(cr))
            .child(
                h_flex()
                    .w_full().flex_wrap().gap(px(10.))
                    .items_center()
                    .when(!letter_head&&writing.is_none() && (reading.is_none()||!mail)&&!heading.is_empty(),|row|row.child(
                        v_flex()
                            .flex_grow(1.)
                            .flex_basis(px(if mail {78.}else{190.}))
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(text(heading, if workspace {30.} else if page_heading {26.} else {20.}, pal::TEXT)
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(page_heading, |d| d.font_family("Sema Wiki").font_weight(FontWeight::BOLD)))
                            .when(!doc.subheading.is_empty(), |d| d.child(text(&doc.subheading, 12., pal::MUTED))),
                    ))
                    .child(toolbar.when(mail&&reading.is_some()||writing.is_some(),|t|t.w_full())),
            ).when(self.capture.is_some() && task_capture::available(&self.screen),|d|d.child(self.capture_view(cx)));
        let html_letter = cfg!(target_os = "macos") && doc.components.iter().any(|c| c.style == "mail-html");
        let mut main = v_flex().flex_1().min_w(px(0.)).h_full()
            .when(mail && writing.is_none(), |d| d.bg(c(pal::READER)))
            .when(workspace, |d| d.bg(c(pal::CARD)))
            .when_some(workspace_tabs, |d,tabs| d.child(div().flex_none().px(px(24.)).pt(px(12.)).child(tabs)))
            .child(header);
        if let Some(mode)=assist_mode && self.assist.open {main=main.child(self.assist_panel(mode,cx));}
        if let Some(nav) = calendar_nav {
            main = main.child(div().px(px(28.)).pb(px(6.)).child(self.calendar_bar(doc, nav, pane_width - px(56.), cx)));
        } else if !fixed_tabs && !doc.tabs.is_empty() && doc.panel_kind != "mail" && !doc.active_tab.starts_with("mail-client:") {
            main = main.child(h_flex().px(px(24.)).pb(px(6.)).child(self.tabs(&doc.tabs, &doc.active_tab, "tab", false, cx)));
        }
        if !doc.subtabs.is_empty() {
            main = main
                .child(div().px(px(24.)).pb(px(6.)).child(self.tabs(&doc.subtabs, &doc.active_subtab, "subtab", false, cx)));
        }
        if self.screen == files_search::SCREEN && let Some(input) = &self.files_search.input {
            main = main.child(h_flex().px(px(24.)).pb(px(6.)).gap(px(6.)).items_center().max_w(px(620.))
                .child(div().flex_1().min_w(px(0.)).child(Input::new(input).aria_label("Поиск по файлам").disabled(self.busy)))
                .child(Button::new("files-find").label("Найти").disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.find_files(false, window, cx))))
                .child(Button::new("files-clear").ghost().icon(Icon::default().path("icons/x.svg"))
                    .tooltip("Очистить поиск").accessibility_label("Очистить поиск по файлам").disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.find_files(true, window, cx))))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                        this.find_files(event.keystroke.key == "escape", window, cx);
                        cx.stop_propagation();
                    }
                })));
        }
        if !doc.filters.is_empty() {
            main = main
                .child(div().px(px(24.)).pb(px(6.)).child(self.tabs(&doc.filters, &doc.active_filter, "filter", true, cx)));
        }
        let bars = self.bars(cx);
        let bars = if chat {
            main = main.child(v_flex().px(px(28.)).gap(px(6.)).children(bars));
            Vec::new()
        } else {
            bars
        };
        let timetable = calendar::start_hour(doc).is_some();
        let empty_letter = doc.panel_kind=="mail" && doc.components.iter().any(|c| c.style=="mail-empty");
        main = main.child(
            div()
                .id("content")
                .when(writing.is_some(),|d|d.p(px(12.)))
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .child(v_flex().w_full().when(writing.is_some(),|d|d.h_full().bg(c(pal::CARD)).rounded(px(12.)).border_1().border_color(c(pal::BORDER)).overflow_hidden())
                    .when(writing.is_none(),|d|d.px(px(if mail{20.}else{28.})).pt(px(if mail{16.}else{6.})).pb(px(28.)).gap(px(12.)))
                    .when(html_letter, |d| d.h_full().pb(px(10.)))
                    .when(timetable, |d| d.h_full().min_h(px(210.)))
                    .when(empty_letter,|d| d.h_full().justify_center()).children(bars).children(comps)),
        );
        if let (Some(comp), Some(input)) = (&doc.composer, &self.composer) {
            let submit = comp.submit.clone();
            let field = comp.field.clone();
            let state = input.clone();
            let mut composer = h_flex()
                    .gap(px(8.))
                    .px(px(28.))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(c(pal::BORDER));
            if let Some(attach) = chat::attachment(doc) {
                composer = composer.child(self.chat_attachment_button(attach, cx));
            }
            main = main.child(composer
                    .child(div().flex_1().min_w_0().child(Input::new(input).aria_label(s(&comp.placeholder))))
                    .child(
                        Button::new("composer-send")
                            .primary()
                            .label(s(if submit.label.is_empty() { "Отправить" } else { &submit.label }))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let v = state.read(cx).value().to_string();
                                if v.trim().is_empty() {
                                    return;
                                }
                                let mut params = HashMap::new();
                                params.insert(field.clone(), v);
                                this.run(submit.clone(), params, false, window, cx)
                            })),
                    ),
            );
        }
        if let Some(n) = &doc.notice {
            main = main.child(
                div().px(px(28.)).py(px(8.)).border_t_1().border_color(c(pal::BORDER)).child(text(&n.text, 12., pal::MUTED)),
            );
        }
        if self.centre_search.is_some() && panel && width >= px(820.) {
            return h_flex().size_full().child(self.panel(doc, cx)).child(main).into_any_element();
        }
        if local_secrets || self.centre_search.is_some() || self.dock.embedded {
            return main.into_any_element();
        }
        let mut row = h_flex().size_full().child(self.rail(doc,menu,compact,cx));
        if show_menu && workspace {row=row.child(self.workspace_navigation(doc,cx));}
        else if show_menu && let Some((old,nav))=previous && let [mini,sources,snapshot]=nav.children.as_slice() {
            row=row.child(self.planner_menu(old,mini,sources,snapshot,width,cx));
        } else if show_menu && let Some(section) = section {row=row.child(self.sidebar(doc,section,cx));}
        if doc.panel_kind == "mail" {
            use gpui_kit::component::resizable::{h_resizable,resizable_panel};
            let available=width-px(nav_width+if self.agenda.open{agenda::WIDTH}else{0.});
            let initial=if available < px(750.) {px(268.)} else if available < px(940.){px(334.)}else{px(380.)};
            let content=if let Some(editor)=&self.dock.active {
                div().size_full().min_w(px(0.)).child(editor.clone()).into_any_element()
            } else {main.w_full().into_any_element()};
            let split=h_resizable("mail-split")
                .child(resizable_panel().size(initial).size_range(px(248.)..px(620.)).child(self.mail_list(doc,show_menu,cx)))
                .child(resizable_panel().size_range(px(320.)..Pixels::MAX).child(content));
            row=row.child(div().h_full().flex_1().min_w(px(0.)).child(split));
            if self.agenda.open {row=row.child(self.agenda_view(cx));}
            return row.into_any_element();
        } else if show_menu && panel && !workspace {
            row = row.child(if let Some(w)=&doc.wiki {self.wiki_tree(doc,w,cx)}else{self.panel(doc, cx)});
        }
        row.child(main).into_any_element()
    }

    fn crumb(&self, comp: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let act = comp.actions.first().cloned();
        let label = act.as_ref().map(|a| a.label.as_str()).filter(|s| !s.is_empty())
            .unwrap_or_else(|| if comp.text.is_empty() { comp.name() } else { &comp.text });
        let mut d = h_flex()
            .id("crumb")
            .text_size(px(12.))
            .text_color(c(pal::ACCENT))
            .child(s(&format!("‹ {}",label.trim_start_matches(['‹', ' ']))));
        if let Some(a) = act {
            d = d
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.run(a.clone(), HashMap::new(), false, window, cx)));
        }
        d.into_any_element()
    }

    // ── компоненты ─────────────────────────────────────────────────────

    fn comp(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        if comp.style.starts_with("library-") {return self.project_library(comp,path,cx);}
        if comp.style=="work-board" {return self.work_board(comp,path,cx);}
        if comp.style=="mail-parts" {return self.mail_parts(comp,cx);}
        match comp.kind.as_str() {
            "button" if comp.style=="mail-images" => {
                let mut row=h_flex().w_full().gap(px(8.)).items_center().flex_wrap();
                for (i,a) in comp.actions.iter().cloned().enumerate() {
                    let hint=if a.confirm.is_empty() {
                        "Только для этого письма. Отправитель может узнать о прочтении.".to_string()
                    } else { a.confirm.clone() };
                    let label=if a.label.chars().count()>40 {
                        format!("{}…",a.label.chars().take(38).collect::<String>())
                    } else { a.label.clone() };
                    row=row.child(Button::new(eid(format!("remote-images-{i}"))).small().label(s(&label))
                        .tooltip(s(&hint))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this,_,w,cx|this.run(a.clone(),HashMap::new(),false,w,cx))));
                }
                if !comp.text.is_empty() {row=row.child(text(&comp.text,12.,pal::MUTED).min_w(px(0.)).max_w_full());}
                row.into_any_element()
            },
            "text" if comp.style=="mail-empty" => div().w_full().flex().items_center().justify_center()
                .child(text(&comp.text,20.,pal::FAINT)).into_any_element(),
            "text" if comp.style=="wiki-search" => {
                h_flex().gap(px(6.)).items_center().max_w(px(620.))
                    .when_some(self.wiki_search.as_ref(),|el, input|el.child(div().flex_1().min_w(px(0.)).child(Input::new(input))))
                    .child(Button::new("wiki-find").label("Найти")
                        .on_click(cx.listener(|this,_,_,cx|this.find_wiki(false,cx))))
                    .when(!self.wiki_query.is_empty(),|el|el.child(Button::new("wiki-clear").ghost()
                        .icon(Icon::default().path("icons/x.svg")).tooltip("Очистить поиск")
                        .on_click(cx.listener(|this,_,_,cx|this.find_wiki(true,cx)))))
                    .on_key_down(cx.listener(|this,ev:&KeyDownEvent,_,cx|{
                        if matches!(ev.keystroke.key.as_str(),"enter"|"escape") {
                            this.find_wiki(ev.keystroke.key=="escape",cx);
                            cx.stop_propagation();
                        }
                    })).into_any_element()
            },
            "text" if comp.style=="wiki-body" => div().max_w(px(760.)).py(px(8.))
                .child(gpui_kit::component::text::TextView::markdown(eid(path),comp.text.replace("![", "\\![")).selectable(true)).into_any_element(),
            #[cfg(target_os = "macos")]
            "text" if comp.style=="mail-html" => html_letter::Letter {id:"mail-reader".into(),preparing:comp.level=="inline-pending",html:if comp.level=="inline-pending"{SharedString::default()}else{self.mail_html.clone()},screen:self.screen.clone()}.into_any_element(),
            #[cfg(not(target_os = "macos"))]
            "text" if comp.style=="mail-html" => div().py(px(8.)).w_full().min_w(px(0.)).text_size(px(14.)).line_height(px(22.))
                .child(gpui_kit::component::text::TextView::html(eid(path),self.mail_html.clone()).selectable(true)).into_any_element(),
            "text" if comp.style=="mail-body" => div().bg(c(pal::CARD)).rounded(px(9.)).p(px(16.)).child(text(&comp.text,14.,pal::TEXT)
                .line_height(px(22.))).into_any_element(),
            "text" => self.text_block(comp),
            "header" => div()
                .pt(px(8.))
                .child(text(if comp.text.is_empty() { comp.name() } else { &comp.text }, 15., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .into_any_element(),
            "group" => div()
                .pt(px(8.))
                .child(
                    text(&(if comp.text.is_empty() { comp.name() } else { &comp.text }).to_uppercase(), 11., pal::FAINT)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
            "divider" => div().h(px(1.)).bg(c(pal::BORDER)).into_any_element(),
            "section" if work_board::is_work_list(comp) => self.work_list(comp, path, cx),
            "section" if task_list::group(&self.screen, comp) => self.task_group(comp, path, cx),
            "section" if comp.style == "calendar-hours" => self.hours(comp, path, cx),
            "section" if calendar::columns(comp).is_some() => self.date_grid(comp, path, false, cx),
            "section" | "shelf" | "rowgroup" => self.section(comp, path, cx),
            "row" => self.row(comp, path, cx),
            "form" => self.form(comp, path, cx),
            "button" if !comp.actions.is_empty() => h_flex().flex_wrap().gap(px(8.))
                .children(comp.actions.iter().enumerate().map(|(i,a)| self.button(a, format!("{path}.b{i}"), false, cx)))
                .into_any_element(),
            "button" => {
                let a = comp.actions.first().cloned().unwrap_or_else(|| dsl::Action {
                    label: if comp.text.is_empty() { comp.name().to_string() } else { comp.text.clone() },
                    ..Default::default()
                });
                h_flex().child(self.button(&a, format!("{path}.b"), false, cx)).into_any_element()
            }
            "step" => self.step(comp, path, cx),
            "metric" => self.metric(comp),
            "figs" | "cards" => {
                let kids = comp.children.iter().enumerate().map(|(i, ch)| {
                    if let Some(value) = comp.inline_figure(ch) {
                        h_flex()
                            .gap(px(4.))
                            .child(text(&value, 14., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                            .child(text(ch.name(), 13., pal::MUTED))
                            .into_any_element()
                    } else {
                        self.comp(ch, format!("{path}.{i}"), cx)
                    }
                });
                h_flex()
                    .gap(px(12.))
                    .flex_wrap()
                    .children(kids)
                    .children(comp.facts.iter().map(|f| self.fact(f)))
                    .into_any_element()
            }
            "alarm" => self.alarm(comp, path, cx),
            "graph" => self.memory_graph(comp.graph.as_ref(), path, cx),
            "chipset" => h_flex()
                .gap(px(6.))
                .flex_wrap()
                .children(comp.badges.iter().map(|b| capsule(&b.text, if b.level.is_empty() { &b.color } else { &b.level })))
                .into_any_element(),
            "table" => self.table(comp, path, cx),
            "bubble" => self.bubble(comp),
            "thinking" => text(
                &format!("{} {}", if comp.title.is_empty() { "Сёма думает" } else { &comp.title }, comp.meta),
                13.,
                pal::MUTED,
            )
            .italic()
            .into_any_element(),
            "toolcard" => self.section(comp, path, cx),
            "crumb" => self.crumb(comp, cx),
            other => self.unknown(other, comp),
        }
    }

    fn unknown(&self, kind: &str, comp: &dsl::Component) -> AnyElement {
        v_flex()
            .gap(px(2.))
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(pal::SUBTLE))
            .when(!comp.name().is_empty(), |d| d.child(text(comp.name(), 13., pal::TEXT)))
            .child(text(&format!("Блок «{kind}» Sema Desk пока не рисует — он виден в браузере."), 12., pal::FAINT))
            .into_any_element()
    }

    fn text_block(&self, comp: &dsl::Component) -> AnyElement {
        match comp.style.as_str() {
            "callout" => v_flex()
                .gap(px(2.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(c(pal::INFO_BG))
                .when(!comp.title.is_empty(), |d| d.child(text(&comp.title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD)))
                .child(text(&comp.text, 13., pal::TEXT))
                .into_any_element(),
            "error" => text(&comp.text, 13., pal::ALERT).into_any_element(),
            "secondary" => text(&comp.text, 13., pal::MUTED).line_height(px(19.)).into_any_element(),
            _ => text(&comp.text, 13., pal::TEXT).line_height(px(19.)).into_any_element(),
        }
    }

    fn fact(&self, f: &dsl::Prop) -> AnyElement {
        h_flex()
            .gap(px(4.))
            .when(!f.label.is_empty(), |d| d.child(text(&f.label, 12., pal::FAINT)))
            .child(text(&f.value, 12., pal::TEXT))
            .into_any_element()
    }

    fn section(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        let key = if comp.id.is_empty() { path.clone() } else { comp.id.clone() };
        let open = self.sections.get(&key).copied().unwrap_or(!comp.collapsed || comp.expanded);
        let collapsible = comp.collapsed || self.sections.contains_key(&key);
        let (bg, line) = match (comp.kind.as_str(), comp.style.as_str()) {
            ("shelf", _) => (pal::SHELF, pal::SHELF_LINE),
            (_, "danger") => (pal::ALERT_BG, pal::ALERT_BG),
            _ => (pal::CARD, pal::BORDER),
        };
        let title = comp.name().to_string();
        let mut head = h_flex().gap(px(8.)).items_center().px(px(14.)).py(px(10.));
        if !title.is_empty() {
            head = head.child(text(&title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD));
        }
        if !comp.caption.is_empty() && comp.kind != "rowgroup" {
            head = head.child(div().flex_1().min_w(px(0.)).child(text(&comp.caption, 12., pal::MUTED)));
        } else {
            head = head.child(div().flex_1());
        }
        if !comp.badge.is_empty() {
            head = head.child(capsule(&comp.badge, &comp.level));
        }
        for (i, a) in comp.actions.iter().enumerate().take(2) {
            head = head.child(self.button(a, format!("{path}.h{i}"), true, cx));
        }
        if collapsible {
            head = head.child(text(if open { "Свернуть" } else { "Показать" }, 12., pal::ACCENT));
        }
        let head = if collapsible {
            let k = key.clone();
            head.id(eid(format!("{path}.head")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let now = this.sections.get(&k).copied();
                    let was = now.unwrap_or(false);
                    this.sections.insert(k.clone(), !was);
                    cx.notify();
                }))
                .into_any_element()
        } else {
            head.into_any_element()
        };
        let show_head = !title.is_empty() || collapsible || !comp.actions.is_empty();
        let mut card = v_flex().rounded(px(10.)).bg(c(bg)).border_1().border_color(c(line)).overflow_hidden();
        if show_head {
            card = card.child(head);
        }
        if open {
            if !comp.subtitle.is_empty() && !comp.title.is_empty() {
                card = card.child(div().px(px(14.)).pb(px(8.)).child(text(&comp.subtitle, 12., pal::MUTED)));
            }
            if !comp.text.is_empty() {
                card = card.child(div().px(px(14.)).pb(px(10.)).child(text(&comp.text, 13., pal::TEXT)));
            }
            if comp.children.is_empty() && !comp.lazy.is_empty() {
                card = card.child(
                    div()
                        .px(px(14.))
                        .pb(px(12.))
                        .child(text("Этот раздел Sema Desk пока открывает только в браузере.", 12., pal::FAINT)),
                );
            }
            for (i, ch) in comp.children.iter().enumerate() {
                let el = self.comp(ch, format!("{path}.{i}"), cx);
                let wrapped = if ch.kind == "row" {
                    div().border_t_1().border_color(c(pal::SUBTLE)).child(el)
                } else {
                    div().px(px(14.)).py(px(8.)).child(el)
                };
                card = card.child(wrapped);
            }
        }
        card.into_any_element()
    }

    fn row(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        if task_list::screen(&self.screen) && let Some(item) = self.task_item(comp, &path, cx) {
            return item;
        }
        let toggle = comp.actions.iter().find(|a| a.label == "toggle").cloned();
        let goto = comp
            .actions
            .iter()
            .find(|a| a.action == "$goto" && a.style != "primary" && a.label != "toggle")
            .cloned();
        let buttons: Vec<dsl::Action> = comp
            .actions
            .iter()
            .filter(|a| a.label != "toggle" && Some(*a) != goto.as_ref())
            .take(3)
            .cloned()
            .collect();
        let mut lead: Option<AnyElement> = None;
        if !comp.avatar.is_empty() {
            lead = Some(
                div()
                    .flex_none()
                    .size(px(28.))
                    .rounded_full()
                    .bg(appearance::solid(pal::FAINT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(text(&comp.avatar, 12., pal::CARD))
                    .into_any_element(),
            );
        } else if let Some(col) = level_color(if comp.level.is_empty() { &comp.dot } else { &comp.level }) {
            lead = Some(dot(col).into_any_element());
        }
        let name = comp.name();
        let mut body = v_flex().flex_1().min_w(px(0.)).gap(px(2.));
        if !name.is_empty() {
            body = body.child(text(name, 13., pal::TEXT).font_weight(FontWeight::MEDIUM));
        }
        if !comp.title.is_empty() && !comp.subtitle.is_empty() {
            let shown = buttons.iter().any(|a| a.action == crate::api::PROJECT_SECRET_REVEAL
                && self.project_secret_display.shows(&a.target));
            let subtitle = if shown { "Показано временно" } else { &comp.subtitle };
            body = body.child(text(subtitle, 12., pal::MUTED));
        }
        if !comp.caption.is_empty() {
            body = body.child(text(&comp.caption, 12., pal::MUTED));
        }
        if !comp.text.is_empty() {
            body = body.child(text(&comp.text, 13., pal::TEXT));
        }
        if !comp.meta.is_empty() {
            body = body.child(text(&comp.meta, 12., pal::FAINT));
        }
        if !comp.facts.is_empty() {
            body = body.child(h_flex().gap(px(14.)).flex_wrap().children(comp.facts.iter().map(|f| self.fact(f))));
        }
        if let Some(p) = comp.progress {
            let share = (p / 100.).clamp(0., 1.) as f32;
            body = body.child(
                div().mt(px(4.)).h(px(4.)).w(px(160.)).rounded(px(2.)).bg(c(pal::SURFACE)).child(
                    div().h_full().w(px(160. * share)).rounded(px(2.)).bg(appearance::solid(pal::ACCENT)),
                ),
            );
        }
        let mut row = h_flex().gap(px(12.)).items_center().px(px(14.)).py(px(9.)).w_full();
        if comp.style == "empty" {
            row = row.py(px(16.));
        }
        if let Some(l) = lead {
            row = row.child(l);
        }
        row = row.child(body);
        if !comp.badge.is_empty() {
            row = row.child(capsule(&comp.badge, &comp.level));
        }
        for b in comp.badges.iter().take(2) {
            row = row.child(capsule(&b.text, if b.level.is_empty() { &b.color } else { &b.level }));
        }
        if !comp.selects.is_empty() {
            let mut controls = h_flex().flex_wrap().justify_end().max_w(relative(0.52)).min_w(px(0.)).gap(px(5.));
            for (i, sel) in comp.selects.iter().enumerate() {
                controls = controls.child(self.inline_select(sel, format!("{path}.s{i}"), cx));
            }
            row = row.child(controls);
        }
        for (i, a) in buttons.iter().enumerate() {
            row = row.child(self.button(a, format!("{path}.a{i}"), true, cx));
        }
        if !comp.toggle.is_empty() {
            let on = comp.toggle == "on";
            let act = toggle.clone();
            row = row.child(Switch::new(eid(format!("{path}.t"))).checked(on).on_click(cx.listener(
                move |this, _: &bool, window, cx| {
                    if let Some(a) = act.clone() {
                        this.run(a, HashMap::new(), false, window, cx);
                    }
                },
            )));
        }
        if let Some(g) = goto {
            row = row.child(text("›", 16., pal::FAINT));
            return row
                .id(eid(format!("{path}.row")))
                .cursor_pointer()
                .hover(|st| st.bg(c(pal::BG)))
                .on_click(cx.listener(move |this, _, window, cx| this.run(g.clone(), HashMap::new(), false, window, cx)))
                .into_any_element();
        }
        row.into_any_element()
    }

    /// Узкое поле никогда не отдаёт место заголовка длинным названиям моделей.
    fn inline_select(&self, sel: &dsl::Select, path: String, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let options = if sel.options_ref.is_empty() {
            sel.options.clone()
        } else {
            self.doc.as_ref().and_then(|d| d.option_sets.get(&sel.options_ref)).cloned().unwrap_or_default()
        };
        let mut row = h_flex().gap(px(4.)).items_center().min_w(px(0.)).max_w_full();
        if !sel.label.is_empty() {
            row = row.child(text(&sel.label, 12., pal::FAINT).flex_none());
        }
        if matches!(sel.action.action.as_str(),"set_role_model"|"set_role_spare"|"save_embed_model"|"set_image_model"|"choose_vector_connection"|"choose_image_connection"|"set_default_spare"|"set_decision_model") || sel.options_ref=="модели" {
            return self.model_picker(sel,options,path,cx)
        }
        let value=sel.value.clone();
        let description=roles::select_label(&value,&sel.action.action);
        let label=description.split_once(" · ").map_or(description.as_str(),|v|v.0);
        let accessibility = if sel.label.is_empty() { description.clone() } else { format!("{} · {description}", sel.label) };
        let scope = (sel.action.action == memory_graph::EYES_ACTION
            || chat::control_label(&sel.action.action).is_some()).then(|| self.screen.clone());
        let desk=cx.weak_entity();
        let select = sel.clone();
        let button=Button::new(eid(path)).small().outline()
            .min_w(px(0.)).max_w_full()
            .child(text(label, 12., pal::TEXT).min_w(px(0.)).truncate())
            .child(Icon::default().path("icons/chevron-down.svg").size(px(13.)).flex_none())
            .tooltip(s(&description)).accessibility_label(s(&accessibility))
            .disabled(self.busy || options.is_empty())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                menu = menu.max_w(px(540.)).max_h(px(320.)).scrollable(true);
                for option in &options {
                    let desk = desk.clone();
                    let scope = scope.clone();
                    let (action, params) = select.choice(option);
                    let current = *option == value;
                    menu = menu.item(PopupMenuItem::new(s(&roles::select_label(option, &action.action))).checked(current)
                        .disabled(current && scope.is_some())
                        .on_click(move |_,win,cx| {
                            let _=desk.update(cx, |this,cx| {
                                if scope.as_deref().is_some_and(|screen| {
                                    screen != this.screen || this.busy || !this.visible.get()
                                }) {
                                    return;
                                }
                                this.run(action.clone(), params.clone(), false, win, cx);
                            });
                        }));
                }
                menu
            });
        row.child(button).into_any_element()
    }

    fn form(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        if comp.id=="signature-editor"{return self.signature_editor(comp,cx);}
        if comp.id=="mail-editor"{return self.letter_form(comp,cx);}
        let form = form_key(comp, &path);
        // В боковой панели и в рабочей области рядом с ней поле занимает
        // всю строку. Иначе колонка подписи отнимает у ввода 300 пикселей.
        let event=form=="calendar-event";
        let task = form == "personal-task";
        let project = form == "new-project";
        let add_signal = "personal-task/add-signal";
        let show_signal = self.more.contains(add_signal) || comp.fields.iter().any(|f|
            matches!(f.name.as_str(),"signal_time"|"signal_event"|"signal_minutes"|"signal_date") && !f.value.is_empty());
        let rows = event || form_in_rows(&comp.style, self.centre_open, self.centre_search.is_some());
        let show_more = self.more.contains(&form);
        let hidden_field = |f:&dsl::Field| f.more && !(event && matches!(f.name.as_str(),"attendees"|"notify"));
        let hidden = comp.fields.iter().filter(|f| hidden_field(f)).count();
        let mut col = v_flex().gap(px(if task || project {16.} else {12.}));
        if !comp.title.is_empty() {
            col = col.child(text(&comp.title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD));
        }
        for f in comp.fields.iter().filter(|f| f.kind != "hidden" && (!hidden_field(f) || show_more)) {
            if task && f.name.starts_with("signal_") && !show_signal {
                if f.name == "signal_date" {
                    col = col.child(h_flex().child(Button::new("task-add-signal").ghost()
                        .icon(Icon::default().path("icons/bell.svg").size(px(16.)))
                        .label("Добавить напоминание")
                        .on_click(cx.listener(move |this,_,_,cx| {
                            this.more.insert(add_signal.to_owned());
                            cx.notify();
                        }))));
                }
                continue;
            }
            if form.starts_with("mail-sync-") && f.name == "minutes"
                && self.values.get(&Self::field_key(&form, "mode")).map(String::as_str) != Some("timer")
            {
                continue;
            }
            if form == "connect"
                && matches!(f.name.as_str(), "provider_label" | "base_url" | "custom_model")
                && self.values.get("connect/provider").map(String::as_str) != Some("Свой адрес")
            {
                continue;
            }
            if form == "calendar-event" {
                if matches!(f.name.as_str(), "start_time" | "end_time") { continue; }
                if let Some(row) = self.event_row(&form, f, cx) {
                    col = col.child(row);
                    continue;
                }
            }
            let control = self.control(&form, f, cx);
            if event && f.kind=="toggle" {
                col=col.child(h_flex().gap(px(12.)).items_center().border_b_1().border_color(c(pal::SUBTLE)).pb(px(10.))
                    .child(control).child(text(&f.label,13.,pal::TEXT).min_w(px(0.)).flex_1()));
                continue;
            }
            let control = if event && f.name=="attendees" {
                v_flex().gap(px(4.)).max_w(px(420.)).child(control).children(self.people_menu("calendar-event/attendees",cx)).into_any_element()
            } else {control};
            let label = v_flex()
                .gap(px(2.))
                .child(h_flex().items_center().gap(px(7.))
                    .when_some((form=="calendar-colors").then(||planner::color_sample(&f.name)).flatten(),|d,color|d.child(dot(color)))
                    .child(text(&f.label, if task || project {15.} else {13.}, pal::TEXT).when(task || project, |d|d.font_weight(FontWeight::SEMIBOLD))))
                .when(!f.hint.is_empty(), |d| d.child(text(&f.hint, 12., pal::MUTED)));
            col = col.child(if rows {
                h_flex()
                    .gap(px(16.))
                    .items_start()
                    .py(px(4.))
                    .when(event,|d|d.border_b_1().border_color(c(pal::SUBTLE)).pb(px(10.)))
                    .child(div().w(px(if event{138.}else{300.})).flex_none().child(label))
                    .child(div().flex_1().min_w(px(0.)).child(control))
                    .into_any_element()
            } else {
                v_flex().gap(px(6.)).child(label).child(control).into_any_element()
            });
        }
        if hidden > 0 && !show_more {
            let f = form.clone();
            col = col.child(
                div()
                    .id(eid(format!("{path}.more")))
                    .cursor_pointer()
                    .child(text(&format!("Ещё полей: {hidden}"), 12., pal::ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.more.insert(f.clone());
                        cx.notify();
                    })),
            );
        }
        let submit = comp.submit.clone().unwrap_or_else(|| dsl::Action {
            action: String::new(),
            label: "Сохранить".into(),
            style: "primary".into(),
            ..Default::default()
        });
        let mut buttons = h_flex().flex_wrap().gap(px(8.));
        for (i,submit) in std::iter::once(submit).chain(comp.actions.iter().cloned()).enumerate() {
            if submit.action.is_empty() {continue;}
            let fields = comp.fields.clone();
            let f = form.clone();
            let mut b = Button::new(eid(format!("{path}.submit{i}")))
                .label(s(if submit.label.is_empty() { "Сохранить" } else { &submit.label }))
                .when(comp.actions.is_empty() || submit.style=="primary", |b| b.primary());
            if submit.style == "destructive" {
                b = b.danger();
            }
            buttons = buttons.child(b.disabled(self.busy).on_click(cx.listener(move |this, _, window, cx| {
                let params = if matches!(submit.action.as_str(),
                    "$goto" | crate::api::PROJECT_SECRET_REVEAL | crate::api::PROJECT_SECRET_EDIT_VALUE) {
                    HashMap::new()
                } else {
                    this.collect(&f, &fields, cx)
                };
                this.run(submit.clone(), params, false, window, cx)
            })));
        }
        col = col.child(buttons);
        if task || project {
            return col.w_full().max_w(px(840.)).py(px(8.)).into_any_element();
        }
        div().p(px(if event{18.}else{14.})).rounded(px(if event{12.}else{10.})).bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER)).child(col).into_any_element()
    }

    fn control(&self, form: &str, f: &dsl::Field, cx: &mut Context<Self>) -> AnyElement {
        let key = Self::field_key(form, &f.name);
        match f.kind.as_str() {
            "project_fields" if form=="new-project" => self.extra_editor(cx),
            "picker" if form=="new-project" && f.name=="meeting_color" => self.project_color(f,key,cx),
            "picker" if form=="calendar-colors" && f.name=="new_color" => {
                let mut row=h_flex().flex_wrap().gap(px(5.)).max_w(px(430.));
                for code in &f.options{
                    let Some(rgb)=planner::color_sample(code) else {continue};
                    let selected=self.values.get(&key)==Some(code);
                    let (key,value)=(key.clone(),code.clone());
                    row=row.child(Button::new(eid(format!("palette-{code}"))).ghost().size(px(30.)).p(px(3.)).rounded_full()
                        .when(selected,|b|b.border_2().border_color(c(pal::TEXT)))
                        .child(div().size(px(21.)).rounded_full().bg(gpui_kit::rgb(rgb)))
                        .tooltip(s(code)).accessibility_label(s(code))
                        .on_click(cx.listener(move|this,_,_,cx|{this.values.insert(key.clone(),if selected{String::new()}else{value.clone()});cx.notify()})));
                }
                row.into_any_element()
            }
            "date" if self.dates.contains_key(&key) => self.date_control(&key),
            "time" => self.time_control(&key, &f.label, cx),
            "file" if f.name == "desk_files" => self.attachment_field(cx),
            "toggle" => {
                let on = matches!(self.values.get(&key).map(String::as_str), Some("true" | "on" | "1"));
                let k = key.clone();
                Switch::new(eid(format!("f-{key}")))
                    .checked(on)
                    .on_click(cx.listener(move |this, v: &bool, _, cx| {
                        this.values.insert(k.clone(), v.to_string());
                        cx.notify();
                    }))
                    .into_any_element()
            }
            "segments" | "picker" | "chips" => {
                let current = self.values.get(&key).cloned().unwrap_or_default();
                let mut row = h_flex().gap(px(4.)).flex_wrap();
                for (i, o) in f.options.iter().enumerate() {
                    let label = f.option_labels.get(i).filter(|l| !l.is_empty()).unwrap_or(o);
                    let on = *o == current;
                    let off = f.disabled.contains(o);
                    let k = key.clone();
                    let val = o.clone();
                    let mut b = Button::new(eid(format!("f-{key}-{i}"))).when(!matches!(form,"personal-task"|"new-project"), |b|b.small()).label(s(label));
                    b = if on { b.primary() } else { b.outline() };
                    row = row.child(b.disabled(off).on_click(cx.listener(move |this, _, _, cx| {
                        this.values.insert(k.clone(), val.clone());
                        cx.notify();
                    })));
                }
                row.into_any_element()
            }
            "checks" => {
                let mut row = h_flex().gap(px(4.)).flex_wrap();
                for (i, o) in f.options.iter().enumerate() {
                    let k = format!("{key}.{o}");
                    let on = self.values.get(&k).map(|v| v == "true").unwrap_or(false);
                    let label = f.option_labels.get(i).filter(|l| !l.is_empty()).unwrap_or(o);
                    let mut b = Button::new(eid(format!("f-{key}-{i}"))).when(!matches!(form,"personal-task"|"new-project"), |b|b.small()).label(s(label));
                    b = if on { b.primary() } else { b.outline() };
                    row = row.child(b.on_click(cx.listener(move |this, _, _, cx| {
                        let was = this.values.get(&k).map(|v| v == "true").unwrap_or(false);
                        this.values.insert(k.clone(), (!was).to_string());
                        cx.notify();
                    })));
                }
                row.into_any_element()
            }
            "timespan" => {
                let mut row = h_flex().gap(px(8.)).items_center().flex_wrap();
                for (n, suffix, tip) in [("с", "_from", "Выбрать начало"), ("до", "_to", "Выбрать окончание")] {
                    row = row.child(h_flex().items_center().gap(px(6.)).child(text(n, 12., pal::MUTED))
                        .child(self.time_control(&format!("{key}{suffix}"), tip, cx)));
                }
                row.into_any_element()
            }
            "secure_multiline" if self.project_secret_display.note_hidden => {
                text("Текст скрыт. Откройте текущее значение, чтобы продолжить редактирование.", 13., pal::MUTED)
                    .into_any_element()
            }
            "secure_multiline" => match self.areas.get(&key) {
                Some(input) => div().w_full().child(Textarea::new(input)).into_any_element(),
                None => div().into_any_element(),
            },
            "textarea" => match self.areas.get(&key) {
                Some(input) => div().w_full().child(Textarea::new(input)).into_any_element(),
                None => text(&f.value,13.,pal::TEXT).into_any_element(),
            },
            _ => match self.inputs.get(&key) {
                Some(input) => h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(div().flex_1().when(!matches!(form,"personal-task"|"new-project"),|d|d.max_w(px(420.))).child(Input::new(input)))
                    .when(!f.unit.is_empty(), |d| d.child(text(&f.unit, 12., pal::MUTED)))
                    .into_any_element(),
                None => text(&f.value, 13., pal::MUTED).into_any_element(),
            },
        }
    }

    fn step(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        let open = comp.style == "open";
        let done = comp.style == "done";
        let (bg, fg) = if done {
            (pal::OK_BG, pal::OK)
        } else if open {
            (pal::ACCENT, pal::CARD)
        } else {
            (pal::SURFACE, pal::MUTED)
        };
        let badge = div()
            .flex_none()
            .size(px(24.))
            .rounded_full()
            .bg(c(bg))
            .flex()
            .items_center()
            .justify_center()
            .child(text(if done { "✓" } else { &comp.text }, 12., fg).font_weight(FontWeight::SEMIBOLD));
        let mut card = v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(c(if open { pal::CARD } else { pal::BG }))
            .border_1()
            .border_color(c(pal::BORDER))
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(badge)
                    .child(
                        v_flex()
                            .child(text(comp.name(), 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                            .when(!comp.caption.is_empty(), |d| d.child(text(&comp.caption, 12., pal::MUTED))),
                    ),
            );
        if open {
            for (i, ch) in comp.children.iter().enumerate() {
                card = card.child(self.comp(ch, format!("{path}.{i}"), cx));
            }
        }
        card.into_any_element()
    }

    fn metric(&self, comp: &dsl::Component) -> AnyElement {
        let stripe = level_color(&comp.level).unwrap_or(pal::BORDER);
        let value = if comp.text.is_empty() { &comp.badge } else { &comp.text };
        h_flex()
            .min_w(px(0.)).w_full().items_stretch()
            .rounded(px(10.))
            .bg(c(pal::CARD))
            .border_1()
            .border_color(c(pal::BORDER))
            .overflow_hidden()
            .child(div().w(px(3.)).flex_none().bg(c(stripe)))
            .child(
                v_flex().flex_1().min_w(px(0.))
                    .p(px(12.))
                    .gap(px(2.))
                    .child(text(comp.name(), 12., pal::MUTED))
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .items_end()
                            .child(text(value, 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                            .when(!comp.unit.is_empty(), |d| d.child(text(&comp.unit, 12., pal::MUTED))),
                    )
                    .when(!comp.caption.is_empty(), |d| d.child(text(&comp.caption, 12., pal::FAINT))),
            )
            .into_any_element()
    }

    fn alarm(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        let level = if comp.level.is_empty() { "alert" } else { &comp.level };
        let mut row = h_flex()
            .gap(px(12.))
            .items_center()
            .p(px(12.))
            .rounded(px(10.))
            .bg(c(level_bg(level)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(text(comp.name(), 13., level_color(level).unwrap_or(pal::ALERT)).font_weight(FontWeight::SEMIBOLD))
                    .when(!comp.text.is_empty(), |d| d.child(text(&comp.text, 13., pal::TEXT)))
                    .when(!comp.caption.is_empty(), |d| d.child(text(&comp.caption, 12., pal::MUTED))),
            );
        for (i, a) in comp.actions.iter().enumerate().take(2) {
            row = row.child(self.button(a, format!("{path}.a{i}"), true, cx));
        }
        row.into_any_element()
    }

    fn table(&self, comp: &dsl::Component, path: String, cx: &mut Context<Self>) -> AnyElement {
        let column=|i:usize|{
            let d=div().min_w(px(0.));
            match (comp.id.as_str(),i) {
                ("roles-table",3)=>d.w(px(92.)).flex_none(),
                ("roles-table",4)=>d.w(relative(0.15)).flex_none(),
                ("desk-api",0)=>d.w(relative(0.36)).flex_none(),
                _=>d.flex_1(),
            }
        };
        let mut t = v_flex().rounded(px(10.)).bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER)).overflow_hidden();
        if !comp.title.is_empty() {
            t = t.child(div().px(px(14.)).py(px(10.)).child(text(&comp.title, 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD)));
        }
        if !comp.columns.is_empty() {
            t = t.child(
                h_flex()
                    .px(px(14.))
                    .py(px(6.))
                    .gap(px(12.))
                    .bg(c(pal::BG))
                    .children(comp.columns.iter().enumerate().map(|(i,col)| column(i).child(text(col, 11., pal::FAINT)))),
            );
        }
        for (i, ch) in comp.children.iter().enumerate() {
            if ch.cells.is_empty() {
                t = t.child(div().border_t_1().border_color(c(pal::SUBTLE)).child(self.comp(ch, format!("{path}.{i}"), cx)));
                continue;
            }
            let mut r = h_flex().px(px(14.)).py(px(8.)).gap(px(12.)).border_t_1().border_color(c(pal::SUBTLE));
            let title=if comp.id=="roles-table" { self.role_title(ch,&format!("{path}.{i}"),cx) }
                else {text(ch.name(),13.,pal::TEXT).into_any_element()};
            r = r.child(column(0).child(title));
            for (j, cell) in ch.cells.iter().enumerate() {
                let v = if let Some(sel) = &cell.select {
                    self.inline_select(sel, format!("{path}.{i}.{j}"), cx)
                } else if !cell.action.action.is_empty() {
                    self.button(&cell.action,format!("{path}.{i}.{j}.go"),true,cx)
                } else {
                    text(if cell.text.is_empty() { &cell.state } else { &cell.text }, 13., level_color(&cell.level).unwrap_or(pal::TEXT))
                        .into_any_element()
                };
                r = r.child(column(j+1).overflow_hidden().child(v));
            }
            t = t.child(r);
        }
        t.into_any_element()
    }

    fn bubble(&self, comp: &dsl::Component) -> AnyElement {
        let mine = comp.role == "user";
        let bubble = v_flex()
            .max_w(px(620.))
            .gap(px(4.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(c(if mine { pal::ACCENT_BG } else { pal::CARD }))
            .border_1()
            .border_color(c(if mine { pal::ACCENT_BG } else { pal::BORDER }))
            .child(text(&comp.text, 13., pal::TEXT).line_height(px(19.)))
            .when(!comp.meta.is_empty(), |d| d.child(text(&comp.meta, 11., pal::FAINT)));
        let row = h_flex().w_full();
        if mine { row.justify_end().child(bubble) } else { row.child(bubble) }.into_any_element()
    }
}

fn metric_columns(width: Pixels, count: usize) -> u16 {
    // At least 200 px per card. Avoid a 4+1 layout for the five health cards.
    let fit = ((f32::from(width) + 12.) / 212.).floor() as usize;
    let cols = fit.max(1).min(count.max(1));
    if cols > 3 && count % cols == 1 { (cols - 1) as u16 } else { cols as u16 }
}

#[cfg(test)]
mod metric_tests {
#[test]
fn health_cards_share_the_available_width() {
    for (width, expected) in [(380.,1),(530.,2),(890.,3),(1160.,5)] {
        assert_eq!(super::metric_columns(super::px(width),5),expected);
    }
}
}

fn nav_icon(id: &str) -> Option<&'static str> {
    match id {
        "inbox" => Some("icons/mail.svg"),
        "calendar" => Some("icons/calendar.svg"),
        "tasks:personal~wiki" => Some("icons/book-open.svg"),
        "tasks:personal" => Some("icons/list-checks.svg"),
        "tasks" => Some("icons/clock.svg"),
        "mail-client:folders" => Some("icons/folder.svg"),
        _ if id.starts_with("mail-client:folder~") => Some("icons/folder.svg"),
        "mail-client:drafts" => Some("icons/file.svg"),
        "mail-client:sent" => Some("icons/send.svg"),
        _ if id.starts_with("inbox@") => Some("icons/inbox.svg"),
        _ => None,
    }
}

// Перемещаем только выданные сервером пункты. Уведомления остаются
// доступны внизу полосы даже при прокрутке длинного списка ящиков.
fn is_workspace(doc: &dsl::Document) -> bool {
    doc.active == "tasks:personal~wiki" || doc.screen == "tasks:personal"
        || doc.screen.starts_with("tasks:personal~") || doc.screen.starts_with("tasks:personal@")
}

fn sidebar_order(screens: &[dsl::Screen]) -> (Option<&dsl::Screen>, Vec<&dsl::Screen>) {
    let bell = screens.iter().find(|s| s.id == "notifications");
    let mut list: Vec<_> = screens.iter().filter(|s| s.id != "notifications").collect();
    list.sort_by_key(|s| match s.id.as_str() {
        "inbox" => 0, "calendar" => 1, "tasks:personal" | "tasks:personal~wiki" => 2,
        _ if s.pinned => 3, _ => 4,
    });
    (bell, list)
}

fn has_settings(screens: &[dsl::Screen]) -> bool {
    screens.iter().any(|scr| scr.id == "settings" || contains_screen(scr, "settings"))
}

fn form_in_rows(style: &str, panel_open: bool, inside_panel: bool) -> bool {
    style == "rows" && !panel_open && !inside_panel
}

#[cfg(test)]
mod centre_tests {
    use super::{Fetched, confirmed_screen_change, dsl, form_in_rows, has_settings, sidebar_order};

    #[test]
    fn draft_cleanup_requires_a_confirmed_screen_change() {
        let current = "settings:agents";
        let failed = Err(anyhow::anyhow!("timeout"));
        let unchanged = Ok(Fetched::Same);
        let redirected_back = Ok(Fetched::Changed(dsl::Document { screen: current.into(), ..Default::default() }, None));
        for reply in [failed, unchanged, redirected_back] {
            assert_eq!(confirmed_screen_change(&reply, "settings", current), None);
        }
        let accepted = Ok(Fetched::Changed(dsl::Document { screen: "settings:models".into(), ..Default::default() }, None));
        assert_eq!(confirmed_screen_change(&accepted, "settings", current), Some("settings:models"));
        let unnamed = Ok(Fetched::Changed(dsl::Document::default(), None));
        assert_eq!(confirmed_screen_change(&unnamed, "settings", current), Some("settings"));
    }

    #[test]
    fn bell_is_unique_and_keeps_server_count() {
        let screens = ["ask", "notifications", "inbox", "calendar", "files", "tasks:personal"].map(|id|
            dsl::Screen {id: id.into(), badge: "171".into(), ..Default::default()});
        let (bell, ordered) = sidebar_order(&screens);
        assert_eq!(bell.unwrap().badge, "171");
        assert_eq!(ordered.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["inbox","calendar","tasks:personal","ask","files"]);
        assert!(sidebar_order(&screens[..1]).0.is_none());
    }

    #[test]
    fn form_label_stacks_on_both_sides_of_the_settings_divider() {
        assert!(form_in_rows("rows", false, false));
        assert!(!form_in_rows("rows", true, false));
        assert!(!form_in_rows("rows", false, true));
        assert!(!form_in_rows("stack", false, false));
    }

    #[test]
    fn settings_entry_recognizes_top_level_and_nested_screens() {
        let settings = dsl::Screen { id: "settings".into(), ..Default::default() };
        assert!(has_settings(std::slice::from_ref(&settings)));
        assert!(has_settings(&[dsl::Screen { children: vec![settings], ..Default::default() }]));
        assert!(!has_settings(&[dsl::Screen { id: "tasks".into(), ..Default::default() }]));
    }
}

fn contains_screen(scr: &dsl::Screen, id: &str) -> bool {
    scr.children.iter().any(|ch| ch.id == id || contains_screen(ch, id))
}

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.short_nav = window.viewport_size().height < px(710.);
        if let Some(pane) = self.local_secrets_pane(window.viewport_size().width, cx) {
            return div().id("desk-workspace").relative().size_full().bg(c(pal::BG)).text_color(c(pal::TEXT)).child(pane);
        }
        self.animate_code(window);
        if self.visible.get() && let Some(screen) = self.memory_load_on_show.take() {
            self.load(screen, cx);
        }
        if std::mem::take(&mut self.centre_requested) {
            self.show_centre(window, cx);
        }
        self.ensure_inputs(window, cx);
        self.ensure_openspec_input(window, cx);
        let draw_menu = self.draw_menu_overlay(window, cx);
        let diagram_action = self.diagram_action_overlay(cx);
        if matches!(self.phase, Phase::Ready) && let Some(diagram) = self.fullscreen_draw(window, cx) {
            return div().id("desk-workspace").relative().size_full().bg(c(pal::BG)).text_color(c(pal::TEXT))
                .child(diagram).children(diagram_action).children(draw_menu);
        }
        let body = match &self.phase {
            Phase::Starting(msg) => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(text("Сёма", 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .child(text(msg, 13., pal::MUTED))
                .into_any_element(),
            Phase::Failed(msg) => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .px(px(48.))
                .child(text("Сёма не запустился", 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .child(div().max_w(px(720.)).child(text(msg, 13., pal::MUTED)))
                .child(
                    Button::new("retry")
                        .primary()
                        .label("Попробовать снова")
                        .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                )
                .into_any_element(),
            Phase::MissingKey => self.missing_key(cx),
            Phase::Ready => match self.doc.clone() {
                Some(doc) => self.ready(&doc, window.viewport_size().width, cx),
                None => v_flex()
                    .when(self.dock.embedded && !self.busy,|view|view.child(self.editor_tools(cx)))
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(text(if self.error.is_some() { "Экран не открылся" } else { "Открываю…" }, 13., pal::MUTED))
                    .when_some(self.error.clone(), |d, e: String| d.child(text(&e, 12., pal::ALERT)))
                    .into_any_element(),
            },
        };
        let body = if let Some(child) = self.centre.as_ref().filter(|_| self.centre_open) {
            let panel = self.centre_view(child, cx);
            if window.viewport_size().width < px(1650.) {
                // На узком экране меняется рабочая область, навигация остаётся.
                let mut row = h_flex().size_full();
                if let Some(doc) = self.doc.as_ref() {
                    row = row.child(self.rail(doc, None, false, cx));
                }
                row.child(div().flex_1().min_w_0().h_full().child(panel)).into_any_element()
            } else {
                h_flex().size_full().child(div().flex_1().min_w(px(0.)).h_full().child(body))
                    .child(div().flex_none().w(px(768.)).h_full().child(panel)).into_any_element()
            }
        } else {
            body
        };
        let rail_needed = !self.dock.embedded && self.centre_search.is_none()
            && self.client.as_ref().and_then(Client::secret_scope).is_none()
            && (self.doc.is_none() || !matches!(self.phase, Phase::Ready));
        let body = if rail_needed {
            h_flex().size_full().child(self.space_only_rail(cx))
                .child(div().flex_1().min_w_0().h_full().child(body)).into_any_element()
        } else { body };
        let workspace=!self.openspec.open && !self.code.open && !self.centre_open && !self.dock.embedded && self.centre_search.is_none()
            && self.doc.as_ref().is_some_and(|doc|doc.panel_kind=="mail" || calendar::navigation(doc).is_some());
        if workspace && window.focused(cx).is_none(){window.focus(&self.workspace_focus,cx);}
        div().id("desk-workspace").relative().size_full().bg(c(pal::BG)).text_color(c(pal::TEXT))
            .when(workspace || self.dock.embedded || self.doc.as_ref().is_some_and(|d|d.active=="calendar"),|d|d.font_family("Golos Text"))
            .when(workspace,|d|d.track_focus(&self.workspace_focus)
                .on_key_down(cx.listener(Self::workspace_key))).child(body).children(diagram_action).children(draw_menu)

    }
}

#[cfg(test)]
mod tests {
    // Не `super::*`: вместе с gpui_kit пришёл бы его `test`, и `#[test]`
    // стал бы чужим макросом.
    use super::{about_text, check_say, update_lines, CheckSay, UpdAct, UpdateMenu};

    #[test]
    fn menu_always_offers_check() {
        let lines = update_lines(&UpdateMenu::default());
        assert_eq!(lines, vec![("Проверить обновления…".into(), UpdAct::Check)]);
    }

    #[test]
    fn menu_offers_install_for_newer_release() {
        let st = UpdateMenu { version: Some("1.0.7".into()), installable: true, ..Default::default() };
        let lines = update_lines(&st);
        assert_eq!(lines[0].1, UpdAct::Check);
        assert_eq!(lines[1], ("Обновить до 1.0.7 и перезапустить".into(), UpdAct::Install));
    }

    #[test]
    fn menu_without_self_install_opens_page() {
        let st = UpdateMenu { version: Some("1.0.7".into()), ..Default::default() };
        assert_eq!(update_lines(&st)[1], ("Открыть страницу выпуска 1.0.7".into(), UpdAct::Install));
    }

    #[test]
    fn checking_is_disabled_and_installation_only_reopens_progress() {
        let checking = UpdateMenu { checking: true, ..Default::default() };
        assert_eq!(update_lines(&checking), vec![("Проверяю обновления…".into(), UpdAct::Info)]);
        let busy = UpdateMenu { version: Some("1.0.7".into()), installable: true, busy: true, ..Default::default() };
        let lines = update_lines(&busy);
        assert_eq!(lines, vec![("Показать ход обновления…".into(), UpdAct::Progress)]);
    }

    #[test]
    fn manual_check_says_result_in_words() {
        let say = |f| check_say(&f, "1.0.6", false);
        assert!(matches!(say(Ok(Some(("1.0.7".into(), true)))), CheckSay::Install { ref message, .. } if message == "Есть Sema Desk 1.0.7"));
        assert!(matches!(say(Ok(None)), CheckSay::Latest { ref detail, .. } if detail == "Sema Desk 1.0.6."));
        assert!(matches!(say(Err("GitHub не ответил: io: timed out".into())),
            CheckSay::Failed { ref detail, .. } if detail == "GitHub не ответил. Попробуйте позже."));
    }

    #[test]
    fn translocated_app_is_asked_to_move() {
        match check_say(&Ok(Some(("1.0.7".into(), false))), "1.0.6", true) {
            CheckSay::Page { detail, .. } => assert!(detail.contains("в «Программы»"), "{detail}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn about_names_both_versions() {
        let t = about_text("1.0.7", "1.0.212");
        assert!(t.starts_with("Sema Desk 1.0.7\nSema Server 1.0.212\n"), "{t}");
    }
}
