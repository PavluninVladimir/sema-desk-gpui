// Локальный структурный просмотр. Схема остаётся обычным фрагментом Markdown.
// Данные из файла не исполняются и не используются как URL.
use super::*;
mod draft;
mod draw_app;
pub(crate) mod draw_edit;
mod draw_menu;
mod draw_view;
pub(super) use draw_menu::DrawMenu;
mod fullscreen;
mod graph;
pub(super) mod legacy;
pub(super) mod native;
mod notation;
pub(super) use fullscreen::Fullscreen;

pub(super) use draft::Draft;

use std::ops::Range;

pub(super) use crate::diagram_modules::Kind;
use crate::diagram_modules::Launch;
#[derive(Clone, Debug)]
pub(super) struct Block {
    pub kind: Kind,
    pub range: Range<usize>,
    pub code: Range<usize>,
}
pub(super) fn blocks(body: &str) -> Vec<Block> {
    let offset = properties::end(body);
    let Ok(markdown::mdast::Node::Root(tree)) =
        markdown::to_mdast(&body[offset..], &markdown::ParseOptions::gfm())
    else {
        return vec![];
    };
    tree.children
        .iter()
        .filter_map(|node| {
            let markdown::mdast::Node::Code(code) = node else {
                return None;
            };
            let lang = code.lang.as_ref()?.to_ascii_lowercase();
            let kind = Kind::resolve(&lang)?;
            let pos = code.position.as_ref()?;
            let range = offset + pos.start.offset..offset + pos.end.offset;
            let raw = body.get(range.clone())?;
            let start = range.start + raw.find('\n')? + 1;
            let end = raw
                .rfind('\n')
                .filter(|&i| {
                    raw[i + 1..].trim_start().starts_with(
                        ["`", "~"]
                            .into_iter()
                            .find(|v| raw.starts_with(v))
                            .unwrap_or("`"),
                    )
                })
                .map_or(range.end, |i| range.start + i);
            Some(Block {
                kind,
                code: start..end.max(start),
                range,
            })
        })
        .collect()
}

