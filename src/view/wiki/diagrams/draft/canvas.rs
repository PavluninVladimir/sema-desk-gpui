use super::*;

pub(super) struct Canvas {
    before_insert: Option<String>,
    tool: Tool,
}
enum Tool {
    Draw(draw_app::DrawApp),
    Embedded(native::Session),
}

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn sema_diagram_open_linked(
            index: *const c_char,
            raw: *const c_char,
            limit: usize,
            title: *const c_char,
            processes: *const c_char,
        ) -> i32;
        fn sema_diagram_switch_bpmn(
            raw: *const c_char,
            limit: usize,
            processes: *const c_char,
        ) -> i32;
        fn sema_diagram_poll() -> i32;
        fn sema_diagram_target() -> *const c_char;
        fn sema_diagram_result() -> *const c_char;
        fn sema_diagram_close();
    }
    pub struct Session;
    impl Session {
        pub fn open(
            raw: &str,
            limit: usize,
            entry: &str,
            title: &str,
            processes: &str,
        ) -> Option<Self> {
            let exe = std::env::current_exe().ok()?;
            let path = exe
                .parent()?
                .parent()?
                .join("Resources/excalidraw")
                .join(entry);
            let title = CString::new(title).ok()?;
            let processes = CString::new(processes).ok()?;
            let index = CString::new(path.to_str()?).ok()?;
            let scene = CString::new(raw).ok()?;
            // All strings are copied by the native window on the UI thread.
            (unsafe {
                sema_diagram_open_linked(
                    index.as_ptr(),
                    scene.as_ptr(),
                    limit,
                    title.as_ptr(),
                    processes.as_ptr(),
                )
            } == 1)
                .then(|| Self)
        }
        pub fn switch(self, raw: &str, limit: usize, processes: &str) -> Option<Self> {
            let raw = CString::new(raw).ok()?;
            let catalog = CString::new(processes).ok()?;
            // Both strings are copied before the main-thread bridge returns.
            (unsafe { sema_diagram_switch_bpmn(raw.as_ptr(), limit, catalog.as_ptr()) } == 1)
                .then_some(self)
        }
        pub fn target(&self) -> Option<String> {
            // The session owns this string until close, just like the XML result.
            unsafe {
                let p = sema_diagram_target();
                if p.is_null() {
                    None
                } else {
                    Some(CStr::from_ptr(p).to_str().ok()?.to_owned())
                }
            }
        }
        pub fn poll(&self) -> Result<Option<String>, ()> {
            // The native session owns the result until close. Copy before dropping it.
            unsafe {
                match sema_diagram_poll() {
                    0 => Ok(None),
                    2 => Ok(Some(String::new())),
                    1 => {
                        let p = sema_diagram_result();
                        if p.is_null() {
                            return Err(());
                        }
                        Ok(Some(CStr::from_ptr(p).to_str().map_err(|_| ())?.to_owned()))
                    }
                    _ => Err(()),
                }
            }
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe { sema_diagram_close() }
        }
    }
}
#[cfg(not(target_os = "macos"))]
mod native {
    pub struct Session;
    impl Session {
        pub fn switch(self, _: &str, _: usize, _: &str) -> Option<Self> {
            None
        }
        pub fn open(_: &str, _: usize, _: &str, _: &str, _: &str) -> Option<Self> {
            None
        }
        pub fn target(&self) -> Option<String> {
            None
        }
        pub fn poll(&self) -> Result<Option<String>, ()> {
            Err(())
        }
    }
}

fn entry_key(p: &dsl::DiagramEntry) -> String {
    format!("sema_{}_{}", p.page_id, p.process_id)
}
fn process_key(page: &str, xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let id = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("process"))?
        .attribute("id")?;
    Some(format!("sema_{page}_{id}"))
}

