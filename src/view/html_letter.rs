//! WebKit is confined to the sanitized message body. The shell, commands,
//! attachments and scroll boundaries remain owned by GPUI.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::c_void, ptr::NonNull, time::Instant};

unsafe extern "C" {
    fn desk_letter_new() -> *mut c_void;
    fn desk_letter_load(view: *mut c_void, bytes: *const u8, len: usize);
    fn desk_letter_update(view: *mut c_void, bytes: *const u8, len: usize);
    fn desk_letter_state(view: *mut c_void) -> i32;
    fn desk_letter_frame(
        view: *mut c_void,
        parent: *mut c_void,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        dx: f64,
        dy: f64,
        full_w: f64,
        full_h: f64,
        panel: *const f64,
    );
    fn desk_letter_release(view: *mut c_void);
}

// This non-Send handle lives in window-local element state. GPUI creates,
// paints and drops it on the AppKit thread, including on navigation.
struct Reader {
    view: Option<NonNull<c_void>>,
    html: SharedString,
    started: Instant,
    screen: String,
}
thread_local! {
    static PAINTED: std::cell::RefCell<Option<WeakEntity<Reader>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn hide(cx: &App) {
    PAINTED.with_borrow_mut(|painted| {
        if let Some(view) = painted.take().and_then(|reader| reader.upgrade()).and_then(|reader| reader.read(cx).view) {
            // SAFETY: передаём живой дескриптор; пустой родитель скрывает представление.
            unsafe { desk_letter_frame(view.as_ptr(), std::ptr::null_mut(), 0., 0., 0., 0., 0., 0., 0., 0., std::ptr::null()); }
        }
    });
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(view) = self.view {
            // SAFETY: balances exactly one retained reference returned by new.
            unsafe { desk_letter_release(view.as_ptr()) }
        }
    }
}
#[derive(IntoElement)]
pub(super) struct Letter {
    pub(super) id: String,
    pub(super) html: SharedString,
    pub(super) preparing: bool,
    pub(super) screen: String,
}
impl RenderOnce for Letter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fallback = || {
            div()
                .w_full()
                .min_w(px(0.))
                .child(
                    gpui_kit::component::text::TextView::html(
                        eid(self.id.clone()),
                        self.html.clone(),
                    )
                    .selectable(true),
                )
                .into_any_element()
        };
        let Some(RawWindowHandle::AppKit(handle)) = HasWindowHandle::window_handle(window)
            .ok()
            .map(|h| h.as_raw())
        else {
            return fallback();
        };
        let reader = window.use_keyed_state(eid(format!("body-{}", self.id)), cx, |_, _| Reader {
            // SAFETY: this constructor takes no inputs and returns a retained object or nil.
            view: NonNull::new(unsafe { desk_letter_new() }),
            html: SharedString::default(),
            started: Instant::now(),
            screen: String::new(),
        });
        let Some(view) = reader.read(cx).view else {
            return fallback();
        };
        // A selected row has a header before its body arrives. Hide the old
        // view immediately, without navigating to a blank page or destroying
        // WebKit. Clearing the identity forces a fresh load even for A → B → A.
        if self.html.is_empty() {
            if !reader.read(cx).screen.is_empty() {
                reader.update(cx, |r, _| {
                    r.screen.clear();
                    r.html = SharedString::default();
                });
            }
            // SAFETY: null parent only hides this window's retained handle.
            unsafe {
                desk_letter_frame(
                    view.as_ptr(),
                    std::ptr::null_mut(),
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    std::ptr::null(),
                )
            }
            return div()
                .w_full()
                .flex_1()
                .when(self.preparing, |d| {
                    d.child(text("Загружаю встроенные изображения…", 12., pal::MUTED).p(px(12.)))
                })
                .into_any_element();
        }
        if reader.read(cx).screen != self.screen || reader.read(cx).html != self.html {
            reader.update(cx, |r, _| {
                r.html = self.html.clone();
                r.started = Instant::now();
                // SAFETY: the NSString constructor copies exactly this borrowed UTF-8 slice.
                let load = if r.screen == self.screen {
                    desk_letter_update
                } else {
                    desk_letter_load
                };
                r.screen = self.screen;
                // SAFETY: both operations copy into an NSString before returning.
                unsafe { load(view.as_ptr(), r.html.as_bytes().as_ptr(), r.html.len()) }
            });
        }
        // SAFETY: reader retains the handle until after paint.
        let state = unsafe { desk_letter_state(view.as_ptr()) };
        if state < 0 || (state == 0 && reader.read(cx).started.elapsed() > Duration::from_secs(8)) {
            // SAFETY: a null parent only hides the retained view.
            unsafe {
                desk_letter_frame(
                    view.as_ptr(),
                    std::ptr::null_mut(),
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    0.,
                    std::ptr::null(),
                )
            }
            return fallback();
        }
        if state == 0 {
            window.request_animation_frame();
        }
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let clip = bounds.intersect(&window.content_mask().bounds);
                let hidden = window.has_active_dialog(cx) || workspace::letter_hidden(cx)
                    || !bounds.intersects(&window.content_mask().bounds);
                let parent = if hidden {
                    std::ptr::null_mut()
                } else {
                    handle.ns_view.as_ptr()
                };
                let p = |v: Pixels| f64::from(f32::from(v));
                // SAFETY: the native parent belongs to the window painting this frame.
                // The paint closure holds reader and cannot outlive this window.
                PAINTED.with_borrow_mut(|painted| *painted = (!hidden).then(|| reader.downgrade()));
                let panel = update_dialog::exclusion(window, cx);
                unsafe {
                    desk_letter_frame(
                        view.as_ptr(),
                        parent,
                        p(clip.origin.x),
                        p(clip.origin.y),
                        p(clip.size.width),
                        p(clip.size.height),
                        p(clip.origin.x - bounds.origin.x),
                        p(clip.origin.y - bounds.origin.y),
                        p(bounds.size.width),
                        p(bounds.size.height),
                        panel.as_ptr(),
                    )
                }
            },
        )
        .w_full()
        .flex_1()
        .min_h(px(240.))
        .into_any_element()
    }
}
