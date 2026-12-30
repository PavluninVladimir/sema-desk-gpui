//! В письме редактируется обычный текст. Смещения оформления — байты UTF-8,
//! как в GPUI и при построении MIME. Разметку из буфера обмена не исполняем.
use super::*;
use gpui_kit::component::input::{InputEditsEvent, TextDecoration};
use serde::{Deserialize, Serialize};
use std::ops::Range;

const TABLE: u8 = 64;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Run {
    start: usize,
    end: usize,
    mask: u8,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Format {
    runs: Vec<Run>,
    size: u8,
    face: u8,
    priority: u8,
}

fn push(runs: &mut Vec<Run>, start: usize, end: usize, mask: u8) {
    if start >= end || mask == 0 {
        return;
    }
    if let Some(last) = runs.last_mut()
        && last.end == start
        && last.mask == mask
    {
        last.end = end;
    } else {
        runs.push(Run { start, end, mask });
    }
}
impl Format {
    fn at(&self, pos: usize) -> u8 {
        self.runs
            .iter()
            .find(|r| r.start <= pos && r.end > pos)
            .map_or(0, |r| r.mask)
    }
    fn edit(&mut self, old: Range<usize>, new_end: usize, mask: u8) {
        let mut runs = Vec::new();
        for r in &self.runs {
            push(&mut runs, r.start, r.end.min(old.start), r.mask);
        }
        push(&mut runs, old.start, new_end, mask);
        for r in &self.runs {
            if r.end > old.end {
                push(
                    &mut runs,
                    new_end + r.start.saturating_sub(old.end),
                    new_end + (r.end - old.end),
                    r.mask,
                );
            }
        }
        self.runs = runs;
    }
    fn change(&mut self, sel: Range<usize>, bit: u8, paint: Option<u8>) {
        let mut cuts = vec![sel.start, sel.end];
        for r in &self.runs {
            cuts.extend([r.start, r.end]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let on = self.at(sel.start) & bit == 0;
        let mut runs = vec![];
        let mut iter = self.runs.iter().peekable();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            while iter.peek().is_some_and(|r| r.end <= a) {
                iter.next();
            }
            let mut mask = iter.peek().filter(|r| r.start <= a).map_or(0, |r| r.mask);
            if sel.contains(&a) {
                mask = if let Some(value) = paint {
                    (mask & TABLE) | (value & 63)
                } else if on {
                    mask | bit
                } else {
                    mask & !bit
                };
            }
            push(&mut runs, a, b, mask);
        }
        self.runs = runs;
    }
    fn decorate(&self, state: &mut TextareaState, cx: &mut Context<TextareaState>) {
        state.set_decorations(
            self.runs
                .iter()
                .map(|r| {
                    let m = r.mask;
                    TextDecoration::new(
                        r.start..r.end,
                        HighlightStyle {
                            font_weight: (m & 1 != 0).then_some(FontWeight::BOLD),
                            font_style: (m & 2 != 0).then_some(FontStyle::Italic),
                            underline: (m & 4 != 0).then_some(UnderlineStyle {
                                thickness: px(1.),
                                ..Default::default()
                            }),
                            strikethrough: (m & 8 != 0).then_some(StrikethroughStyle {
                                thickness: px(1.),
                                ..Default::default()
                            }),
                            color: (m & 16 != 0).then_some(c(0x214fbd)),
                            background_color: if m & 32 != 0 {
                                Some(c(0xfff2a8))
                            } else if m & TABLE != 0 {
                                Some(c(0xeff4fc))
                            } else {
                                None
                            },
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            cx,
        );
    }
    fn encode(&self) -> String {
        if self.runs.is_empty() && self.priority == 0 && self.face == 0 && self.size == 12 {
            return String::new();
        }
        serde_json::to_string(self).expect("serializable text styles")
    }
}
// Запоминаем только нетронутый хвост нового письма. При переключении
// отправителя нельзя переписывать отредактированную подпись или черновик.
fn signature_edit(body: &str, old: &str, quote: &str, new: &str) -> Option<(Range<usize>, String)> {
    let written = body.strip_suffix(quote)?;
    let start = if old.is_empty() {
        written.len()
    } else {
        written.strip_suffix(old)?.strip_suffix("\n\n")?.len()
    };
    let text = if new.is_empty() {
        String::new()
    } else {
        format!("\n\n{new}")
    };
    Some((start..written.len(), text))
}

fn saved_signature(body: &str, snapshot: &str) -> Option<(String, String)> {
    let text = signatures::Signature::parse(snapshot).text;
    if text.is_empty() {
        return None;
    }
    let marker = format!("\n\n{text}");
    let mut matches = body.match_indices(marker.as_str()).filter_map(|(start, _)| {
        let rest = &body[start + marker.len()..];
        (rest.is_empty() || rest.starts_with('\n') || text.ends_with('\n')).then_some(rest)
    });
    let rest = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some((text, rest.to_string()))
}

// Пустые строки перед цитатой принадлежат письму. Не вставляем в черновик
// маркеры изображения и не меняем смещения форматирования при прокрутке.
fn logo_slot(body: &str, signature: &str) -> Option<(usize, usize)> {
    if signature.is_empty() {
        return None;
    }
    let marker = format!("\n\n{signature}");
    let mut matches = body.match_indices(&marker).filter_map(|(i, _)| {
        let end = i + marker.len();
        let rest = &body[end..];
        let breaks = rest.bytes().take_while(|&b| b == b'\n').count();
        if breaks == 0 && !rest.is_empty() {
            return None;
        }
        let rows = if breaks == rest.len() {
            3
        } else {
            breaks.saturating_sub(1)
        };
        Some((end, rows.min(3)))
    });
    let slot = matches.next()?;
    (slot.1 > 0 && matches.next().is_none()).then_some(slot)
}

fn signature_logo(letter: &Letter, cx: &App) -> Option<AnyElement> {
    if letter.snapshot.is_empty() {
        return None;
    }
    let sig = signatures::Signature::parse(&letter.snapshot);
    let input = letter.input.clone();
    let (end, rows) = logo_slot(&input.read(cx).value(), &sig.text)?;
    let line = f32::from(letter.format.size) * 1.9;
    let mut logo = sig.preview_at((line * rows as f32 - 4.).min(48.))?;
    Some(
        canvas(
            move |bounds, window, cx| {
                let state = input.read(cx);
                let last = state.range_to_bounds(&(end..end))?;
                let x = state.text_bounds()?.origin.x;
                let y = last.bottom() + px(2.);
                if y >= bounds.bottom() || y < bounds.top() {
                    return None;
                }
                logo.prepaint_as_root(
                    point(x, y),
                    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                    window,
                    cx,
                );
                Some(logo)
            },
            |_, logo, window, cx| {
                if let Some(mut logo) = logo {
                    logo.paint(window, cx);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

pub(super) struct Letter {
    signature: Option<(String, String)>,
    pub(super) snapshot: String,
    input: Entity<TextareaState>,
    format: Format,
    next: Option<(usize, u8)>,
    brush: Option<u8>,
    _watch: Subscription,
}
// Меняем только префиксы, начиная с последней строки. Смещения
// выделенного текста и индивидуальные начертания внутри строк сохраняются.
fn list_edits(value: &str, sel: Range<usize>, numbers: bool) -> Vec<(Range<usize>, String)> {
    let start = value[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    let end = if !sel.is_empty() && value[..sel.end].ends_with('\n') {
        sel.end - 1
    } else {
        value[sel.end..]
            .find('\n')
            .map_or(value.len(), |i| sel.end + i)
    };
    let mut at = start;
    let mut edits = vec![];
    let mut remove = true;
    for (i, line) in value[start..end].split('\n').enumerate() {
        let marker = if numbers {
            format!("{}. ", i + 1)
        } else {
            "• ".to_string()
        };
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let numbered = digits > 0 && line[digits..].starts_with(". ");
        let bullet = line.starts_with("• ");
        remove &= if numbers { numbered } else { bullet };
        let prefix = if numbered {
            digits + 2
        } else if bullet {
            "• ".len()
        } else {
            0
        };
        edits.push((at..at + prefix, marker));
        at += line.len() + 1;
    }
    if remove {
        for (_, prefix) in &mut edits {
            prefix.clear();
        }
    }
    edits
}
impl Letter {
    pub(super) fn prepend(&self, text: &str, win: &mut Window, cx: &mut Context<Desk>) {
        self.input.update(cx, |state, cx| {
            state.set_selected_range(0..0, cx);
            state.replace(format!("{text}\n\n"), win, cx);
            state.focus(win, cx);
        });
    }
    pub(super) fn values(&self, cx: &App) -> (String, String) {
        (
            self.input.read(cx).value().to_string(),
            self.format.encode(),
        )
    }
    fn mask(&self, cx: &App) -> u8 {
        let sel = self.input.read(cx).selected_range();
        if sel.is_empty() {
            if let Some((at, m)) = self.next
                && at == sel.start
            {
                return m;
            }
            self.format.at(sel.start.saturating_sub(1))
        } else {
            self.format.at(sel.start)
        }
    }
    fn apply(&mut self, bit: u8, paint: Option<u8>, win: &mut Window, cx: &mut Context<Desk>) {
        let range = self.input.read(cx).selected_range();
        if range.is_empty() {
            let current = self.mask(cx);
            self.next = Some((
                range.start,
                paint.map_or(current ^ bit, |m| current & TABLE | m & 63),
            ));
        } else {
            self.next = None;
            self.format.change(range, bit, paint);
        }
        self.input.update(cx, |state, cx| {
            self.format.decorate(state, cx);
            state.focus(win, cx);
        });
    }
    fn lines(&mut self, kind: u8, win: &mut Window, cx: &mut Context<Desk>) {
        let state = self.input.read(cx);
        let sel = state.selected_range();
        let value = state.value().to_string();
        let (r, text) = if kind == TABLE {
            let mut table = String::new();
            if sel.start > 0 && !value[..sel.start].ends_with('\n') {
                table.push('\n');
            }
            if sel.is_empty() {
                table.push_str("Столбец 1\tСтолбец 2\nЯчейка 1\tЯчейка 2");
            } else {
                for (i, line) in value[sel.clone()].split('\n').enumerate() {
                    if i > 0 {
                        table.push('\n');
                    }
                    table.push_str(line);
                    if !line.contains('\t') {
                        table.push_str("\t ");
                    }
                }
            }
            table.push('\n');
            self.next = Some((sel.start, TABLE));
            (sel, table)
        } else {
            let edits = list_edits(&value, sel, kind == 2);
            self.next = None;
            self.input.update(cx, |state, cx| {
                for (range, replacement) in edits.into_iter().rev() {
                    state.set_selected_range(range, cx);
                    state.replace(replacement, win, cx);
                }
                state.focus(win, cx);
            });
            return;
        };
        self.input.update(cx, |state, cx| {
            state.set_selected_range(r, cx);
            state.replace(text, win, cx);
            state.focus(win, cx);
        });
    }
}
impl Desk {
    pub(super) fn init_letter(
        &mut self,
        comp: &dsl::Component,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.letter.is_some() {
            return;
        }
        let field = |key: &str| {
            comp.fields
                .iter()
                .find(|f| f.name == key)
                .map(|f| f.value.clone())
                .unwrap_or_default()
        };
        let body = field("body");
        let snapshot = field("signature");
        let signature = if self.screen.starts_with("mail-client:draft~") {
            saved_signature(&body, &snapshot)
        } else {
            comp.fields
                .iter()
                .find(|f| f.name == "account")
                .and_then(|f| {
                    let at = f.options.iter().position(|v| v == &f.value)?;
                    let sig = signatures::Signature::parse(f.signatures.get(at)?).text;
                    let quote = if sig.is_empty() {
                        body.as_str()
                    } else {
                        body.strip_prefix("\n\n")?.strip_prefix(&sig)?
                    };
                    Some((sig, quote.to_string()))
                })
        };
        let mut format: Format = serde_json::from_str(&field("format")).unwrap_or_default();
        if !(9..=32).contains(&format.size) {
            format.size = 12;
        }
        format.face = format.face.min(2);
        format.priority = format.priority.min(2);
        format.runs.retain(|r| {
            r.start < r.end && body.is_char_boundary(r.start) && body.is_char_boundary(r.end)
        });
        let input = cx.new(|cx| {
            let input = TextareaState::new(win, cx);
            let input = if comp.id == "signature-editor" {
                input.auto_grow(2, 10)
            } else {
                input.rows(12)
            };
            let mut ed = input.soft_wrap(true)
                .default_value(body);
            format.decorate(&mut ed, cx);
            ed.set_selected_range(0..0, cx);
            ed
        });
        let watch = cx.subscribe(&input, |this, editor, ev: &InputEditsEvent, cx| {
            let Some(l) = this.letter.as_mut().filter(|l| l.input == editor) else {
                return;
            };
            for (edit, _) in ev.edits() {
                let start = edit.start_byte;
                let mask = l
                    .next
                    .take()
                    .filter(|(at, _)| *at == start)
                    .map(|(_, m)| m)
                    .unwrap_or_else(|| {
                        if edit.old_end_byte > start {
                            l.format.at(start)
                        } else {
                            l.format.at(start.saturating_sub(1))
                        }
                    });
                l.format
                    .edit(start..edit.old_end_byte, edit.new_end_byte, mask);
                if edit.new_end_byte > start {
                    l.next = Some((edit.new_end_byte, mask & 63));
                }
            }
            editor.update(cx, |ed, cx| l.format.decorate(ed, cx));
            cx.notify();
        });
        self.letter = Some(Letter {
            signature,
            snapshot,
            input,
            format,
            next: None,
            brush: None,
            _watch: watch,
        });
    }

    pub(super) fn write_bar(&self, comp: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = h_flex().items_center().min_w_0().flex_wrap().gap(px(5.));
        let addressed = ["to", "cc", "bcc"].iter().any(|name| {
            self.inputs
                .get(&Self::field_key("mail-editor", name))
                .is_some_and(|input| !input.read(cx).value().trim().is_empty())
        });
        for a in comp.actions.iter().chain(comp.submit.iter()) {
            let submit = a.clone();
            let fields = comp.fields.clone();
            let sending = a.action == "mail_draft_send";
            let mut b = Button::new(eid(format!("letter-{}", a.action)))
                .icon(Icon::default().path(if sending {
                    "icons/send.svg"
                } else {
                    "icons/save.svg"
                }))
                .when(sending, |b| b.label("Отправить"))
                .tooltip(s(&a.label))
                .accessibility_label(s(&a.label));
            b = if sending { b.primary() } else { b.ghost() };
            bar = bar.child(
                b.disabled(self.busy || sending && !addressed)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let params = this.collect("mail-editor", &fields, cx);
                        this.run(submit.clone(), params, false, w, cx)
                    })),
            );
        }
        bar.child(
            Button::new("compose-file")
                .ghost()
                .icon(Icon::default().path("icons/paperclip.svg"))
                .tooltip("Вложить файлы")
                .accessibility_label("Вложить файлы")
                .disabled(self.busy)
                .on_click(cx.listener(|this, _, _, cx| this.choose_files(cx))),
        )
        .into_any_element()
    }
    pub(super) fn letter_form(&self, comp: &dsl::Component, cx: &mut Context<Self>) -> AnyElement {
        let Some(letter) = self.letter.as_ref() else {
            return div().into_any_element();
        };
        let signature = comp.id == "signature-editor";
        let mut col = v_flex()
            .w_full()
            .min_w(px(0.))
            .when(!signature, |d| d.flex_1())
            .min_h(px(0.))
            .bg(c(pal::CARD));
        let form = "mail-editor";
        let mut foot = v_flex().gap(px(5.));
        let logo = signature_logo(letter, cx);
        for f in &comp.fields {
            let name = f.name.as_str();
            if matches!(name, "body" | "format" | "signature") {
                continue;
            }
            if name == "desk_files" {
                if !self.attachments.is_empty() {
                    foot = foot.child(self.attachment_field(cx))
                }
                continue;
            }
            if name.starts_with("keep_") {
                foot = foot.child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(self.control(form, f, cx))
                        .child(text(&f.label, 13., pal::TEXT)),
                );
                continue;
            }
            let key = Self::field_key(form, name);
            if matches!(name, "cc" | "bcc") && f.more && !self.more.contains(&key) {
                continue;
            }
            let mut line = h_flex()
                .items_center()
                .w_full()
                .min_h(px(40.))
                .flex_none()
                .px(px(15.))
                .gap(px(6.))
                .py(px(5.))
                .border_b_1()
                .border_color(c(pal::SUBTLE))
                .child(div().w(px(72.)).flex_none().child(text(
                    match name {
                        "account" => "От",
                        "bcc" => "СК",
                        _ => &f.label,
                    },
                    14.,
                    pal::MUTED,
                )));
            if name == "account" {
                let current = self.values.get(&key).unwrap_or(&f.value);
                let at = f.options.iter().position(|v| v == current).unwrap_or(0);
                let title = f
                    .option_labels
                    .get(at)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(current);
                let mut box_ = v_flex().min_w(px(0.)).flex_1();
                if f.options.len() < 2 {
                    box_ = box_.child(text(title, 14., pal::TEXT).truncate())
                } else {
                    let k = key.clone();
                    box_ = box_.child(
                        h_flex()
                            .id("letter-account")
                            .gap(px(6.))
                            .items_center()
                            .cursor_pointer()
                            .child(text(title, 14., pal::TEXT).flex_1().min_w(px(0.)).truncate())
                            .child(Icon::default().path("icons/chevron-down.svg").size(px(15.)).flex_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.more.remove(&k) {
                                    this.more.insert(k.clone());
                                }
                                cx.notify()
                            })),
                    );
                    if self.more.contains(&key) {
                        let mut choices = v_flex()
                            .w_full()
                            .id("choose-from")
                            .max_h(px(185.))
                            .overflow_y_scroll();
                        for (i, val) in f.options.iter().enumerate() {
                            if f.disabled.contains(val) {
                                continue;
                            }
                            let k = key.clone();
                            let v = val.clone();
                            let switching_sender = val != current;
                            let next_signature = f.signatures.get(i).cloned().unwrap_or_default();
                            let label = f
                                .option_labels
                                .get(i)
                                .filter(|s| !s.is_empty())
                                .unwrap_or(val);
                            choices = choices.child(
                                div()
                                    .id(eid(format!("sender-{i}")))
                                    .cursor_pointer()
                                    .p(px(7.))
                                    .hover(|d| d.bg(c(pal::ACCENT_BG)))
                                    .child(text(label, 13., pal::TEXT))
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        if switching_sender
                                            && let Some(letter) = &mut this.letter
                                            && let Some((old, quote)) = &mut letter.signature
                                        {
                                            let sig = signatures::Signature::parse(&next_signature).text;
                                            letter.snapshot = next_signature.clone();
                                            if *old != sig {
                                                let state = letter.input.read(cx);
                                                let value = state.value().to_string();
                                                if let Some((at, text)) =
                                                    signature_edit(&value, old, quote, &sig)
                                                {
                                                    let cursor =
                                                        state.selected_range().start.min(at.start);
                                                    letter.input.update(cx, |ed, cx| {
                                                        ed.set_selected_range(at, cx);
                                                        ed.replace(text, win, cx);
                                                        ed.set_selected_range(cursor..cursor, cx);
                                                    });
                                                    *old = sig.clone();
                                                } else {
                                                    // Подпись стала частью набранного текста.
                                                    letter.signature = None;
                                                    letter.snapshot.clear();
                                                    this.info = Some(
                                                        "Проверьте подпись после смены ящика."
                                                            .into(),
                                                    );
                                                }
                                            }
                                        } else if switching_sender
                                            && let Some(letter) = &mut this.letter
                                            && !letter.snapshot.is_empty()
                                        {
                                            letter.snapshot.clear();
                                            this.info = Some(
                                                "Проверьте подпись после смены ящика.".into(),
                                            );
                                        }
                                        this.cancel_people();
                                        this.values.insert(k.clone(), v.clone());
                                        this.more.remove(&k);
                                        cx.notify()
                                    })),
                            );
                        }
                        box_ = box_.child(choices);
                    }
                }
                line = line.child(box_);
            } else if let Some(input) = self.inputs.get(&key) {
                line = line.child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(input).appearance(false).disabled(self.busy)),
                );
            }
            if name == "to" {
                for (k, name, tip) in [
                    ("cc", "Копия", "Добавить копию"),
                    ("bcc", "СК", "Добавить скрытую копию"),
                ] {
                    let key = Self::field_key(form, k);
                    if self.more.contains(&key)
                        || comp.fields.iter().any(|v| v.name == k && !v.more)
                    {
                        continue;
                    }
                    line = line.child(
                        Button::new(eid(format!("show-{k}")))
                            .ghost()
                            .small()
                            .label(name)
                            .tooltip(tip)
                            .accessibility_label(tip)
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.more.insert(key.clone());
                                if let Some(e) = this.inputs.get(&key) {
                                    e.update(cx, |i, cx| i.focus(win, cx));
                                }
                                cx.notify()
                            })),
                    );
                }
            }
            if name == "subject" {
                let level = ["Важность", "Высокая", "Низкая"][letter.format.priority as usize];
                line = line.child(
                    Button::new("priority")
                        .small()
                        .ghost()
                        .label(level)
                        .icon(Icon::default().path("icons/flag.svg"))
                        .tooltip("Изменить важность")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(l) = &mut this.letter {
                                l.format.priority = (l.format.priority + 1) % 3;
                            }
                            cx.notify()
                        })),
                );
            }
            col = col.child(line);
            if let Some(menu) = self.people_menu(&key,cx) {
                col = col.child(div().pl(px(76.)).pr(px(12.)).pb(px(4.)).child(menu));
            }
        }
        let mut tools = h_flex()
            .w_full()
            .flex_none()
            .px(px(10.))
            .border_b_1()
            .border_color(c(pal::SUBTLE))
            .flex_wrap()
            .items_center()
            .gap(px(1.))
            .py(px(8.));
        let faces = ["Arial", "Georgia", "Courier New"];
        let face = faces[letter.format.face as usize];
        let size = letter.format.size;
        tools = tools
            .child(
                Button::new("font")
                    .small()
                    .ghost()
                    .label(face)
                    .disabled(self.busy)
                    .tooltip("Сменить шрифт письма")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(l) = &mut this.letter {
                            l.format.face = (l.format.face + 1) % 3;
                        }
                        cx.notify()
                    })),
            )
            .child(
                Button::new("pt")
                    .small()
                    .ghost()
                    .label(s(&size.to_string()))
                    .disabled(self.busy)
                    .tooltip("Размер шрифта в пунктах")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(l) = &mut this.letter {
                            l.format.size = match l.format.size {
                                10 => 12,
                                12 => 14,
                                14 => 16,
                                16 => 18,
                                _ => 10,
                            };
                        }
                        cx.notify()
                    })),
            );
        let mask = letter.mask(cx);
        for (bit, icon, hint) in [
            (1, "bold", "Полужирный"),
            (2, "italic", "Курсив"),
            (4, "underline", "Подчёркнутый"),
            (8, "strikethrough", "Зачёркнутый"),
            (16, "baseline", "Синий текст"),
            (32, "highlighter", "Выделить жёлтым"),
            (0, "remove-formatting", "Снять оформление"),
            (101, "paintbrush", "Копировать оформление"),
            (102, "list", "Маркированный список"),
            (103, "list-ordered", "Нумерованный список"),
            (
                104,
                "table-2",
                "Вставить таблицу или преобразовать выделенные строки",
            ),
        ] {
            if matches!(bit, 1 | 16 | 102) {
                tools = tools.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(17.))
                        .mx(px(2.))
                        .bg(c(pal::BORDER)),
                );
            }
            let tip = if bit == 101 && letter.brush.is_some() {
                "Применить скопированное оформление"
            } else {
                hint
            };
            tools = tools.child(
                Button::new(eid(format!("fmt-{bit}")))
                    .small()
                    .ghost()
                    .tooltip(tip)
                    .accessibility_label(tip)
                    .disabled(self.busy)
                    .icon(
                        Icon::default()
                            .path(s(&format!("icons/{icon}.svg")))
                            .size(px(17.)),
                    )
                    .selected(bit <= 32 && mask & bit != 0 || bit == 101 && letter.brush.is_some())
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if let Some(l) = &mut this.letter {
                            match bit {
                                0 => l.apply(0, Some(0), win, cx),
                                101 => {
                                    if let Some(m) = l.brush.take() {
                                        l.apply(0, Some(m), win, cx)
                                    } else {
                                        l.brush = Some(l.mask(cx));
                                    }
                                }
                                102 => l.lines(1, win, cx),
                                103 => l.lines(2, win, cx),
                                104 => l.lines(TABLE, win, cx),
                                _ => l.apply(bit, None, win, cx),
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        col.child(tools)
            .child(
                div()
                    .id("attached-files")
                    .max_h(px(106.))
                    .flex_none()
                    .overflow_y_scroll()
                    .px(px(14.))
                    .child(foot),
            )
            .child(
                div().relative().w_full().min_w(px(0.))
                    .when(!signature, |d| d.flex_1().min_h(px(128.)).overflow_hidden()).child(
                    Textarea::new(&letter.input)
                        .when(!signature, |input| input.h(relative(1.)))
                        .w_full()
                        .appearance(false)
                        .bordered(false)
                        .readonly(self.busy)
                        .font_family(face)
                        .text_size(px(f32::from(size) * 4. / 3.))
                        .line_height(px(f32::from(size) * 1.9))
                        .px(px(16.))
                        .pt(px(12.))
                        .pb(px(if signature { 2. } else { 12. }))
                        .aria_label(if signature {
                            "Текст подписи"
                        } else {
                            "Текст письма"
                        }),
                ).children(logo),
            )
            .when(form == comp.id, |d| {
                d.child(
                    h_flex()
                        .flex_none()
                        .w_full()
                        .py(px(10.))
                        .px(px(14.))
                        .border_t_1()
                        .border_color(c(pal::BORDER))
                        .child(self.write_bar(comp, cx)),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Format, list_edits};
    #[test]
    fn list_toggles_selected_lines_without_rewriting_words() {
        let mut body = String::from("План\nСтол\nСтул\nКонец");
        for (numbered, expected) in [
            (false, "• Стол\n• Стул"),
            (true, "1. Стол\n2. Стул"),
            (true, "Стол\nСтул"),
        ] {
            let range = body.find('\n').unwrap() + 1..body.find("Конец").unwrap();
            for (r, marker) in list_edits(&body, range, numbered).into_iter().rev() {
                body.replace_range(r, &marker);
            }
            assert_eq!(body, format!("План\n{expected}\nКонец"));
        }
    }
    #[test]
    fn signature_logo_stays_in_the_gap_before_the_quote() {
        let sig = "С уважением,\nАвтор";
        let start = format!("Письмо\n\n{sig}");
        assert_eq!(super::logo_slot(&start, sig), Some((start.len(), 3)));
        assert_eq!(super::logo_slot(&format!("{start}\n\nЦитата"), sig), Some((start.len(), 1)));
        for suffix in ["\nЦитата", " правка", "\n\nС уважением,\nАвтор"] {
            assert_eq!(super::logo_slot(&format!("{start}{suffix}"), sig), None);
        }
    }
    #[test]
    fn signatures_follow_sender() {
        use super::signature_edit;
        let quote = "\n\n> Исходное письмо";
        let mut body = format!("Добрый день!\n\nИван{quote}");
        for (old, new) in [
            ("Иван", "С уважением,\nОля"),
            ("С уважением,\nОля", ""),
            ("", "Пётр"),
        ] {
            let (r, text) = signature_edit(&body, old, quote, new).unwrap();
            body.replace_range(r, &text);
            assert!(body.starts_with("Добрый день!"));
            assert!(body.ends_with(quote));
        }
        assert_eq!(body, format!("Добрый день!\n\nПётр{quote}"));
        assert!(signature_edit(&body, "Иван", quote, "Оля").is_none());
    }
    #[test]
    fn saved_signature_changes_only_its_original_block() {
        use super::{saved_signature, signature_edit};
        let snapshot = r#"{"name":"Рабочая","text":"Анна"}"#;
        let mut body = "Черновик\n\nАнна\n\n> Исходное письмо".to_string();
        let (old, quote) = saved_signature(&body, snapshot).unwrap();
        assert_eq!(body, "Черновик\n\nАнна\n\n> Исходное письмо");
        let (span, replacement) = signature_edit(&body, &old, &quote, "Анна Иванова").unwrap();
        body.replace_range(span, &replacement);
        assert_eq!(body, "Черновик\n\nАнна Иванова\n\n> Исходное письмо");
        assert!(saved_signature(&body, snapshot).is_none());
        assert!(saved_signature("Черновик\n\nАнна\n\nАнна", snapshot).is_none());
        assert!(saved_signature("Черновик без подписи", "").is_none());
    }
    #[test]
    fn overlap_utf8_and_replacement() {
        let mut f = Format::default();
        f.change(0..10, 1, None);
        f.change(4..12, 2, None);
        assert_eq!(f.at(2), 1);
        assert_eq!(f.at(6), 3);
        assert_eq!(f.at(11), 2);
        f.edit(2..8, 4, 0);
        assert_eq!(f.at(2), 0);
        assert_eq!(f.at(4), 3);
        assert_eq!(f.at(6), 2);
        assert_eq!(f.at(8), 0);
        assert_eq!(serde_json::from_str::<Format>(&f.encode()).unwrap(), f);
        f.change(0..8, 0, Some(0));
        assert!(f.runs.is_empty());
    }
}
