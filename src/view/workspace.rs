//! Одно окно, отдельные сущности экрана и черновики для каждого пространства.

use super::*;
use crate::spaces::{Color, Home, List, Space};
use std::path::Path;

mod agenda;
mod desktop_folders;
mod management;
mod exchange;

struct WorkspaceHandle(WeakEntity<Workspace>);
impl Global for WorkspaceHandle {}

struct CurrentData(std::path::PathBuf);
impl Global for CurrentData {}

pub fn current_data(cx: &App) -> Option<&Path> {
    cx.try_global::<CurrentData>().map(|data| data.0.as_path())
}

pub(super) fn return_to_current_space(cx: &mut App) {
    if let Some(handle) = cx.try_global::<WorkspaceHandle>().map(|h| h.0.clone()) {
        let _ = handle.update(cx, |workspace, cx| workspace.close_overview(cx));
    }
}

pub fn open_menu_waiting(port: u16, cx: &mut App) -> bool {
    let Some(handle) = cx.try_global::<WorkspaceHandle>().map(|h| h.0.clone()) else {
        return false;
    };
    cx.activate(true);
    handle.update(cx, |workspace, cx| {
        if let Some(home) = &workspace.home {
            let mut matching = workspace.list.spaces.iter().filter(|space|
                local_waiting::saved_port(&home.data(&space.id)) == Some(port));
            if let Some(space) = matching.next().filter(|_| matching.next().is_none()) {
                let id = space.id.clone();
                workspace.select(&id, cx);
                if workspace.list.current != id {
                    return;
                }
            }
        }
        if let Some(desk) = workspace.active.as_ref() {
            desk.update(cx, |desk, cx| desk.open_waiting_notifications(port, cx));
        }
    }).is_ok()
}

pub fn quit(cx: &mut App) {
    cx.defer(|cx| {
        let window = cx.windows().into_iter().find_map(|win| win.downcast::<Workspace>());
        let allow = window.map_or(true, |handle| {
            handle.update(cx, |workspace, win, cx| workspace.guard_code_close(win, true, cx))
                .unwrap_or(false)
        });
        if allow {
            cx.quit();
        }
    });
}

pub fn select_space(index: usize, cx: &mut App) {
    let Some(handle) = cx.try_global::<WorkspaceHandle>().map(|h| h.0.clone()) else {
        return;
    };
    let _ = handle.update(cx, |this, cx| {
        if let Some(id) = this.list.spaces.get(index).map(|space| space.id.clone()) {
            this.select(&id, cx);
        }
    });
}

struct Sessions<T>(HashMap<String, T>);

impl<T> Sessions<T> {
    fn open(&mut self, id: &str, create: impl FnOnce() -> T) -> &T {
        self.0.entry(id.to_owned()).or_insert_with(create)
    }
}

#[derive(Clone)]
enum Mode {
    Create,
    Rename(String),
}

struct Form {
    agent_panel: Option<Entity<Desk>>,
    pairing: bool,
    exchange: Option<Result<dsl::SpaceExchange, ()>>,
    mode: Mode,
    name: Entity<InputState>,
    color: Color,
    busy: bool,
    error: Option<String>,
}

