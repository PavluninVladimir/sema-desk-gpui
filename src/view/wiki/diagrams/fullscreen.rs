use super::*;

const TOOLBAR: f32 = 42.;
const MARGIN: f32 = 12.;

pub(in crate::view::wiki) struct Fullscreen {
    view: draw_view::DrawView,
    selected: Option<String>,
    scale: Option<f32>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    menu: Option<draw_menu::Target>,
}

fn fit(area: (f32, f32), scene: (f32, f32)) -> f32 {
    ((area.0 - 2. * MARGIN).max(1.) / scene.0)
        .min((area.1 - 2. * MARGIN).max(1.) / scene.1)
        .min(3.)
}

impl Desk {
    pub(super) fn draw_fullscreen_button(
        &self,
        id: impl Into<ElementId>,
        view: draw_view::DrawView,
        selected: Option<&str>,
        menu: Option<draw_menu::Target>,
        cx: &mut Context<Self>,
    ) -> Button {
        let selected = selected.map(str::to_owned);
        Button::new(id)
            .small()
            .ghost()
            .icon(Icon::default().path("icons/maximize-2.svg"))
            .tooltip("На весь экран")
            .accessibility_label("На весь экран")
            .on_click(cx.listener(move |desk, _, win, cx| {
                let focus = cx.focus_handle();
                win.focus(&focus, cx);
                desk.wiki.draw_fullscreen = Some(Fullscreen {
                    view: view.clone(),
                    selected: selected.clone(),
                    scale: None,
                    focus,
                    scroll: ScrollHandle::new(),
                    menu: menu.clone(),
                });
                cx.notify();
            }))
    }

    pub(in crate::view) fn fullscreen_draw(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.wiki.draw_fullscreen.as_ref()?;
        let size = window.viewport_size();
        let viewport = gpui::size(size.width, (size.height - px(TOOLBAR)).max(px(1.)));
        let fit_scale = fit(
            (viewport.width.into(), viewport.height.into()),
            (state.view.width, state.view.height),
        );
        let scale = state.scale.unwrap_or(fit_scale);
        let button = |id, label, factor: f32, cx: &mut Context<Self>| {
            Button::new(id)
                .small()
                .ghost()
                .label(label)
                .on_click(cx.listener(move |desk, _, _, cx| {
                    let Some(state) = &mut desk.wiki.draw_fullscreen else {
                        return;
                    };
                    if factor == 0. {
                        state.scale = None;
                        state.scroll.set_offset(point(px(0.), px(0.)));
                    } else {
                        state.scale = Some((scale * factor).clamp(fit_scale.min(0.1), 4.));
                    }
                    cx.notify();
                }))
        };
        let toolbar = h_flex()
            .flex_none()
            .h(px(TOOLBAR))
            .w_full()
            .px(px(10.))
            .items_center()
            .gap(px(5.))
            .border_b_1()
            .border_color(c(pal::BORDER))
            .child(button("draw-full-fit", "Вписать", 0., cx))
            .child(button("draw-full-less", "−", 1. / 1.2, cx))
            .child(text(&format!("{:.0} %", scale * 100.), 13., pal::MUTED))
            .child(button("draw-full-more", "+", 1.2, cx))
            .child(div().flex_1())
            .child(
                Button::new("draw-full-close")
                    .small()
                    .ghost()
                    .label("Выйти")
                    .tooltip("Вернуться к диаграмме · Esc")
                    .on_click(cx.listener(|desk, _, _, cx| {
                        desk.wiki.draw_fullscreen = None;
                        cx.notify();
                    })),
            );
        let graphic = draw_view::full_preview(
            state.view.clone(),
            state.selected.as_deref(),
            scale,
            viewport,
            &state.scroll,
            state.menu.clone(),
            cx,
            |desk, id, _, cx| {
                if let Some(state) = &mut desk.wiki.draw_fullscreen {
                    state.selected = id.map(str::to_owned);
                    cx.notify();
                }
            },
        );
        Some(
            v_flex()
                .id("fullscreen-draw")
                .size_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .bg(c(pal::BG))
                .track_focus(&state.focus)
                .on_key_down(cx.listener(|desk, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        desk.wiki.draw_fullscreen = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(toolbar)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .child(graphic),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MARGIN, fit};

    #[test]
    fn fitting_uses_both_dimensions_and_handles_large_schemes() {
        for scene in [(50., 400.), (1300., 2100.), (24000., 100.), (200., 180.)] {
            let (w, h) = (900., 540.);
            let scale = fit((w, h), scene);
            assert!(scale > 0.);
            assert!(scale * scene.0 <= w - 2. * MARGIN + 0.01);
            assert!(scale * scene.1 <= h - 2. * MARGIN + 0.01);
        }
        assert!(fit((400., 600.), (1000., 600.)) < fit((800., 600.), (1000., 600.)));
    }
}
