//! Sema Desk — настольное приложение Сёмы: окно на GPUI, а внутри
//! полноценный Sema Server (из репозитория sema, собранный без Web).
//! Приложение рисует UI-DSL, который присылает сервер, и не знает
//! предметной области — так же, как веб-клиент.

mod api;
mod dsl;
mod keystore;
mod link;
mod phrase;
mod server;
mod update;
mod view;

use gpui_kit::*;

// UpdateInfo — строка меню без обработчика: macOS спрашивает, доступно ли
// действие, и такую строку рисует серой. Флаг `disabled` у пункта gpui на
// macOS не читает — доступность решает только наличие обработчика.
actions!(sema_desk, [Quit, LinkSocket, LinkPort, CheckUpdate, InstallUpdate, UpdateInfo]);

fn main() {
    // `--version` отвечает до окна: так установщик обновления проверяет, что
    // новый бинарник вообще запускается, прежде чем поставить его на место.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", update::VERSION);
        return;
    }
    watch_signals();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx: &mut App| {
        gpui_kit::init(cx);
        cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &LinkSocket, cx: &mut App| view::switch_link(link::Link::Socket, cx));
        cx.on_action(|_: &LinkPort, cx: &mut App| view::switch_link(link::Link::Port, cx));
        cx.on_action(|_: &CheckUpdate, cx: &mut App| view::check_update(cx));
        cx.on_action(|_: &InstallUpdate, cx: &mut App| view::install_update(cx));
        set_menus(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Сёма".into()), ..Default::default() }),
            window_min_size: Some(size(px(900.), px(560.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(view::Desk::new)).detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// Меню «Сёма». Галочка стоит у связи, выбранной для следующих запусков;
/// переменная SEMA_DESK_LINK сильнее меню, и тогда пунктов связи нет.
/// Обновление здесь же: номер этой сборки, «Проверить обновления…» и, когда
/// вышел выпуск новее, «Обновить до …» — полоса в окне видна не всегда
/// (Сёма ещё не поднялся или не запустился вовсе), а меню есть всегда.
pub fn set_menus(cx: &mut App) {
    let mut items = Vec::new();
    for (label, act) in view::update_lines(&view::update_menu(cx), update::VERSION) {
        items.push(match act {
            view::UpdAct::Check => MenuItem::action(label, CheckUpdate),
            view::UpdAct::Install => MenuItem::action(label, InstallUpdate),
            view::UpdAct::Info => MenuItem::action(label, UpdateInfo).disabled(true),
        });
    }
    items.push(MenuItem::separator());
    #[cfg(unix)]
    if !link::forced() {
        let now = server::data_dir().map(|d| link::chosen(&d)).ok();
        items.push(MenuItem::action("Связь с Сёмой: файл-сокет", LinkSocket).checked(now == Some(link::Link::Socket)));
        items.push(MenuItem::action("Связь с Сёмой: порт 127.0.0.1", LinkPort).checked(now == Some(link::Link::Port)));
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
            server::stop_on_signal();
            std::process::exit(0);
        });
    }
}

#[cfg(not(unix))]
fn watch_signals() {}