pub struct Workspace {
    home: Option<Home>,
    list: List,
    active: Option<Entity<Desk>>,
    desks: Sessions<Entity<Desk>>,
    overview: Option<Entity<agenda::Overview>>,
    updater: Option<Entity<Desk>>,
    error: Option<String>,
    menu: Vec<FocusHandle>,
    switch_focus: FocusHandle,
    next_focus: Option<FocusHandle>,
    appearance: Option<Subscription>,
    form: Option<Form>,
    managing: bool,
    exchange_generation: u64,
    code_close_prompt: bool,
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(WorkspaceHandle(cx.weak_entity()));
        let mut this = Self {
            home: None,
            list: List::default(),
            active: None,
            desks: Sessions(HashMap::new()),
            overview: None,
            updater: None,
            error: None,
            menu: Vec::new(),
            switch_focus: cx.focus_handle(),
            next_focus: None,
            appearance: None,
            form: None,
            managing: false,
            exchange_generation: 0,
            code_close_prompt: false,
        };
        this.reload(cx);
        Self::watch_desktop_folders(cx);
        this
    }

    pub fn guard_code_close(&mut self, win: &mut Window, quit: bool, cx: &mut Context<Self>) -> bool {
        if self.code_close_prompt {
            return false;
        }
        let mut desks = self.desks.0.values();
        let saving = desks.clone().any(|desk| desk.read(cx).code_is_saving());
        let dirty = desks.any(|desk| desk.read(cx).code_has_draft(cx));
        if !dirty && !saving {
            return true;
        }

        let (message, detail, buttons) = if saving {
            (
                "Идёт сохранение файла",
                "Дождитесь, пока Сёма Агент сообщит результат сохранения.",
                vec![PromptButton::ok("Готово")],
            )
        } else {
            (
                "Есть несохранённые правки в файлах",
                "Вернитесь в раздел «Код», чтобы сохранить правки.",
                vec![
                    PromptButton::cancel("Отмена"),
                    PromptButton::new(if quit { "Выйти без сохранения" } else { "Закрыть без сохранения" }),
                ],
            )
        };
        let answer = win.prompt(PromptLevel::Warning, message, Some(detail), &buttons, cx);
        self.code_close_prompt = true;
        cx.spawn_in(win, async move |this, cx| {
            let answer = answer.await;
            let discard = !saving && matches!(answer, Ok(1));
            let _ = this.update_in(cx, |workspace, win, cx| {
                workspace.code_close_prompt = false;
                if discard {
                    if quit {
                        cx.quit();
                    } else {
                        win.remove_window();
                    }
                }
            });
        }).detach();
        false
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let result = Home::locate().and_then(|home| {
            let list = home.open()?;
            Ok((home, list))
        });
        match result {
            Ok((home, list)) => {
                self.error = None;
                if self.updater.is_none() {
                    let updater =
                        cx.new(|cx| Desk::updates(home.profile(crate::spaces::LOCAL), cx));
                    cx.observe(&updater, |_, _, cx| cx.notify()).detach();
                    self.updater = Some(updater);
                }
                self.home = Some(home);
                self.activate(list, cx);
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                cx.notify();
            }
        }
    }

    fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.form.as_ref().is_some_and(|form| form.busy) {
            return;
        }
        let Some(home) = &self.home else { return };
        if id == self.list.current {
            self.form = None;
            self.close_overview(cx);
            self.close_menu(cx);
            return;
        }
        match home.select(id) {
            Ok(list) => {
                self.form = None;
                self.error = None;
                self.activate(list, cx);
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                self.close_menu(cx);
            }
        }
    }

    fn activate(&mut self, list: List, cx: &mut Context<Self>) {
        let Some(home) = &self.home else { return };
        self.managing = false;
        self.overview = None;
        if let Some(old) = &self.active {
            if self.list.current != list.current {
                crate::server::lock_vaults();
            }
            old.update(cx, |desk, cx| {
                desk.close_local_secrets(cx);
                desk.visible.set(false);
                desk.phrase_shown = false;
            });
            #[cfg(target_os = "macos")]
            html_letter::hide(cx);
        }
        let profile = home.profile(&list.current);
        let data = profile.data.clone();
        let desk = self
            .desks
            .open(&list.current, || {
                cx.new(|cx| Desk::new(profile, Rc::new(Cell::new(true)), cx))
            })
            .clone();
        desk.read(cx).visible.set(true);
        cx.set_global(DeskHandle(desk.downgrade()));
        cx.set_global(CurrentData(data.clone()));
        self.active = Some(desk);
        self.list = list;
        appearance::restore(&data, cx);
        crate::set_menus(cx);
        self.close_menu(cx);
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu.clear();
        self.next_focus = self.caption().map(|_| self.switch_focus.clone());
        cx.notify();
    }

    fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        if self.form.as_ref().is_some_and(|form| form.busy) {
            return;
        }
        if !self.menu.is_empty() {
            self.close_menu(cx);
            return;
        }
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        let actions = 2;
        self.menu = (0..self.list.spaces.len() + actions)
            .map(|_| cx.focus_handle())
            .collect();
        let index = if self.overview.is_some() {
            self.list.spaces.len()
        } else {
            self.list
                .spaces
                .iter()
                .position(|space| space.id == self.list.current)
                .unwrap_or_default()
        };
        self.next_focus = Some(self.menu[index].clone());
        cx.notify();
    }

    fn open_overview(&mut self, cx: &mut Context<Self>) {
        self.managing = false;
        self.form = None;
        if self.overview.is_some() {
            self.close_menu(cx);
            return;
        }
        let spaces = self
            .list
            .spaces
            .iter()
            .cloned()
            .map(|space| {
                let desk = self.desks.0.get(&space.id).map(Entity::downgrade);
                (space, desk)
            })
            .collect();
        if let Some(active) = &self.active {
            active.update(cx, |desk, cx| {
                desk.close_local_secrets(cx);
                desk.visible.set(false);
                desk.phrase_shown = false;
            });
        }
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        let current = self.list.current.clone();
        let overview = cx.new(|cx| agenda::Overview::new(current, spaces, cx));
        self.close_menu(cx);
        self.next_focus = Some(overview.read(cx).back_focus.clone());
        self.overview = Some(overview);
    }

    fn open_agent_sync(&mut self, screen: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active.clone() else {
            return;
        };
        let parent = active.read(cx);
        let Some(client) = parent.client.clone() else { return };
        let profile = parent.profile.clone();
        let Some(form) = self.form.as_mut() else { return };
        let input = cx.new(|cx| InputState::new(window,cx));
        form.agent_panel = Some(cx.new(|cx| {
            let mut desk = Desk::blank(profile, Rc::new(Cell::new(true)), cx);
            desk.client = Some(client);
            desk.phase = Phase::Ready;
            desk.centre_search = Some(input);
            desk.space_panel = true;
            desk.load(screen.into(),cx);
            desk
        }));
        cx.notify();
    }

    fn close_overview(&mut self, cx: &mut Context<Self>) {
        if self.overview.take().is_none() && !std::mem::take(&mut self.managing) {
            return;
        }
        if let Some(active) = &self.active {
            active.update(cx, |desk, cx| {
                desk.visible.set(true);
                cx.notify();
            });
        }
        self.close_menu(cx);
    }

    fn open_form(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let (value, color) = match &mode {
            Mode::Create => self
                .list
                .pending
                .as_ref()
                .map(|space| (space.name.as_str(), space.color))
                .unwrap_or(("", Color::default())),
            Mode::Rename(id) => self
                .list
                .spaces
                .iter()
                .find(|space| &space.id == id)
                .map(|space| (space.name.as_str(), space.color))
                .unwrap_or(("", Color::default())),
        };
        let value = value.to_owned();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Например, «Стройка»")
                .default_value(value)
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        self.menu.clear();
        self.next_focus = Some(name.read(cx).focus_handle(cx));
        self.form = Some(Form {
            exchange: None,
            agent_panel: None, pairing:false,
            mode,
            name,
            color,
            busy: false,
            error: None,
        });
        self.refresh_exchange(cx);
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        cx.notify();
    }

    fn cancel_form(&mut self, cx: &mut Context<Self>) {
        if self.form.as_ref().is_some_and(|form| form.busy) {
            return;
        }
        self.form = None;
        self.close_menu(cx);
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let (Some(form), Some(home)) = (&mut self.form, self.home.clone()) else {
            return;
        };
        if form.busy {
            return;
        }
        let name = form.name.read(cx).value().to_string();
        let color = form.color;
        let mode = form.mode.clone();
        form.busy = true;
        form.error = None;
        let editing = matches!(mode, Mode::Rename(_));
        let task = cx.background_executor().spawn(async move {
            match mode {
                Mode::Create => home.create(&name, color),
                Mode::Rename(id) => home.update_space(&id, &name, color),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(list) => {
                        this.form = None;
                        this.error = None;
                        if editing && this.managing && this.list.current == list.current {
                            this.list = list;
                            this.close_menu(cx);
                        } else {
                            this.activate(list, cx);
                        }
                    }
                    Err(e) => {
                        if let Some(form) = &mut this.form {
                            form.busy = false;
                            form.error = Some(format!("{e:#}"));
                            this.next_focus = Some(form.name.read(cx).focus_handle(cx));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if !self.menu.is_empty() => self.close_menu(cx),
            "escape" if self.form.is_some() => self.cancel_form(cx),
            "escape" if self.managing => self.close_overview(cx),
            "escape" if self.overview.is_some() && !window.has_active_dialog(cx) => {
                self.close_overview(cx);
            }
            "up" | "down" if !self.menu.is_empty() => {
                let size = self.menu.len();
                let focused = self
                    .menu
                    .iter()
                    .position(|handle| handle.is_focused(window))
                    .unwrap_or_default();
                let next = if event.keystroke.key == "up" {
                    (focused + size - 1) % size
                } else {
                    (focused + 1) % size
                };
                window.focus(&self.menu[next], cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn caption(&self) -> Option<&Space> {
        self.home.as_ref()?;
        self.list.spaces.iter().find(|s| s.id == self.list.current)
    }

    fn can_manage_spaces(&self) -> bool {
        self.home.as_ref().is_some_and(|home| !home.single())
    }

    fn switcher(&self, cx: &App) -> Option<Button> {
        let space = self.caption()?;
        let label = format!("Сменить пространство. Сейчас «{}»", space.name);
        let handle = cx.global::<WorkspaceHandle>().0.clone();
        Some(
            Button::new("space-switcher")
                .ghost()
                .p_0()
                .size(px(32.))
                .rounded(px(9.))
                .child(badge(&space.name, space.color, 32.))
                .tooltip(s(&label))
                .accessibility_label(s(&label))
                .track_focus(&self.switch_focus)
                .on_click(move |_, _, cx| {
                    let _ = handle.update(cx, |this, cx| this.toggle_menu(cx));
                }),
        )
    }

    fn menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut items = v_flex().gap(px(2.));
        for (index, space) in self.list.spaces.iter().enumerate() {
            let id = space.id.clone();
            let active = id == self.list.current;
            let shortcut = if index < 9 {
                format!(
                    "{}{}",
                    if cfg!(target_os = "macos") {
                        "⌘"
                    } else {
                        "Ctrl+"
                    },
                    index + 1
                )
            } else {
                String::new()
            };
            let label = format!(
                "{}{} {}",
                space.name,
                if active {
                    ", текущее пространство"
                } else {
                    ""
                },
                shortcut
            );
            items = items.child(
                menu_button(eid(format!("space-{id}")))
                    .accessibility_label(s(&label))
                    .selected(active)
                    .track_focus(&self.menu[index])
                    .child(badge(&space.name, space.color, 32.))
                    .child(
                        text(&space.name, 13., pal::TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(text(&shortcut, 12., pal::MUTED))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx))),
            );
        }
        let end = self.list.spaces.len();
        let action_icon = |icon: &'static str| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(px(9.))
                .border_1()
                .border_color(c(pal::BORDER))
                .child(
                    Icon::default()
                        .path(icon)
                        .size(px(16.))
                        .text_color(c(pal::MUTED)),
                )
        };
        let menu = items
            .child(div().h(px(1.)).bg(c(pal::BORDER)).my(px(6.)))
            .child(
                menu_button("space-overview")
                    .track_focus(&self.menu[end])
                    .selected(self.overview.is_some())
                    .accessibility_label("Все пространства, общая повестка")
                    .child(action_icon("icons/calendar.svg"))
                    .child(text("Все пространства", 13., pal::TEXT).flex_1())
                    .on_click(cx.listener(|this, _, _, cx| this.open_overview(cx))),
            )
            .child(
                menu_button("space-management")
                    .track_focus(&self.menu[end + 1])
                    .accessibility_label("Настройки пространств")
                    .child(action_icon("icons/settings.svg"))
                    .child(text("Настройки пространств", 13., pal::TEXT).flex_1())
                    .on_click(cx.listener(|this, _, _, cx| this.open_management(cx))),
            );
        deferred(
            div()
                .id("space-menu")
                .absolute()
                .top(px(10.))
                .left(px(58.))
                .w(px(300.))
                .max_h(relative(0.9))
                .overflow_y_scroll()
                .p(px(6.))
                .rounded(px(12.))
                .bg(c(pal::CARD))
                .border_1()
                .border_color(c(pal::BORDER))
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.position.x >= px(rail::RAIL) || event.position.y >= px(48.) {
                        this.close_menu(cx);
                    }
                }))
                .child(menu),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn form_view(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        if let Some(panel) = &form.agent_panel {
            return v_flex().size_full().child(h_flex().p(px(12.)).gap(px(12.))
                .child(Button::new("back-to-profile").ghost().label(format!("‹ {}",form.name.read(cx).value()))
                    .on_click(cx.listener(|this,_,_,cx| {
                        if let Some(f)=this.form.as_mut(){ f.agent_panel=None; }
                        this.refresh_exchange(cx);
                    }))).child(text("Управление пространством",16.,pal::TEXT)))
                .child(div().flex_1().min_h_0().child(panel.clone())).into_any_element();
        }
        let create = matches!(form.mode, Mode::Create);
        let title = if create {
            "Новое пространство"
        } else {
            "Настройки пространства"
        };
        let save = if create {
            "Создать пространство"
        } else {
            "Сохранить"
        };
        let value = form.name.read(cx).value();
        let name = if value.trim().is_empty() {
            "Название пространства"
        } else {
            value.trim()
        };
        let mut fields = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(if create {22.} else {14.}))
            .child(text(title, 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(text("Название", 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        Input::new(&form.name)
                            .aria_label("Название пространства")
                            .w_full()
                            .h(px(40.))
                            .disabled(form.busy),
                    ),
            );
        {
            let mut colors = h_flex().gap(px(10.));
            for color in Color::ALL {
                let (label, _) = color.swatch();
                let chosen = color == form.color;
                colors = colors.child(
                    Button::new(eid(format!("space-color-{label}")))
                        .outline()
                        .size(px(36.))
                        .p_0()
                        .rounded(px(10.))
                        .selected(chosen)
                        .disabled(form.busy)
                        .tooltip(label)
                        .accessibility_label(label)
                        .child(badge(if chosen { "✓" } else { "" }, color, 30.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.color = color;
                                cx.notify();
                            }
                        })),
                );
            }
            fields = fields.child(
                v_flex()
                    .gap(px(8.))
                    .child(text("Цвет значка", 13., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(colors),
            );
        }
        let buttons = h_flex()
            .gap(px(10.))
            .child(
                Button::new("space-save")
                    .primary()
                    .label(if form.busy && !form.pairing {
                        "Сохраняю…"
                    } else {
                        save
                    })
                    .disabled(form.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
            .child(
                Button::new("space-cancel")
                    .outline()
                    .label("Отмена")
                    .disabled(form.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_form(cx))),
            );
        fields = fields
            .child(buttons)
            .when_some(form.error.as_ref(), |d, error| {
                d.child(text(error, 13., pal::ALERT))
            });
        if !create {
            fields = fields.child(self.exchange_view(form, cx));
        }
        let mut content = h_flex().w_full().max_w(px(if create {1020.} else {760.})).flex_none().items_start().gap(px(56.)).child(fields);
        if create {
            let preview = v_flex().flex_1().min_w_0().gap(px(12.))
                .child(text("Что получится", 15., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .child(v_flex().gap(px(12.)).p(px(18.)).rounded(px(12.)).bg(c(pal::CARD)).border_1().border_color(c(pal::BORDER))
                    .child(h_flex().items_center().gap(px(12.)).child(badge(name, form.color, 32.))
                        .child(text(name, 16., pal::TEXT).font_weight(FontWeight::SEMIBOLD).min_w_0().truncate()))
                    .child(description("icons/folder.svg", "Своя база на этом компьютере. Почта, чаты и память других пространств сюда не попадают."))
                    .child(description("icons/lock.svg", "Свой ключ и своя фраза восстановления. Сёма покажет её один раз.")));
            content = content.child(preview);
        }
        h_flex()
            .size_full()
            .child(rail_box().when_some(self.switcher(cx), |rail, button| rail.child(button)))
            .child(
                v_flex()
                    .id("space-form")
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .p(px(32.))
                    .gap(px(20.))
                    .child(
                        h_flex().w_full().max_w(px(if create {1020.} else {760.})).child(Button::new("space-form-back")
                            .ghost()
                            .label("‹ Настройки пространств")
                            .disabled(form.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_form(cx)))),
                    )
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter"
                            && this.form.as_ref().is_some_and(|f| {
                                f.name.read(cx).focus_handle(cx).is_focused(window)
                            })
                        {
                            cx.stop_propagation();
                            this.submit(cx);
                        }
                    }))
                    .child(content),
            )
            .into_any_element()
    }
}

fn badge(name: &str, color: Color, size: f32) -> Div {
    let letter = name
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect::<String>())
        .unwrap_or_default();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(9.))
        .bg(rgb(color.swatch().1))
        .text_color(rgb(0xFFFFFF))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letter)
}