#[derive(Default, Debug)]
struct Diagram {
    positions: std::collections::HashMap<String, (f32, f32)>,
    terminals: HashSet<String>,
    gateways: HashSet<String>,
    nodes: Vec<(String, String)>,
    links: Vec<(String, String, String)>,
}
impl Diagram {
    fn node(&mut self, id: &str, label: &str) {
        if id.is_empty() {
            return;
        }
        if let Some((_, old)) = self.nodes.iter_mut().find(|(k, _)| k == id) {
            if !label.is_empty() {
                *old = label.into()
            }
        } else if self.nodes.len() < 65 {
            self.nodes
                .push((id.into(), if label.is_empty() { id } else { label }.into()))
        }
    }
    fn edge(&mut self, a: &str, b: &str, label: &str) {
        if !a.is_empty() && !b.is_empty() && self.links.len() < 97 {
            self.links.push((a.into(), b.into(), label.into()))
        }
    }
    fn title(&self, id: &str) -> Option<&str> {
        self.nodes
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v.as_str())
    }
    fn parse(kind: Kind, code: &str) -> Option<Self> {
        if code.len() > 512 * 1024 {
            return None;
        }
        let mut d = Self::default();
        match kind {
            Kind::Mermaid => d.flow(code)?,
            Kind::Sketch => d.sketch(code)?,
            Kind::Draw => d.xml(&draw_app::expanded(code).ok()?, kind)?,
            Kind::Bpmn => d.xml(code, kind)?,
            Kind::Swagger => {
                let spec: serde_json::Value = serde_yaml_ng::from_str(code).ok()?;
                for (path, item) in spec.get("paths")?.as_object()? {
                    for method in [
                        "get", "post", "put", "patch", "delete", "options", "head", "trace",
                    ] {
                        if item[method].is_object() {
                            let label = format!("{} {}", method.to_ascii_uppercase(), path);
                            d.node(&label, &label);
                        }
                    }
                }
            }
            _ => return None,
        }
        if d.nodes.is_empty()
            || d.nodes.len() > 64
            || d.links.len() > 96
            || d.links
                .iter()
                .any(|(a, b, _)| d.title(a).is_none() || d.title(b).is_none())
        {
            return None;
        }
        Some(d)
    }
    fn flow(&mut self, code: &str) -> Option<()> {
        let mut lines = code
            .split(['\n', ';'])
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("%%"));
        let first = lines.next()?.split_whitespace().next()?;
        if !matches!(first, "flowchart" | "graph") {
            return None;
        }
        static NODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"^([\w-]+)(?:\[(.*)\]|\((.*)\)|\{(.*)\})?$").unwrap()
        });
        for line in lines {
            let mut previous = None;
            for token in line.split("-->") {
                let token = token.trim();
                let (label, token) = if let Some(rest) = token.strip_prefix('|') {
                    rest.split_once('|')?
                } else {
                    ("", token)
                };
                let caps = NODE.captures(token.trim())?;
                let id = caps.get(1)?.as_str();
                if caps.get(4).is_some() {
                    self.gateways.insert(id.into());
                }
                let name = (2..=4)
                    .find_map(|i| caps.get(i))
                    .map(|m| m.as_str().trim_matches('"'))
                    .unwrap_or("");
                self.node(id, name);
                if let Some(a) = previous {
                    self.edge(a, id, label)
                }
                previous = Some(id);
            }
        }
        Some(())
    }
    fn xml(&mut self, code: &str, kind: Kind) -> Option<()> {
        let doc = roxmltree::Document::parse_with_options(
            code,
            roxmltree::ParsingOptions {
                nodes_limit: 25000,
                ..Default::default()
            },
        )
        .ok()?;
        for n in doc.descendants().filter(|n| n.is_element()) {
            let attr = |k: &str| n.attribute(k).unwrap_or("");
            let tag = n.tag_name().name();
            if kind == Kind::Bpmn {
                if tag.ends_with("Gateway") {
                    self.gateways.insert(attr("id").into());
                }
                if matches!(tag, "startEvent" | "endEvent") {
                    self.terminals.insert(attr("id").into());
                }
                match tag {
                    "sequenceFlow" | "messageFlow" => {
                        self.edge(attr("sourceRef"), attr("targetRef"), attr("name"))
                    }
                    "task"
                    | "subProcess"
                    | "callActivity"
                    | "intermediateCatchEvent"
                    | "intermediateThrowEvent"
                    | "startEvent"
                    | "endEvent"
                    | "boundaryEvent" => self.node(attr("id"), attr("name")),
                    v if v.ends_with("Task") || v.ends_with("Gateway") => {
                        self.node(attr("id"), attr("name"))
                    }
                    _ => {}
                }
            } else if tag == "mxCell" {
                if attr("vertex") == "1" {
                    self.node(attr("id"), attr("value"));
                    if let Some(g) = n.children().find(|c| {
                        c.has_tag_name("mxGeometry") && c.attribute("relative") != Some("1")
                    }) {
                        let num = |key| {
                            g.attribute(key)
                                .unwrap_or("0")
                                .parse::<f32>()
                                .unwrap_or(f32::NAN)
                        };
                        self.positions.insert(
                            attr("id").into(),
                            (num("x") + num("width") / 2., num("y") + num("height") / 2.),
                        );
                    }
                }
                if attr("edge") == "1" {
                    self.edge(attr("source"), attr("target"), attr("value"))
                }
            }
        }
        Some(())
    }
    fn sketch(&mut self, code: &str) -> Option<()> {
        let raw: serde_json::Value = serde_json::from_str(code).ok()?;
        let elements = raw["elements"].as_array()?;
        for el in elements.iter().filter(|e| e["isDeleted"] != true) {
            let id = el["id"].as_str()?;
            if el["containerId"].is_null()
                && let (Some(x), Some(y)) = (el["x"].as_f64(), el["y"].as_f64())
            {
                self.positions.insert(
                    id.to_owned(),
                    (
                        (x + el["width"].as_f64().unwrap_or(0.) / 2.) as f32,
                        (y + el["height"].as_f64().unwrap_or(0.) / 2.) as f32,
                    ),
                );
            }
            match el["type"].as_str()? {
                "text" => self.node(
                    el["containerId"].as_str().unwrap_or(id),
                    el["text"].as_str()?,
                ),
                "arrow" | "line" => self.edge(
                    el["startBinding"]["elementId"].as_str()?,
                    el["endBinding"]["elementId"].as_str()?,
                    "",
                ),
                "rectangle" | "ellipse" | "diamond" => self.node(id, ""),
                _ => return None,
            }
        }
        Some(())
    }
}

