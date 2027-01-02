//! Sema Desk — настольное приложение Сёмы: окно на GPUI, а внутри
//! полноценный Sema Server (из репозитория sema, собранный без Web).
//! Приложение рисует UI-DSL, который присылает сервер, и не знает
//! предметной области — так же, как веб-клиент.

mod api;
mod draft;
mod dsl;
mod keystore;
mod link;
mod mcp;
mod phrase;
mod server;
mod spaces;
mod update;
mod diagram_modules;
mod view;

use gpui_kit::*;

// UpdateInfo — строка меню без обработчика: macOS спрашивает, доступно ли
// действие, и такую строку рисует серой. Флаг `disabled` у пункта gpui на
// macOS не читает — доступность решает только наличие обработчика.
actions!(
    sema_desk,
    [
        Quit,
        LinkSocket,
        LinkPort,
        CheckUpdate,
        InstallUpdate,
        ShowUpdateProgress,
        UpdateInfo,
        ToggleAutoUpdate,
        About,
        OpenSettings,
        Hide,
        HideOthers,
        ShowAll
    ]
);

actions!(spaces, [SpaceOne, SpaceTwo, SpaceThree, SpaceFour, SpaceFive, SpaceSix, SpaceSeven, SpaceEight, SpaceNine]);

fn bind_space_keys(cx: &mut App) {
    macro_rules! bind {
        ($($action:ident => $index:literal),+ $(,)?) => {
            $(
                cx.on_action(|_: &$action, cx| view::select_space($index - 1, cx));
                let key = if cfg!(target_os = "macos") { concat!("cmd-", $index) } else { concat!("ctrl-", $index) };
                cx.bind_keys([KeyBinding::new(key, $action, None)]);
            )+
        };
    }
    bind!(SpaceOne => 1, SpaceTwo => 2, SpaceThree => 3, SpaceFour => 4, SpaceFive => 5,
        SpaceSix => 6, SpaceSeven => 7, SpaceEight => 8, SpaceNine => 9);
}

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--mcp") {
        if let Err(e) = mcp::serve(args.next().as_deref()) {
            eprintln!("MCP: {e}");
            std::process::exit(1);
        }
        return;
    }
    // `--version` отвечает до окна: так установщик обновления проверяет, что
    // новый бинарник вообще запускается, прежде чем поставить его на место.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", update::VERSION);
        return;
    }
    watch_signals();
    let application = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    let launch_waiting = std::rc::Rc::new(std::cell::Cell::new(None));
    let pending = launch_waiting.clone();
    let app = std::rc::Rc::new(std::cell::RefCell::new(None::<gpui_kit::AsyncApp>));
    let event_app = app.clone();
    application.on_open_urls(move |urls| {
        if let Some(port) = urls.iter().rev().find_map(|url| view::local_waiting::parse_url(url)) {
            let handler = event_app.borrow().clone();
            if !handler.is_some_and(|app| app.update(|cx| view::open_menu_waiting(port, cx))) {
                pending.set(Some(port));
            }
        }
    });
    application.run(move |cx: &mut App| {
        app.replace(Some(cx.to_async()));
        gpui_kit::init(cx);
        #[cfg(target_os = "macos")]
        server::observe_vault_events();
        if let Err(err) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(
            include_bytes!("../Brand/fonts/GolosText.ttf").as_slice(),
        )]) {
            eprintln!("Golos Text: {err}");
        }
        // Изолированное семейство редактора. Thin используется только для маркеров.
        if let Err(err) = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../Brand/fonts/SemaWiki-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../Brand/fonts/SemaWiki-Bold.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../Brand/fonts/SemaWiki-Thin.ttf").as_slice()),
        ]) {
            eprintln!("Sema Wiki: {err}");
        }
        gpui_kit::component::set_locale("ru");
        cx.on_app_quit(|_| {
            server::shutdown();
            async {}
        }).detach();
        cx.on_action(|_: &Quit, cx: &mut App| view::quit(cx));
        bind_space_keys(cx);
        cx.on_action(|_: &About, cx: &mut App| view::about(cx));
        cx.on_action(|_: &OpenSettings, cx: &mut App| view::open_settings(cx));
        cx.on_action(|_: &Hide, cx: &mut App| cx.hide());
        cx.on_action(|_: &HideOthers, cx: &mut App| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx: &mut App| cx.unhide_other_apps());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
        ]);
        cx.on_action(|_: &LinkSocket, cx: &mut App| view::switch_link(link::Link::Socket, cx));
        cx.on_action(|_: &LinkPort, cx: &mut App| view::switch_link(link::Link::Port, cx));
        cx.on_action(|_: &CheckUpdate, cx: &mut App| view::check_update(cx));
        cx.on_action(|_: &InstallUpdate, cx: &mut App| view::install_update(cx));
        cx.on_action(|_: &ShowUpdateProgress, cx: &mut App| view::show_update_progress(cx));
        cx.on_action(|_: &ToggleAutoUpdate, cx: &mut App| view::toggle_auto_update(cx));
        // после обновления без кнопки новое приложение не выходит вперёд
        let quiet = update::take_quiet_start();
        cx.set_global(view::QuietStart(quiet));
        set_menus(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Сёма".into()), ..Default::default() }),
            window_min_size: Some(size(px(900.), px(560.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |win, cx| {
            let workspace = cx.new(view::Workspace::new);
            let owner = workspace.downgrade();
            win.on_window_should_close(cx, move |win, cx| {
                owner.update(cx, |workspace, cx| workspace.guard_code_close(win, false, cx))
                    .unwrap_or(true)
            });
            if let Some(port) = launch_waiting.take() {
                view::open_menu_waiting(port, cx);
            }
            workspace
        }).detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if !quiet {
            cx.activate(true);
        }
    });
    server::shutdown();
}

