//! Оформление принадлежит локальному окну и не передаётся серверу.
use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Appearance {
    System,
    Light,
    Dark,
    Night,
}
use Appearance::*;
const OPTIONS: [(Appearance, &str, &str); 4] = [
    (System, "system", "Как в системе"),
    (Light, "light", "Светлая"),
    (Dark, "dark", "Тёмная"),
    (Night, "night", "Ночная"),
];

thread_local! {
    static CHOICE: Cell<Appearance> = const { Cell::new(System) };
    static RESOLVED: Cell<Appearance> = const { Cell::new(Light) };
}

fn parse(name: &str) -> Appearance {
    OPTIONS
        .iter()
        .find(|(_, id, _)| *id == name)
        .map_or(System, |o| o.0)
}
fn resolve(choice: Appearance, dark: bool) -> Appearance {
    match choice {
        System if dark => Dark,
        System => Light,
        fixed => fixed,
    }
}
fn apply(choice: Appearance, appearance: WindowAppearance, cx: &mut App) {
    CHOICE.set(choice);
    let dark = ThemeMode::from(appearance).is_dark();
    let effective = resolve(choice, dark);
    RESOLVED.set(effective);
    Theme::change(
        if effective == Light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    apply_theme(cx);
    cx.refresh_windows();
}

pub(super) fn restore(cx: &mut App) {
    let v = crate::server::data_dir()
        .ok()
        .and_then(|d| crate::link::read_value(&d, "appearance"));
    apply(
        parse(v.as_ref().and_then(|v| v.as_str()).unwrap_or_default()),
        cx.window_appearance(),
        cx,
    );
}
pub(super) fn observe(window: &Window) -> Subscription {
    window.observe_window_appearance(|win, cx| {
        // GPUI переустанавливает системную палитру. Повторно накладываем выбор владельца.
        let appearance = win.appearance();
        cx.defer(move |cx| apply(CHOICE.get(), appearance, cx));
    })
}

impl Desk {
    pub(super) fn theme_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let handle = cx.weak_entity();
        let choice = CHOICE.get();
        Button::new("desk-theme")
            .outline()
            .small()
            .label("Тема")
            .icon(Icon::default().path("icons/chevron-down.svg").size(px(13.)))
            .accessibility_label("Тема оформления")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for (value, id, label) in OPTIONS {
                    let handle = handle.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(choice == value).on_click(
                        move |_, win, cx| {
                            let _ = handle.update(cx, |this, cx| {
                                if let Err(e) = crate::server::data_dir().and_then(|dir| {
                                    crate::link::save_value(&dir, "appearance", id.into())
                                }) {
                                    this.error = Some(format!("Не удалось сохранить тему. {e}"));
                                } else {
                                    apply(value, win.appearance(), cx);
                                }
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            })
            .into_any_element()
    }
}

// Отделяем заливку контрастных кнопок от акцентного текста.
pub(super) fn solid(color: u32) -> Hsla {
    rgb(match (RESOLVED.get(), color) {
        (Night, pal::ACCENT) => 0x344E9B,
        (Dark, pal::ACCENT) => 0x305BCF,
        (Dark | Night, pal::FAINT) => 0x505664,
        _ => color,
    })
    .into()
}
pub(super) fn ink(color: u32) -> Hsla {
    if color == pal::CARD {
        rgb(if RESOLVED.get() == Night {
            0xE0E2F0
        } else {
            pal::CARD
        })
        .into()
    } else {
        c(color)
    }
}
pub(super) fn color(hex: u32) -> u32 {
    map(RESOLVED.get(), hex)
}

fn map(mode: Appearance, hex: u32) -> u32 {
    if matches!(mode, Light | System) {
        return hex;
    }
    let shade = |dark, night| if mode == Night { night } else { dark };
    match hex {
        pal::BG => shade(0x1B1D22, 0x0B0E15),
        pal::CARD => shade(0x24262D, 0x11151E),
        pal::MENU => shade(0x202229, 0x0F121B),
        pal::SURFACE => shade(0x343741, 0x222836),
        pal::TEXT => shade(0xF5F6F9, 0xC8CCD6),
        pal::MUTED => shade(0xC1C6D1, 0xA6ACBC),
        pal::FAINT => shade(0xACAFC0, 0x959DAE),
        pal::BORDER | pal::DAY_RULE => shade(0x404550, 0x2F3541),
        pal::SUBTLE | pal::SHADED_RULE => shade(0x353942, 0x222936),
        pal::HOUR_RULE => shade(0x30323B, 0x1F2432),
        pal::OUTSIDE_HOURS => shade(0x1D2026, 0x0D1119),
        pal::ACCENT | pal::INFO | 0x214FBD => shade(0x95B6FF, 0x8FA9E6),
        pal::ACCENT_BG | pal::INFO_BG | 0xEFF4FC => shade(0x2D4065, 0x1E2D48),
        pal::OK => 0x77C697,
        pal::WARN => 0xEBAF57,
        pal::ALERT => 0xFF8F80,
        pal::OK_BG => shade(0x223E34, 0x172D29),
        pal::ALERT_BG => shade(0x502E32, 0x38212A),
        pal::WARN_BG | 0xFFF2A8 => shade(0x473923, 0x312718),
        pal::SHELF => shade(0x362F22, 0x211F1B),
        pal::SHELF_LINE => shade(0x644E2C, 0x483823),
        0x6E4500 => shade(0xFFD58D, 0xD6B87D),
        0x1F5C38 => 0x9BDDB7,
        0x173DA8 => 0xB4C9FF,
        0xF5F7FF | 0xFAFBFF => shade(0x272D3D, 0x141C2B),
        0xF0F3FE => shade(0x29354A, 0x192237),
        0xDCE5FC => shade(0x304366, 0x22304D),
        0xBACCF9 => shade(0x395488, 0x2B3E65),
        0x8EAAF6 => shade(0x4165A4, 0x354D7A),
        0xC9D5F7 | 0x9CB4FF => 0x4D6BA6,
        0xCFCBC1 => 0x535B70,
        _ => hex,
    }
}
#[cfg(test)]
mod tests {
    use super::{OPTIONS, Appearance::*, parse, resolve, map, pal};
    #[test]
    fn choice_and_system_are_independent() {
        for (choice, id, _) in OPTIONS {
            assert_eq!(parse(id), choice);
        }
        assert_eq!(parse(""), System);
        assert_eq!(resolve(System, true), Dark);
        assert_eq!(resolve(System, false), Light);
        assert_eq!(resolve(Night, false), Night);
        assert_eq!(resolve(Light, true), Light);
        assert_ne!(map(Night, pal::CARD), map(Dark, pal::CARD));
    }
    #[test]
    fn text_has_contrast_in_all_palettes() {
        fn lum(n: u32) -> f64 {
            let linear = |i: u32| {
                let v = ((n >> i) & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        }
        for mode in [Light, Dark, Night] {
            for (fg, bg) in [
                (pal::TEXT, pal::CARD),
                (pal::MUTED, pal::BG),
                (pal::FAINT, pal::CARD),
                (0x6E4500, pal::WARN_BG),
                (0x173DA8, pal::ACCENT_BG),
                (0x1F5C38, pal::OK_BG),
            ] {
                let (a, b) = (lum(map(mode, fg)), lum(map(mode, bg)));
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{mode:?} {fg:x}"
                );
            }
        }
    }
}