fn patch(
    body: &str,
    block: &Block,
    original: &str,
    before: Option<&str>,
    code: &str,
) -> Result<(Range<usize>, String), &'static str> {
    let conflict = "Документ изменился или схема пересекает границу блока. Правки не применены.";
    let size = "Вместе со схемой страница превышает 128 КБ. Уменьшите схему.";
    let code = code.trim_end_matches(['\r', '\n']);
    if code.len() > 128 * 1024 {
        return Err(size);
    }
    if code.trim().is_empty() {
        return Err("Пустая схема. Документ не изменён.");
    }
    if block.kind == Kind::Sketch
        && !serde_json::from_str::<serde_json::Value>(code).is_ok_and(|v| v["elements"].is_array())
    {
        return Err("Не удалось прочитать фигуры Excalidraw.");
    }
    if block.kind == Kind::Bpmn
        && !roxmltree::Document::parse_with_options(
            code,
            roxmltree::ParsingOptions {
                nodes_limit: 25000,
                ..Default::default()
            },
        )
        .is_ok_and(|doc| doc.root_element().has_tag_name("definitions"))
    {
        return Err("Не удалось прочитать процесс BPMN.");
    }
    let at = block.code.start;
    if let Some(prior) = before {
        if prior != body {
            return Err(conflict);
        }
        let (mut text, range) = insertion(body, at, block.kind).ok_or(conflict)?;
        text.replace_range(range.start - at..range.end - at, code);
        if body.len() + text.len() > 128 * 1024 {
            return Err(size);
        }
        let mut next = body.to_owned();
        next.insert_str(at, &text);
        if !blocks(&next).iter().any(|b| {
            b.kind == block.kind
                && b.code.start == range.start
                && next.get(b.code.clone()) == Some(code)
        }) {
            return Err(conflict);
        }
        Ok((at..at, text))
    } else {
        if !valid(body, block, original, code) {
            return Err(conflict);
        }
        if body.len() - block.code.len() + code.len() > 128 * 1024 {
            return Err(size);
        }
        Ok((block.code.clone(), code.into()))
    }
}