/// Меню «Сёма» — как у любого приложения macOS: «О программе», обновления,
/// «Настройки», «Службы», «Скрыть» и «Выйти». Связь со встроенным Сёмой —
/// подменю; галочка стоит у связи, выбранной для следующих запусков, а
/// переменная SEMA_DESK_LINK сильнее меню, и тогда подменю нет. Обновление
/// здесь потому, что полоса в окне видна не всегда (Сёма ещё не поднялся
/// или не запустился вовсе), а меню есть всегда.
pub fn set_menus(cx: &mut App) {
    let mut items = vec![MenuItem::action("О программе Сёма", About)];
    for (label, act) in view::update_lines(&view::update_menu(cx)) {
        items.push(match act {
            view::UpdAct::Check => MenuItem::action(label, CheckUpdate),
            view::UpdAct::Install => MenuItem::action(label, InstallUpdate),
            view::UpdAct::Progress => MenuItem::action(label, ShowUpdateProgress),
            view::UpdAct::Info => MenuItem::action(label, UpdateInfo).disabled(true),
        });
    }
    if update::auto_forced().is_none() {
        items.push(MenuItem::action("Обновлять автоматически", ToggleAutoUpdate).checked(update::auto()));
    }
    items.push(MenuItem::action("Настройки…", OpenSettings));
    items.push(MenuItem::separator());
    #[cfg(unix)]
    if !link::forced() {
        let now = view::current_data(cx).map(link::chosen);
        items.push(MenuItem::submenu(Menu::new("Связь с Сёмой").items([
            MenuItem::action("Файл-сокет", LinkSocket).checked(now == Some(link::Link::Socket)),
            MenuItem::action("Порт 127.0.0.1", LinkPort).checked(now == Some(link::Link::Port)),
        ])));
        items.push(MenuItem::separator());
    }
    #[cfg(target_os = "macos")]
    {
        items.push(MenuItem::os_submenu("Службы", SystemMenuType::Services));
        items.push(MenuItem::separator());
        items.push(MenuItem::action("Скрыть Сёму", Hide));
        items.push(MenuItem::action("Скрыть остальные", HideOthers));
        items.push(MenuItem::action("Показать все", ShowAll));
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::action("Выйти из Сёмы", Quit));
    cx.set_menus(vec![Menu::new("Сёма").items(items)]);
}

/// SIGTERM, SIGINT и SIGHUP (выход из системы, Ctrl-C, systemd) не должны
/// оставлять встроенного Сёму сиротой: он держит замок каталога данных, и
/// следующий запуск ждал бы его. Сигналы блокируются до появления других
/// потоков и принимаются одним потоком; встроенный сервер их снова видит —
/// маску ему снимает `server::start` перед запуском.
#[cfg(unix)]
fn watch_signals() {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, sig);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        std::thread::spawn(move || {
            let mut sig = 0;
            libc::sigwait(&set, &mut sig);
            server::shutdown();
            std::process::exit(0);
        });
    }
}

#[cfg(not(unix))]
fn watch_signals() {}