// Берём по одному смежному абзацу, не отправляя скрытые свойства и соседние схемы.
fn nearby<'a>(body: &'a str, block: &Block) -> Vec<&'a str> {
    let left = body
        .get(diagram_objects::body_start(body)..block.range.start)
        .unwrap_or("")
        .trim_end()
        .rsplit("\n\n")
        .next()
        .unwrap_or("");
    let right = body[block.range.end..]
        .trim_start()
        .split("\n\n")
        .next()
        .unwrap_or("");
    [left, right]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("```") && !s.contains("~~~"))
        .collect()
}
fn insertion(body: &str, at: usize, kind: Kind) -> Option<(String, Range<usize>)> {
    if at < properties::end(body) || !body.is_char_boundary(at) {
        return None;
    }
    let before = if at == 0 || body[..at].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let head = format!("{before}```{}\n", kind.language());
    let start = at + head.len();
    let code = kind.template();
    Some((format!("{head}{code}\n```\n"), start..start + code.len()))
}
fn legacy_block(body: &str, block: &Block) -> bool {
    if block.kind != Kind::Draw {
        return false;
    }
    let raw = &body[block.code.clone()];
    let header = &body[block.range.start..block.code.start];
    !native::is_native(raw)
        || !header
            .trim_start()
            .trim_start_matches(['`', '~'])
            .split_whitespace()
            .next()
            .is_some_and(|language| language.eq_ignore_ascii_case("sema"))
}

fn legacy_markdown_ranges(body: &str) -> Vec<Range<usize>> {
    use markdown::mdast::Node;

    fn collect(node: &Node, offset: usize, ranges: &mut Vec<Range<usize>>) {
        if let Node::Code(code) = node
            && let Some(language) = code.lang.as_ref().map(|lang| lang.to_ascii_lowercase())
            && Kind::resolve(&language) == Some(Kind::Draw)
            && (language != "sema" || !native::is_native(&code.value))
            && let Some(position) = &code.position
        {
            ranges.push(offset + position.start.offset..offset + position.end.offset);
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, offset, ranges);
            }
        }
    }

    if !body.contains("```") && !body.contains("~~~") {
        return Vec::new();
    }
    let lower = body.to_ascii_lowercase();
    if !lower.contains("drawio")
        && !lower.contains("draw.io")
        && !(lower.contains("sema") && lower.contains("<mx"))
    {
        return Vec::new();
    }
    let offset = properties::end(body);
    let mut ranges = Vec::new();
    if let Ok(tree) = markdown::to_mdast(&body[offset..], &markdown::ParseOptions::gfm()) {
        collect(&tree, offset, &mut ranges);
    }
    ranges
}

pub(super) fn has_legacy_blocks(body: &str) -> bool {
    !legacy_markdown_ranges(body).is_empty()
}

pub(super) fn hide_legacy_markup(body: &str) -> std::borrow::Cow<'_, str> {
    let ranges = legacy_markdown_ranges(body);
    if ranges.is_empty() {
        return body.into();
    }
    let mut preview = body.to_owned();
    for range in ranges.into_iter().rev() {
        preview.replace_range(
            range,
            "Схема Сёмы · встроенное чтение этого блока недоступно.",
        );
    }
    preview.into()
}

pub(super) fn portable_markdown(body: &str) -> Result<Option<String>, String> {
    if !has_legacy_blocks(body) {
        return Ok(None);
    }
    let mut next = None;
    for block in blocks(body)
        .into_iter()
        .rev()
        .filter(|block| legacy_block(body, block))
    {
        let raw = &body[block.code.clone()];
        let code = native_diagram_source(raw)?;
        native::read(&code)?;
        let current = next.as_deref().unwrap_or(body);
        next = Some(
            draw_edit::replace_diagram(current, &block, raw, &code)
                .ok_or("Не удалось безопасно заменить границы блока схемы.")?,
        );
    }
    if has_legacy_blocks(next.as_deref().unwrap_or(body)) {
        return Err("Не удалось безопасно преобразовать вложенную схему. Переместите схему на отдельную страницу.".into());
    }
    Ok(next)
}