fn menu_button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .ghost()
        .w_full()
        .h(px(48.))
        .px(px(8.))
        .gap(px(10.))
        .rounded(px(8.))
}

fn rail_box() -> Div {
    v_flex()
        .flex_none()
        .w(px(rail::RAIL))
        .h_full()
        .bg(c(pal::MENU))
        .border_r_1()
        .border_color(c(pal::BORDER))
        .pt(px(12.))
        .items_center()
}

fn description(icon: &'static str, message: &str) -> Div {
    h_flex()
        .items_start()
        .gap(px(10.))
        .child(
            Icon::default()
                .path(icon)
                .size(px(18.))
                .text_color(c(pal::MUTED)),
        )
        .child(text(message, 13., pal::TEXT).flex_1().min_w_0())
}

impl Desk {
    pub(super) fn space_button(&self, cx: &App) -> Option<Button> {
        let host = cx.try_global::<WorkspaceHandle>()?.0.upgrade()?;
        host.read(cx).switcher(cx)
    }

    pub(super) fn space_only_rail(&self, cx: &App) -> AnyElement {
        rail_box()
            .when_some(self.space_button(cx), |rail, button| rail.child(button))
            .into_any_element()
    }

    pub(super) fn missing_key(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let name = cx
            .try_global::<WorkspaceHandle>()
            .and_then(|host| host.0.upgrade())
            .and_then(|host| host.read(cx).caption().map(|space| space.name.clone()))
            .unwrap_or_else(|| "Основное".into());
        let mut card = v_flex().w_full().max_w(px(520.)).gap(px(12.)).p(px(20.))
            .rounded(px(12.)).border_1().border_color(c(pal::BORDER)).bg(c(pal::CARD))
            .child(text("Нет ключа", 15., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(h_flex().items_start().gap(px(10.))
                .child(Icon::default().path("icons/lock.svg").size(px(18.)).text_color(c(pal::ALERT)))
                .child(text(&format!("Хранилище ключей не отдало ключ «{name}». Остальные пространства доступны."), 13., pal::TEXT).flex_1().min_w_0()));
        if let Some(input) = self.recovery.clone() {
            let field = input.clone();
            card = card
                .child(Input::new(&input).aria_label("Фраза восстановления"))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Button::new("space-recover-submit")
                                .primary()
                                .label("Восстановить ключ")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let value = field.read(cx).value().trim().to_lowercase();
                                    this.recovery = None;
                                    this.start_profile(Some(value), cx);
                                })),
                        )
                        .child(
                            Button::new("space-recover-cancel")
                                .outline()
                                .label("Отмена")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.recovery = None;
                                    cx.notify();
                                })),
                        ),
                );
        } else {
            card = card.child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("space-recovery")
                            .outline()
                            .label("Ввести фразу восстановления")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let field = cx.new(|cx| {
                                    InputState::new(window, cx)
                                        .masked(true)
                                        .placeholder("Фраза восстановления")
                                });
                                window.focus(&field.read(cx).focus_handle(cx), cx);
                                this.recovery = Some(field);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("space-retry-key")
                            .ghost()
                            .label("Попробовать снова")
                            .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                    ),
            );
        }
        card = card.when_some(self.error.as_ref(), |card, error| {
            card.child(text(error, 13., pal::ALERT))
        });
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .p(px(24.))
            .child(card)
            .into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.appearance.is_none() {
            self.appearance = Some(appearance::observe(window));
        }
        if let Some(focus) = self.next_focus.take() {
            window.focus(&focus, cx);
        }
        let content = if let Some(form) = &self.form {
            self.form_view(form, cx)
        } else if self.managing {
            self.management_view(cx)
        } else if let Some(overview) = &self.overview {
            h_flex()
                .size_full()
                .child(rail_box().when_some(self.switcher(cx), |rail, button| rail.child(button)))
                .child(div().size_full().flex_1().min_w_0().child(overview.clone()))
                .into_any_element()
        } else if let Some(active) = self.active.clone() {
            div()
                .id(eid(format!("workspace-{}", self.list.current)))
                .size_full()
                .child(active)
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .p(px(24.))
                .child(text(
                    "Не удалось открыть список пространств",
                    20.,
                    pal::TEXT,
                ))
                .when_some(self.error.as_ref(), |d, e| {
                    d.child(text(e, 13., pal::ALERT))
                })
                .child(
                    Button::new("spaces-reload")
                        .outline()
                        .label("Попробовать снова")
                        .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                )
                .into_any_element()
        };
        let popup = (!self.menu.is_empty()).then(|| self.menu(cx));
        let status = self.error.as_ref().filter(|_| self.active.is_some());
        div()
            .id("spaces-window")
            .relative()
            .size_full()
            .bg(c(pal::BG))
            .text_color(c(pal::TEXT))
            .font_family("Golos Text")
            .on_key_down(cx.listener(Self::key))
            .child(content)
            .when_some(popup, |d, menu| d.child(menu))
            .when_some(status, |d, e| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(18.))
                        .left(px(62.))
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(pal::ALERT_BG))
                        .child(text(e, 13., pal::ALERT)),
                )
            })
            .when_some(
                self.updater
                    .as_ref()
                    .and_then(|u| u.read(cx).installation.clone()),
                |d, panel| {
                    d.child(panel.clone())
                        .on_key_down(move |event, window, cx| {
                            if event.keystroke.key == "escape" && !window.has_active_dialog(cx) {
                                panel.update(cx, update_dialog::Installation::dismiss);
                            }
                        })
                },
            )
    }
}

pub(super) fn letter_hidden(cx: &App) -> bool {
    cx.try_global::<WorkspaceHandle>()
        .and_then(|h| h.0.upgrade())
        .is_some_and(|host| {
            let host = host.read(cx);
            !host.menu.is_empty()
                || host.managing
                || host.form.is_some()
                || host.overview.is_some()
        })
}

#[cfg(test)]
mod tests {
    use super::Sessions;
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    #[test]
    fn reopening_reuses_the_session_and_a_late_reply_stays_with_its_owner() {
        let mut desks = Sessions(HashMap::new());
        let first = desks
            .open("local", || Rc::new(RefCell::new(("черновик A", ""))))
            .clone();
        let late = Rc::downgrade(&first);
        let second = desks
            .open("aabbccdd", || Rc::new(RefCell::new(("черновик B", ""))))
            .clone();
        late.upgrade().unwrap().borrow_mut().1 = "ответ A";
        assert_eq!(*second.borrow(), ("черновик B", ""));
        let reopened = desks.open("local", || panic!("Второй запуск первого пространства"));
        assert!(Rc::ptr_eq(reopened, &first));
        assert_eq!(*reopened.borrow(), ("черновик A", "ответ A"));
    }
}