impl Desk {
    pub(in crate::view::wiki) fn open_canvas(
        &mut self,
        block: Block,
        original: String,
        before_insert: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.wiki.diagram_edit.is_some() {
            return;
        }
        let Some(e) = &self.wiki.editor else { return };
        let overhead = if let Some(body) = &before_insert {
            let Some((text, range)) = insertion(body, block.code.start, block.kind) else {
                return;
            };
            body.len() + text.len() - range.len()
        } else {
            e.body
                .read(cx)
                .value()
                .len()
                .saturating_sub(block.code.len())
        };
        let limit = (128usize * 1024).saturating_sub(overhead);
        let mut original = original;
        let mut processes = Vec::new();
        if block.kind == Kind::Bpmn {
            if before_insert.is_some() {
                let Ok(random) = getrandom::u64() else {
                    self.error = Some("Не удалось создать номер процесса.".into());
                    cx.notify();
                    return;
                };
                original = original.replace("Process_1", &format!("Process_{random:016x}"));
            }
            if let Some(w) = self.doc.as_ref().and_then(|d| d.wiki.as_ref()) {
                let own = process_key(&e.page.id, &original);
                for p in &w.processes {
                    let key = entry_key(p);
                    if Some(&key) == own.as_ref() {
                        continue;
                    }
                    processes.push(serde_json::json!({"key":key,"xml":p.xml,"title":p.title,"project":p.project,"name":p.name,"back":self.wiki.process_history.last()==Some(&key)}));
                }
            }
        }
        let tool = match block.kind.launch {
            Launch::Draw => draw_app::open(&original).map(Tool::Draw),
            Launch::Local(entry) => {
                let catalog = serde_json::Value::Array(processes).to_string();
                match self.wiki.process_window.take() {
                    Some(Draft {
                        input:
                            Surface::Visual(Canvas {
                                tool: Tool::Embedded(session),
                                ..
                            }),
                        ..
                    }) if block.kind == Kind::Bpmn => session.switch(&original, limit, &catalog),
                    _ => {
                        native::Session::open(&original, limit, entry, block.kind.label(), &catalog)
                    }
                }
            }
            .map(Tool::Embedded)
            .ok_or_else(|| {
                format!(
                    "Не удалось открыть {}. Нужна сборка Desk для Mac со встроенным редактором.",
                    block.kind.label()
                )
            }),
            _ => return,
        };
        let tool = match tool {
            Ok(t) => t,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.error = None;
        self.wiki.advice.clear();
        let embedded = matches!(tool, Tool::Embedded(_));
        self.wiki.diagram_edit = Some(Draft {
            block,
            original,
            input: Surface::Visual(Canvas {
                before_insert,
                tool,
            }),
        });
        cx.notify();
        if embedded {
            cx.spawn_in(win, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    let Ok(true) = this.update_in(cx, |this, win, cx| {
                        let Some(Draft {
                            input:
                                Surface::Visual(Canvas {
                                    tool: Tool::Embedded(session),
                                    ..
                                }),
                            ..
                        }) = &this.wiki.diagram_edit
                        else {
                            return false;
                        };
                        match session.poll() {
                            Ok(None) => return true,
                            Ok(Some(raw)) if !raw.is_empty() => this.apply_canvas(raw, win, cx),
                            outcome => {
                                this.end_canvas();
                                if outcome.is_err() {
                                    this.error = Some(
                                        "Окно редактора недоступно. Документ не изменён.".into(),
                                    )
                                }
                                cx.notify();
                            }
                        }
                        false
                    }) else {
                        break;
                    };
                }
            })
            .detach();
        }
    }
    fn end_canvas(&mut self) {
        if let Some(Draft {
            input:
                Surface::Visual(Canvas {
                    tool: Tool::Draw(app),
                    ..
                }),
            ..
        }) = self.wiki.diagram_edit.take()
        {
            app.cleanup()
        }
        self.error = None;
    }
    fn apply_canvas(&mut self, raw: String, win: &mut Window, cx: &mut Context<Self>) {
        let (Some(e), Some(d)) = (&self.wiki.editor, &self.wiki.diagram_edit) else {
            return;
        };
        let Surface::Visual(canvas) = &d.input else {
            return;
        };
        let body = e.body.read(cx).value();
        let (range, text) = match patch(
            &body,
            &d.block,
            &d.original,
            canvas.before_insert.as_deref(),
            &raw,
        ) {
            Ok(p) => p,
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
                return;
            }
        };
        let link = match &canvas.tool {
            Tool::Embedded(session) if d.block.kind == Kind::Bpmn => {
                session.target().and_then(|key| {
                    let own = process_key(&e.page.id, &raw)?;
                    let dest = self
                        .doc
                        .as_ref()?
                        .wiki
                        .as_ref()?
                        .processes
                        .iter()
                        .find(|p| entry_key(p) == key && key != own)?;
                    Some((own, key, dest.page_id.clone(), dest.page_id == e.page.id))
                })
            }
            _ => None,
        };
        let changed = body.get(range.clone()) != Some(text.as_str());
        if changed {
            if e.page.version == 0 && body.is_empty() && e.title.read(cx).value().trim().is_empty()
            {
                let name = format!("Новая схема · {}", d.block.kind.label());
                e.title
                    .update(cx, |field, cx| field.set_value(name, win, cx));
            }
            e.body.update(cx, |b, cx| {
                b.set_selections(vec![(range, false)], cx);
                b.replace(text, win, cx);
                properties::fold(b, self.wiki.source, cx);
            });
        }
        self.wiki.show_code.clear();
        if link.is_some() {
            // Transfer ownership across the document save, including inter-page navigation.
            self.wiki.process_window = self.wiki.diagram_edit.take();
            self.error = None;
        } else {
            self.end_canvas();
        }
        self.wiki.reading = true;
        if changed {
            self.wiki_changed(cx)
        } else {
            cx.notify()
        }
        if let Some((own, key, id, same)) = link {
            let history = &mut self.wiki.process_history;
            if history.last() == Some(&key) {
                history.pop();
            } else {
                if history.len() >= 64 {
                    history.remove(0);
                }
                history.push(own);
            }
            if same {
                self.open_process_key(&key, win, cx);
                self.wiki.process_window = None;
            } else {
                self.wiki.process_target = Some((id.clone(), key));
                self.navigate(format!("{ROOT}:edit:{id}"), cx);
            }
        }
    }
    pub(in crate::view::wiki) fn open_process_key(
        &mut self,
        key: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = &self.wiki.editor else { return };
        let body = e.body.read(cx).value();
        let mut matches = blocks(&body).into_iter().filter(|b| {
            b.kind == Kind::Bpmn
                && process_key(&e.page.id, &body[b.code.clone()]).as_deref() == Some(key)
        });
        if let Some(block) = matches.next()
            && matches.next().is_none()
        {
            self.wiki.reading = true;
            self.start_diagram(block, win, cx);
        } else {
            self.wiki.reading = true;
            self.error = Some("Связанный процесс удалён или его номер неоднозначен.".into());
            cx.notify();
        }
    }
    pub(super) fn canvas_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let d = self.wiki.diagram_edit.as_ref().unwrap();
        let draw = d.block.kind == Kind::Draw;
        let mut actions = h_flex().gap(px(8.)).child(
            Button::new("canvas-cancel")
                .ghost()
                .label("Отмена")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.end_canvas();
                    cx.notify()
                })),
        );
        if draw {
            actions = actions.child(
                Button::new("apply-draw")
                    .primary()
                    .label("Применить к документу")
                    .on_click(cx.listener(|this, _, win, cx| {
                        let Some(Draft {
                            input:
                                Surface::Visual(Canvas {
                                    tool: Tool::Draw(app),
                                    ..
                                }),
                            ..
                        }) = &this.wiki.diagram_edit
                        else {
                            return;
                        };
                        match app.read() {
                            Ok(raw) => this.apply_canvas(raw, win, cx),
                            Err(e) => {
                                this.error = Some(e);
                                cx.notify()
                            }
                        }
                    })),
            );
        }
        let mut panel = v_flex()
            .p(px(24.))
            .gap(px(14.))
            .child(text(d.block.kind.label(), 20., pal::TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(text(
                if draw {
                    "Сохраните схему в окне draw.io (⌘S), вернитесь сюда и примените изменения."
                } else {
                    "Сохраните схему в окне графического редактора."
                },
                15.,
                pal::MUTED,
            ));
        if let Some(error) = &self.error {
            panel = panel.child(text(error, 14., pal::TEXT))
        }
        panel.child(actions).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Kind, blocks, patch};
    #[test]
    fn insert_reopen_and_edit_only_selected_canvas() {
        for kind in [Kind::Draw, Kind::Sketch, Kind::Bpmn] {
            let mut body = "Вступление\nИтог".to_owned();
            let at = "Вступление".len();
            let b = Block {
                kind,
                code: at..at,
                range: at..at,
            };
            let scene = kind.template();
            assert!(patch(&body, &b, scene, Some("другой текст"), scene).is_err());
            let (r, text) = patch(&body, &b, scene, Some(&body), scene).unwrap();
            body.replace_range(r, &text);
            let block = blocks(&body).remove(0);
            assert_eq!(&body[block.code.clone()], scene);
            let updated = scene
                .replace("Источник", "Начало")
                .replace("Новый блок", "Начало")
                .replace("Действие", "Задача");
            let (r, text) = patch(&body, &block, scene, None, &updated).unwrap();
            body.replace_range(r, &text);
            assert_eq!(&body[blocks(&body)[0].code.clone()], updated);
            assert!(body.starts_with("Вступление\n") && body.ends_with("\nИтог"));
            assert!(patch(&body, &block, scene, None, scene).is_err());
        }
    }
    #[test]
    fn rejects_nested_or_oversize_canvas() {
        let at = 9;
        let b = Block {
            kind: Kind::Draw,
            code: at..at,
            range: at..at,
        };
        for body in ["```plain\nbody\n```".to_string(), "a".repeat(128 * 1024)] {
            assert!(patch(&body, &b, "", Some(&body), Kind::Draw.template()).is_err());
        }
    }
}