pub(super) fn has_notation_source(raw: &str) -> bool {
    native::notation_source(raw).is_some()
}

pub(super) fn native_diagram_source(raw: &str) -> Result<String, String> {
    if native::is_native(raw) {
        Ok(raw.to_owned())
    } else {
        legacy::convert(raw)
    }
}

fn diagram_source(kind: Kind, raw: &str) -> Result<String, String> {
    if kind == Kind::Draw {
        native_diagram_source(raw)
    } else {
        Ok(raw.to_owned())
    }
}

pub(super) fn native_proposal_cells(raw: &str) -> Result<Option<Vec<serde_json::Value>>, String> {
    if !native::is_native(raw) {
        return Ok(None);
    }
    let source = native::read(raw)?;
    let blocks = source.blocks.iter().map(|block| serde_json::json!({
        "id": block.id, "kind": "vertex", "label": block.text.chars().take(400).collect::<String>(),
        "x": block.x, "y": block.y,
    }));
    let links = source.links.iter().map(|link| {
        serde_json::json!({
            "id": link.id, "kind": "edge", "label": link.text.chars().take(400).collect::<String>(),
            "source": link.from.as_deref().unwrap_or(""),
            "target": link.to.as_deref().unwrap_or(""),
        })
    });
    Ok(Some(blocks.chain(links).collect()))
}

pub(super) fn expanded_legacy_diagram(raw: &str) -> Result<String, String> {
    draw_app::expanded(raw)
}

fn unique_draw_id(page: &WikiPage, id: &str) -> bool {
    blocks(&page.body)
        .into_iter()
        .filter(|block| block.kind == Kind::Draw)
        .filter(|block| {
            draw_view::DrawView::parse(&page.body[block.code.clone()])
                .and_then(|view| view.page_id)
                .as_deref()
                == Some(id)
        })
        .count()
        == 1
}

impl Desk {
    pub(in crate::view::wiki) fn proposed_draw_preview(
        &self,
        xml: &str,
        key: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = draw_view::DrawView::parse(xml)?;
        Some(draw_view::preview(
            view,
            key,
            None,
            0.75,
            None,
            cx,
            |_, _, _, _| {},
        ))
    }

    fn draw_zoom(&self, key: usize, scale: i32, cx: &mut Context<Self>) -> AnyElement {
        let mut tools = h_flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(px(4.));
        for (delta, label) in [
            (-10, "−".into()),
            (0, format!("{scale} %")),
            (10, "+".into()),
        ] {
            tools = tools.child(
                Button::new(eid(format!("draw-scale-{key}-{delta}")))
                    .small()
                    .ghost()
                    .label(label)
                    .when(delta == 0, |button| {
                        button.tooltip("Сбросить масштаб до 100 %")
                    })
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        desk.wiki.zoom.insert(
                            key,
                            if delta == 0 {
                                100
                            } else {
                                (scale + delta).clamp(35, 180)
                            },
                        );
                        cx.notify();
                    })),
            );
        }
        tools.into_any_element()
    }

    pub(super) fn edit_canvases(&self, existing: Vec<Block>, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        if existing.len() == 1 {
            let target = existing[0].clone();
            return Button::new("edit-canvas")
                .small()
                .outline()
                .label("Изменить схему")
                .on_click(
                    cx.listener(move |this, _, win, cx| {
                        this.start_diagram(target.clone(), win, cx)
                    }),
                )
                .into_any_element();
        }
        let owner = cx.weak_entity();
        let screen = self.screen.clone();
        Button::new("edit-canvases")
            .small()
            .outline()
            .label("Изменить схему ▾")
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for (i, b) in existing.iter().enumerate() {
                    let owner = owner.clone();
                    let screen = screen.clone();
                    let target = b.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("{}. {}", i + 1, b.kind.label())).on_click(
                            move |_, win, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if this.screen == screen {
                                        this.start_diagram(target.clone(), win, cx)
                                    }
                                });
                            },
                        ),
                    );
                }
                menu
            })
            .into_any_element()
    }
    pub(super) fn insert_diagram(&self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let owner = cx.weak_entity();
        let screen = self.screen.clone();
        Button::new("insert-diagram")
            .small()
            .ghost()
            .label("+ Схема  ▾")
            .tooltip("Добавить схему у курсора")
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for kind in [Kind::Draw, Kind::Bpmn] {
                    let owner = owner.clone();
                    let screen = screen.clone();
                    menu = menu.item(PopupMenuItem::new(kind.label()).on_click(
                        move |_, win, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if this.screen != screen || this.wiki.reading {
                                    return;
                                }
                                let Some(e) =
                                    this.wiki.editor.as_ref().filter(|e| e.recovery.is_none())
                                else {
                                    return;
                                };
                                if kind.visual() {
                                    let field = e.body.read(cx);
                                    let body = field.value().to_string();
                                    let at = field.selected_range().end;
                                    let at = blocks(&body)
                                        .into_iter()
                                        .find(|b| b.range.contains(&at))
                                        .map_or(at, |b| b.range.end);
                                    if insertion(&body, at, kind).is_none() {
                                        this.error =
                                            Some("Поместите курсор в текст под свойствами.".into());
                                        cx.notify();
                                        return;
                                    }
                                    let block = Block {
                                        kind,
                                        range: at..at,
                                        code: at..at,
                                    };
                                    if kind == Kind::Draw {
                                        match draw_edit::starter() {
                                            Ok(raw) => this.start_native_diagram(
                                                block,
                                                raw,
                                                Some(body),
                                                win,
                                                cx,
                                            ),
                                            Err(error) => {
                                                this.error = Some(error);
                                                cx.notify();
                                            }
                                        }
                                    } else {
                                        this.open_canvas(
                                            block,
                                            kind.template().into(),
                                            Some(body),
                                            win,
                                            cx,
                                        );
                                    }
                                    return;
                                }
                                let changed = e.body.update(cx, |b, cx| {
                                    let at = b.selected_range().end;
                                    let body = b.value();
                                    let at = blocks(&body)
                                        .into_iter()
                                        .find(|b| b.range.contains(&at))
                                        .map_or(at, |b| b.range.end);
                                    let Some((source, range)) = insertion(&body, at, kind) else {
                                        return false;
                                    };
                                    b.set_selections(vec![(at..at, false)], cx);
                                    b.replace(source, win, cx);
                                    b.set_selections(vec![(range, false)], cx);
                                    b.focus(win, cx);
                                    true
                                });
                                if changed {
                                    this.wiki_changed(cx)
                                } else {
                                    this.error =
                                        Some("Поместите курсор в текст под свойствами.".into());
                                    cx.notify()
                                }
                            });
                        },
                    ));
                }
                menu
            })
            .into_any_element()
    }
    pub(super) fn diagram_card(
        &self,
        page: &WikiPage,
        block: &Block,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = block.range.start;
        let code = &page.body[block.code.clone()];
        let draw = (block.kind == Kind::Draw)
            .then(|| draw_view::DrawView::parse(code))
            .flatten();
        let data = draw
            .is_none()
            .then(|| Diagram::parse(block.kind, code))
            .flatten();
        let source = self.wiki.show_code.contains(&start);
        let id = page.id.clone();
        let version = page.version;
        let pos = block.code.start;
        let target = block.clone();
        let mut head = h_flex()
            .flex_wrap()
            .gap(px(6.))
            .child(text(block.kind.label(), 14., pal::ACCENT).font_weight(FontWeight::SEMIBOLD))
            .child(text(
                if source {
                    "Исходник"
                } else if draw.is_some() {
                    "Холст"
                } else if data.is_some() {
                    "Структура"
                } else {
                    "Нет предпросмотра"
                },
                13.,
                pal::MUTED,
            ))
            .child(div().flex_1());
        {
            head = head.child(
                Button::new(eid(format!("code-{start}")))
                    .small()
                    .ghost()
                    .label(if source { "Схема" } else { "Код" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.wiki.show_code.remove(&start) {
                            this.wiki.show_code.insert(start);
                        }
                        cx.notify()
                    })),
            );
        }
        let prose = nearby(&page.body, block);
        let kind = block.kind;
        if !prose.is_empty() {
            let prose = prose.join("\n\n");
            let code = code.to_owned();
            head = head.child(
                Button::new(eid(format!("compare-{start}")))
                    .small()
                    .ghost()
                    .label("Сверить с текстом")
                    .tooltip("Локальная сверка схемы с соседними абзацами")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match diagram_source(kind, &code) {
                            Ok(source) => this.request_wiki_advice(
                                false,
                                format!("Текст:\n{}\n\nСхема {}:\n{}", prose, kind.label(), source),
                                cx,
                            ),
                            Err(error) => {
                                this.error = Some(error);
                                cx.notify();
                            }
                        }
                    })),
            );
        }
        let code_for_review = code.to_owned();
        head = head
            .child(
                Button::new(eid(format!("advice-{start}")))
                    .small()
                    .ghost()
                    .label("Проверить")
                    .tooltip("Аналитик схем · только локальная модель")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match diagram_source(kind, &code_for_review) {
                            Ok(source) => this.request_wiki_advice(true, source, cx),
                            Err(error) => {
                                this.error = Some(error);
                                cx.notify();
                            }
                        }
                    })),
            )
            .child(
                Button::new(eid(format!("edit-diagram-{start}")))
                    .small()
                    .outline()
                    .label(match block.kind {
                        Kind::Bpmn => "Изменить процесс",
                        Kind::Draw => "Изменить схему",
                        Kind::Sketch => "Открыть в Excalidraw",
                        Kind::Swagger => "Открыть Swagger",
                        _ => "Изменить схему",
                    })
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if this.wiki.editor.is_some() {
                            this.start_diagram(target.clone(), win, cx)
                        } else {
                            this.wiki.code_target = Some((id.clone(), version, pos));
                            this.navigate(format!("{ROOT}:edit:{id}"), cx)
                        }
                    })),
            );
        let mut card = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .p(px(if block.kind == Kind::Draw { 6. } else { 14. }))
            .rounded_lg()
            .border_1()
            .border_color(c(pal::BORDER))
            .child(head);
        if let Some(draw) = draw.filter(|_| !source) {
            let persistent_key = draw
                .page_id
                .as_deref()
                .filter(|id| unique_draw_id(page, id))
                .map(str::to_owned);
            let menu = persistent_key
                .as_deref()
                .filter(|_| self.wiki.editor.is_none() && page.version > 0 && !self.busy)
                .map(|id| draw_menu::Target::new(page, id));
            let diagram_key = persistent_key
                .clone()
                .unwrap_or_else(|| format!("preview-{start}"));
            let selected = self.selected_diagram_object(&diagram_key);
            let scale = self.wiki.zoom.get(&start).copied().unwrap_or(100);
            let object = draw
                .objects
                .iter()
                .find(|object| Some(object.id.as_str()) == selected)
                .cloned();
            card = card
                .child(
                    h_flex()
                        .items_center()
                        .justify_end()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(self.draw_zoom(start, scale, cx))
                        .child(self.draw_fullscreen_button(
                            eid(format!("draw-full-open-{start}")),
                            draw.clone(),
                            selected,
                            menu.clone(),
                            cx,
                        )),
                )
                .child(draw_view::preview(
                    draw,
                    start,
                    selected,
                    scale as f32 / 100.,
                    menu,
                    cx,
                    move |desk, object, _, cx| {
                        if let Some(object) = object {
                            desk.select_diagram_object(diagram_key.clone(), object.into(), cx);
                        }
                    },
                ));
            if let Some(diagram_key) = persistent_key.as_deref() {
                card = card.child(self.diagram_discussion_panel(page, block, diagram_key, cx));
                if let Some(object) = object {
                    card = card.child(self.diagram_object_panel(
                        page,
                        block,
                        diagram_key,
                        &object.id,
                        &object.label,
                        cx,
                    ));
                }
            }
        } else if let Some(d) = data.filter(|_| !source) {
            card = card.child(self.graph_view(&d, start, cx));
        } else {
            if !source {
                card = card.child(text(
                    "Для этой схемы нет упрощённого просмотра. Проверьте формат и связи узлов.",
                    13.,
                    pal::MUTED,
                ));
                return card.into_any_element();
            }
            card = card.child(
                div()
                    .id(eid(format!("raw-{start}")))
                    .max_h(px(260.))
                    .overflow_scroll()
                    .child(match diagram_source(block.kind, code) {
                        Ok(source) => {
                            let shown = if block.kind == Kind::Draw {
                                native::notation_source(&source)
                                    .or_else(|| draw_edit::readable_code(&source))
                                    .unwrap_or(source)
                            } else {
                                source
                            };
                            text(&shown, 14., pal::TEXT).font_family("monospace")
                        }
                        Err(error) => text(&error, 14., pal::ALERT),
                    }),
            );
        }
        card.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Diagram, Kind, blocks, insertion};
    #[test]
    fn portable_markdown_converts_only_complete_supported_diagrams() {
        let xml = r#"<mxfile><diagram id="stable"><mxGraphModel><root>
          <mxCell id="0"/><mxCell id="1" parent="0"/>
          <mxCell id="a" parent="1" vertex="1" value="Сохранённая подпись">
            <mxGeometry width="150" height="50" as="geometry"/>
          </mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
        let old = format!("До\n\n~~~~drawio\n{xml}\n~~~~\n\nПосле");
        let copy = super::portable_markdown(&old).unwrap().unwrap();
        assert!(copy.starts_with("До\n\n~~~~sema\n"));
        assert!(copy.ends_with("\n~~~~\n\nПосле"));
        assert!(copy.contains("Сохранённая подпись"));
        assert!(!copy.contains("<mx"));
        assert!(old.contains("<mx"));
        assert!(super::portable_markdown(&copy).unwrap().is_none());
        let invalid = format!("{old}\n\n```drawio\n<invalid/>\n```");
        assert!(super::portable_markdown(&invalid).is_err());
    }

    #[test]
    fn nested_legacy_source_is_private_and_never_partially_exported() {
        let nested = "> ~~~draw.io\n> <mxGraphModel/>\n> ~~~";
        assert!(super::has_legacy_blocks(nested));
        assert!(super::portable_markdown(nested).is_err());
        let preview = super::hide_legacy_markup(nested);
        assert!(preview.contains("Схема Сёмы"));
        assert!(!preview.contains("draw.io"));
        assert!(!preview.contains("<mx"));
    }

    #[test]
    fn all_starters_roundtrip_as_editable_blocks() {
        for kind in Kind::ALL {
            let original = "---\ntags: [план]\n---\n# Карта\n";
            let (insert, range) = insertion(original, original.len(), kind).unwrap();
            let body = format!("{original}{insert}Текст после");
            let found = blocks(&body);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].kind, kind);
            assert_eq!(found[0].code, range);
            assert_eq!(&body[range], kind.template());
            if kind == Kind::Draw {
                assert!(super::draw_view::DrawView::parse(kind.template()).is_some());
            } else {
                assert!(Diagram::parse(kind, kind.template()).is_some());
            }
            assert!(body[found[0].range.end..].contains("Текст после"));
            assert!(insertion(original, 1, kind).is_none());
        }
    }
    #[test]
    fn flow_branches_keep_labels_and_cycles() {
        let d = Diagram::parse(
            Kind::Mermaid,
            "flowchart LR\nA[Проверка] -->|Да| B[Готово]\nA -->|Нет| A",
        )
        .unwrap();
        assert_eq!(d.title("A"), Some("Проверка"));
        assert_eq!(d.links.len(), 2);
        assert_eq!(d.links[1].2, "Нет");
    }
    #[test]
    fn comparison_only_includes_adjacent_text() {
        let body = "---\ntags: [проект]\n---\nДальше\n\nДо\n~~~mermaid\nflowchart LR\nА-->Б\n~~~\nПосле\n\nДальше";
        assert_eq!(super::nearby(body, &blocks(body)[0]), ["До", "После"]);
    }
    #[test]
    fn unsupported_sources_stay_as_code() {
        assert!(Diagram::parse(Kind::Bpmn, "<bad").is_none());
        assert!(Diagram::parse(Kind::Draw, "<mxfile><diagram>?</diagram></mxfile>").is_none());
        assert!(Diagram::parse(Kind::Mermaid, "sequenceDiagram\nA->>B: Кто?").is_none());
        assert!(
            Diagram::parse(Kind::Sketch, r#"{"elements":[{"type":"image","id":"a"}]}"#).is_none()
        );
        assert!(blocks("```md\n~~~mermaid\nflowchart LR\n~~~\n```").is_empty());
    }
}
