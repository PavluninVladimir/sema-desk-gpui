use super::{draw_edit::Edit, notation};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MAX_BYTES: usize = 128 * 1024;
const MAX_BLOCKS: usize = 700;
const MAX_LINKS: usize = 700;
const LIMIT: f32 = 20_000.;
const SPACING: f32 = 18.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Shape {
    #[default]
    Rectangle,
    Diamond,
    Oval,
    Text,
    Frame,
    Lifeline,
    Line,
}

impl Shape {
    fn named(value: &str) -> Result<Self, String> {
        match value {
            "" | "rectangle" => Ok(Self::Rectangle),
            "diamond" => Ok(Self::Diamond),
            "oval" => Ok(Self::Oval),
            _ => Err("Неизвестная форма блока.".into()),
        }
    }

    fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Rectangle => (156., 60.),
            Self::Diamond => (156., 96.),
            Self::Oval => (156., 64.),
            Self::Text | Self::Frame | Self::Lifeline | Self::Line => (156., 48.),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Block {
    pub(super) id: String,
    pub(super) text: String,
    pub(super) x: f32,
    pub(super) y: f32,
    #[serde(default, skip_serializing_if = "is_rectangle")]
    pub(super) shape: Shape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) header: Option<f32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) mirror: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) dashed: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub(super) moveable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<usize>,
}

impl Block {
    pub(super) fn dimensions(&self) -> (f32, f32) {
        let defaults = self.shape.dimensions();
        (
            self.width.unwrap_or(defaults.0),
            self.height.unwrap_or(defaults.1),
        )
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub(super) id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) to: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) points: Vec<[f32; 2]>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub(super) arrow: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) dashed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Diagram {
    pub(super) version: u8,
    pub(super) id: String,
    pub(super) blocks: Vec<Block>,
    pub(super) links: Vec<Link>,
}

fn is_rectangle(shape: &Shape) -> bool {
    *shape == Shape::Rectangle
}
fn yes() -> bool {
    true
}
fn is_true(value: &bool) -> bool {
    *value
}
fn is_false(value: &bool) -> bool {
    !*value
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn validate_text(text: &str, required: bool) -> Result<(), String> {
    if required && text.trim().is_empty()
        || text.chars().count() > 500
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n'))
    {
        return Err("Название блока должно содержать от 1 до 500 знаков. Подпись стрелки может быть пустой.".into());
    }
    Ok(())
}

fn geometry(x: f32, y: f32, width: f32, height: f32) -> bool {
    [x, y].into_iter().all(|v| v.is_finite() && v >= -LIMIT)
        && x + width <= LIMIT
        && y + height <= LIMIT
        && (1. ..=12_000.).contains(&width)
        && (1. ..=12_000.).contains(&height)
}

impl Diagram {
    fn verify(&self) -> Result<(), String> {
        if self.version != 1 || !valid_id(&self.id) {
            return Err("Неизвестная версия или неверный идентификатор схемы Сёмы.".into());
        }
        if self.blocks.len() > MAX_BLOCKS || self.links.len() > MAX_LINKS {
            return Err("В одной схеме допускается до 700 блоков и 700 связей.".into());
        }
        let mut blocks = HashSet::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for block in &self.blocks {
            if !valid_id(&block.id) || !blocks.insert(block.id.as_str()) {
                return Err("Идентификаторы блоков должны быть уникальными.".into());
            }
            validate_text(&block.text, false)?;
            if block
                .header
                .is_some_and(|h| !h.is_finite() || !(1. ..=12_000.).contains(&h))
                || block.order.is_some_and(|order| order > 10_000)
            {
                return Err("Неизвестные размеры или порядок импортированного блока.".into());
            }
            let (w, h) = block.dimensions();
            if !geometry(block.x, block.y, w, h) {
                return Err("Размеры или координаты блока вне допустимого диапазона.".into());
            }
            min_x = min_x.min(block.x);
            min_y = min_y.min(block.y);
            max_x = max_x.max(block.x + w);
            max_y = max_y.max(block.y + h);
        }
        let parents: HashMap<_, _> = self
            .blocks
            .iter()
            .map(|block| (block.id.as_str(), block.parent.as_deref()))
            .collect();
        for block in &self.blocks {
            let mut cursor = block.parent.as_deref();
            let mut depth = 0;
            while let Some(parent) = cursor {
                depth += 1;
                if parent == block.id || depth > 64 {
                    return Err(
                        "Обнаружена циклическая или слишком глубокая вложенность блоков.".into(),
                    );
                }
                cursor = *parents
                    .get(parent)
                    .ok_or("Родительский блок отсутствует.")?;
            }
        }
        let mut ids = blocks.clone();
        let mut pairs = HashSet::new();
        for link in &self.links {
            if !valid_id(&link.id) || !ids.insert(link.id.as_str()) {
                return Err("Идентификаторы объектов схемы должны быть уникальными.".into());
            }
            if [
                link.from.as_deref(),
                link.to.as_deref(),
                link.parent.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|id| !blocks.contains(id))
            {
                return Err("У стрелки есть ссылка на отсутствующий блок.".into());
            }
            if link.points.is_empty() {
                let (Some(from), Some(to)) = (&link.from, &link.to) else {
                    return Err("Для стрелки без явного маршрута нужны два блока.".into());
                };
                if from == to || !pairs.insert((from, to)) {
                    return Err("Выберите два разных блока без существующей связи.".into());
                }
            } else {
                if !(2..=128).contains(&link.points.len())
                    || link
                        .points
                        .iter()
                        .flatten()
                        .any(|v| !v.is_finite() || v.abs() > LIMIT)
                {
                    return Err("Неверные точки маршрута стрелки.".into());
                }
                for [x, y] in &link.points {
                    min_x = min_x.min(*x);
                    min_y = min_y.min(*y);
                    max_x = max_x.max(*x);
                    max_y = max_y.max(*y);
                }
            }
            if link.order.is_some_and(|order| order > 10_000) {
                return Err("Неизвестный порядок импортированной стрелки.".into());
            }
            validate_text(&link.text, false)?;
        }
        if (max_x - min_x).max(max_y - min_y) > 24_000. - 40. {
            return Err("Размах схемы превышает допустимый размер холста.".into());
        }
        Ok(())
    }

    pub(super) fn encode(&self) -> Result<String, String> {
        self.verify()?;
        let raw = serde_json::to_string(self).map_err(|error| error.to_string())?;
        if raw.len() > MAX_BYTES {
            return Err("JSON схемы превышает 128 КиБ.".into());
        }
        Ok(raw)
    }
}

// A notation diagram stores only its source. Compiled geometry uses a distinct
// schema, so raw JSON edits cannot smuggle an unrelated source into the document.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TextDiagram {
    version: u8,
    id: String,
    source: String,
}

fn text_diagram(raw: &str) -> Option<TextDiagram> {
    if raw.len() > MAX_BYTES {
        return None;
    }
    let text = serde_json::from_str::<TextDiagram>(raw).ok()?;
    (text.version == 1 && valid_id(&text.id)).then_some(text)
}

pub(super) fn notation_source(raw: &str) -> Option<String> {
    text_diagram(raw).map(|text| text.source)
}

pub(super) fn compile_notation(id: &str, source: &str) -> Result<(String, String), String> {
    if !valid_id(id) {
        return Err("Неверный идентификатор схемы Сёмы.".into());
    }
    let text = TextDiagram {
        version: 1,
        id: id.into(),
        source: source.into(),
    };
    let stored = serde_json::to_string(&text).map_err(|error| error.to_string())?;
    if stored.len() > MAX_BYTES {
        return Err("Код схемы превышает 128 КиБ.".into());
    }
    let drawing = compile_text(&text)?;
    Ok((stored, drawing))
}

fn compile_text(text: &TextDiagram) -> Result<String, String> {
    let drawing = notation::compile(&text.source, &text.id)?;
    if read_graph(&drawing)?.id != text.id {
        return Err("Идентификатор схемы нельзя менять.".into());
    }
    Ok(drawing)
}

pub(super) fn read(raw: &str) -> Result<Diagram, String> {
    match text_diagram(raw) {
        Some(text) => read_graph(&compile_text(&text)?),
        None => read_graph(raw),
    }
}

pub(super) fn read_graph(raw: &str) -> Result<Diagram, String> {
    if raw.len() > MAX_BYTES {
        return Err("JSON схемы превышает 128 КиБ.".into());
    }
    let diagram: Diagram =
        serde_json::from_str(raw).map_err(|error| format!("Неверный JSON схемы: {error}"))?;
    diagram.verify()?;
    Ok(diagram)
}

pub(super) fn is_native(raw: &str) -> bool {
    raw.trim_start().starts_with('{')
}

pub(super) fn starter(id: &str) -> String {
    // ID назначается вызывающим кодом; чтение применяет ту же проверку, что и для сохранённой схемы.
    serde_json::to_string(&Diagram {
        version: 1,
        id: id.into(),
        blocks: Vec::new(),
        links: Vec::new(),
    })
    .expect("empty diagram can be serialized")
}

fn new_id(graph: &Diagram, prefix: char) -> Result<String, String> {
    for _ in 0..8 {
        let mut random = [0; 6];
        getrandom::fill(&mut random).map_err(|_| "Не удалось создать идентификатор объекта.")?;
        let suffix = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let id = format!("{prefix}{suffix}");
        if !graph.blocks.iter().any(|block| block.id == id)
            && !graph.links.iter().any(|link| link.id == id)
        {
            return Ok(id);
        }
    }
    Err("Не удалось подобрать свободный идентификатор объекта.".into())
}

fn snap(value: f32) -> f32 {
    (value * 10.).round() / 10.
}

fn find_free(blocks: &[Block], x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32)> {
    let free = |(x, y): (f32, f32)| {
        geometry(x, y, w, h)
            && blocks.iter().all(|other| {
                let (ow, oh) = other.dimensions();
                x + w + SPACING <= other.x
                    || other.x + ow + SPACING <= x
                    || y + h + SPACING <= other.y
                    || other.y + oh + SPACING <= y
            })
    };
    let nearby = blocks.iter().flat_map(|other| {
        let (ow, oh) = other.dimensions();
        let (left, right) = (other.x - w - SPACING, other.x + ow + SPACING);
        let (above, below) = (other.y - h - SPACING, other.y + oh + SPACING);
        [
            (left, y),
            (right, y),
            (x, above),
            (x, below),
            (left, above),
            (left, below),
            (right, above),
            (right, below),
        ]
    });
    std::iter::once((x, y))
        .chain(nearby)
        .filter(|point| free(*point))
        .min_by(|a, b| {
            let distance = |&(px, py): &(f32, f32)| (px - x).hypot(py - y);
            distance(a).total_cmp(&distance(b))
        })
}

pub(super) fn apply(raw: &str, edit: Edit, shape: &str) -> Result<String, String> {
    let mut graph = read(raw)?;
    let previous_graph = notation_source(raw)
        .is_some()
        .then(|| graph.encode())
        .transpose()?;
    match edit {
        Edit::Add { x, y, label } => {
            let (x, y) = (snap(x), snap(y));
            let shape = Shape::named(shape)?;
            let (w, h) = shape.dimensions();
            if !geometry(x, y, w, h) {
                return Err("Новое положение выходит за границы холста.".into());
            }
            let (x, y) = find_free(&graph.blocks, x, y, w, h)
                .ok_or("На холсте нет свободного места для блока.")?;
            validate_text(&label, true)?;
            let id = new_id(&graph, 'b')?;
            graph.blocks.push(Block {
                id,
                text: label.trim().into(),
                x,
                y,
                shape,
                width: None,
                height: None,
                header: None,
                mirror: false,
                dashed: false,
                moveable: true,
                parent: None,
                order: None,
            });
        }
        Edit::Rename { id, label } => {
            if let Some(block) = graph.blocks.iter_mut().find(|block| block.id == id) {
                validate_text(&label, true)?;
                block.text = label.trim().into();
            } else if let Some(link) = graph.links.iter_mut().find(|link| link.id == id) {
                link.text = label.trim().into();
            } else {
                return Err("Объект больше не существует.".into());
            }
        }
        Edit::Move { id, x, y } => {
            let block = graph
                .blocks
                .iter()
                .find(|block| block.id == id && block.moveable)
                .ok_or("Этот блок недоступен для перемещения.")?;
            let (dx, dy) = (snap(x) - block.x, snap(y) - block.y);
            let mut moved = HashSet::from([id]);
            loop {
                let length = moved.len();
                for block in &graph.blocks {
                    if block
                        .parent
                        .as_ref()
                        .is_some_and(|parent| moved.contains(parent))
                    {
                        moved.insert(block.id.clone());
                    }
                }
                if moved.len() == length {
                    break;
                }
            }
            for block in &mut graph.blocks {
                if moved.contains(&block.id) {
                    block.x += dx;
                    block.y += dy;
                }
            }
            let shift = |point: &mut [f32; 2]| {
                point[0] += dx;
                point[1] += dy;
            };
            for link in &mut graph.links {
                if link
                    .parent
                    .as_ref()
                    .is_some_and(|parent| moved.contains(parent))
                {
                    link.points.iter_mut().for_each(shift);
                } else {
                    if link.from.as_ref().is_some_and(|from| moved.contains(from))
                        && let Some(point) = link.points.first_mut()
                    {
                        shift(point);
                    }
                    if link.to.as_ref().is_some_and(|to| moved.contains(to))
                        && let Some(point) = link.points.last_mut()
                    {
                        shift(point);
                    }
                }
            }
        }
        Edit::Link {
            source,
            target,
            label,
        } => {
            let id = new_id(&graph, 'l')?;
            graph.links.push(Link {
                id,
                from: Some(source),
                to: Some(target),
                text: label.trim().into(),
                points: Vec::new(),
                arrow: true,
                dashed: false,
                order: None,
                parent: None,
            });
        }
    }
    let edited = graph.encode()?;
    if previous_graph.as_ref() == Some(&edited) {
        return Ok(raw.to_owned());
    }
    Ok(edited)
}

pub(super) struct Deletion {
    pub(super) code: String,
    pub(super) label: String,
    pub(super) block: bool,
    pub(super) links: usize,
    pub(super) detached: usize,
}

// Only the visual editor's explicit confirmation uses this operation.
// Edit and validate_graphs retain their existing identity guarantees.
pub(super) fn delete_object(raw: &str, id: &str) -> Result<Deletion, String> {
    let mut graph = read(raw)?;
    let mut detached = 0;
    let previous_links = graph.links.len();
    let (label, block) = if let Some(index) = graph.blocks.iter().position(|block| block.id == id) {
        let deleted = graph.blocks.remove(index);
        graph
            .links
            .retain(|link| link.from.as_deref() != Some(id) && link.to.as_deref() != Some(id));
        for child in &mut graph.blocks {
            if child.parent.as_deref() == Some(id) {
                child.parent.clone_from(&deleted.parent);
                detached += 1;
            }
        }
        for link in &mut graph.links {
            if link.parent.as_deref() == Some(id) {
                link.parent.clone_from(&deleted.parent);
                detached += 1;
            }
        }
        (deleted.text, true)
    } else if let Some(index) = graph.links.iter().position(|link| link.id == id) {
        (graph.links.remove(index).text, false)
    } else {
        return Err("Выбранный объект больше не доступен.".into());
    };
    Ok(Deletion {
        code: graph.encode()?,
        label,
        block,
        links: previous_links - graph.links.len(),
        detached,
    })
}

pub(super) fn validate(previous: &str, current: &str) -> Result<(), String> {
    let next = read(current)?;
    if previous.is_empty() {
        return Ok(());
    }
    validate_graphs(&read(previous)?, &next)
}

pub(super) fn validate_graphs(before: &Diagram, next: &Diagram) -> Result<(), String> {
    if before.id != next.id {
        return Err("Идентификатор схемы нельзя менять.".into());
    }
    let blocks: HashSet<_> = next.blocks.iter().map(|block| block.id.as_str()).collect();
    let links: HashMap<_, _> = next
        .links
        .iter()
        .map(|link| (link.id.as_str(), (&link.from, &link.to)))
        .collect();
    if before
        .blocks
        .iter()
        .any(|block| !blocks.contains(block.id.as_str()))
        || before
            .links
            .iter()
            .any(|link| links.get(link.id.as_str()) != Some(&(&link.from, &link.to)))
    {
        return Err(
            "Идентификаторы существующих объектов и концы их связей должны сохраняться.".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Edit, apply, delete_object, read, starter, validate};

    #[test]
    fn visual_deletion_removes_connected_arrows_but_keeps_nested_objects() {
        let code = r#"{"version":1,"id":"delete-test","blocks":[
            {"id":"a","text":"А","x":0,"y":0},
            {"id":"b","text":"Б","x":200,"y":0,"parent":"a"},
            {"id":"c","text":"В","x":400,"y":0}],"links":[
            {"id":"ab","from":"a","to":"b"},
            {"id":"ac","from":"c","to":"a"},
            {"id":"bc","from":"b","to":"c","parent":"a"}]}"#;
        let deletion = delete_object(code, "a").unwrap();
        assert!(deletion.block);
        assert_eq!(deletion.links, 2);
        assert_eq!(deletion.detached, 2);
        let result = read(&deletion.code).unwrap();
        assert_eq!(result.id, "delete-test");
        assert_eq!(result.blocks.len(), 2);
        assert_eq!(result.blocks[0].id, "b");
        assert_eq!(result.blocks[0].x, 200.);
        assert!(result.blocks[0].parent.is_none());
        assert_eq!(result.links[0].id, "bc");
        assert!(result.links[0].parent.is_none());
        assert!(validate(code, &deletion.code).is_err());
    }

    #[test]
    fn deleting_an_arrow_preserves_its_endpoints_and_remaining_links() {
        let code = r#"{"version":1,"id":"delete-test","blocks":[
            {"id":"a","text":"А","x":0,"y":0},
            {"id":"b","text":"Б","x":200,"y":0}],"links":[
            {"id":"ab","from":"a","to":"b"},
            {"id":"ba","from":"b","to":"a"}]}"#;
        let deletion = delete_object(code, "ab").unwrap();
        assert!(!deletion.block);
        assert_eq!(deletion.links, 1);
        let result = read(&deletion.code).unwrap();
        assert_eq!(result.blocks.len(), 2);
        assert_eq!(result.links[0].id, "ba");
        assert!(delete_object(&deletion.code, "ab").is_err());
    }

    #[test]
    fn native_edit_is_json_and_keeps_stable_identity() {
        let empty = starter("example");
        let a = apply(
            &empty,
            Edit::Add {
                x: 20.,
                y: 30.,
                label: "Первый <блок>".into(),
            },
            "rectangle",
        )
        .unwrap();
        let b = apply(
            &a,
            Edit::Add {
                x: 20.,
                y: 30.,
                label: "Второй".into(),
            },
            "diamond",
        )
        .unwrap();
        let diagram = read(&b).unwrap();
        let (first, second) = (&diagram.blocks[0], &diagram.blocks[1]);
        assert!(first.x != second.x || first.y != second.y);
        assert!(
            second.x + second.dimensions().0 < first.x
                || first.x + first.dimensions().0 < second.x
                || second.y + second.dimensions().1 < first.y
                || first.y + first.dimensions().1 < second.y
        );
        let linked = apply(
            &b,
            Edit::Link {
                source: first.id.clone(),
                target: second.id.clone(),
                label: "Далее".into(),
            },
            "",
        )
        .unwrap();
        let moved = apply(
            &linked,
            Edit::Move {
                id: first.id.clone(),
                x: 300.,
                y: 15.,
            },
            "",
        )
        .unwrap();
        assert!(validate(&linked, &moved).is_ok());
        let next = read(&moved).unwrap();
        assert_eq!(next.id, "example");
        assert_eq!(next.blocks[0].id, first.id);
        assert_eq!(next.links[0].from.as_deref(), Some(first.id.as_str()));
        assert_eq!(next.blocks[0].text, "Первый <блок>");
    }

    #[test]
    fn rejects_dangling_links_duplicate_ids_and_identity_rewrites() {
        let raw = r#"{"version":1,"id":"d","blocks":[{"id":"a","text":"А","shape":"oval","x":0,"y":0}],"links":[]}"#;
        assert!(validate(raw, &raw.replace("\"id\":\"d\"", "\"id\":\"e\"")).is_err());
        assert!(validate(raw, &raw.replace("\"id\":\"a\"", "\"id\":\"b\"")).is_err());
        assert!(
            apply(
                raw,
                Edit::Link {
                    source: "a".into(),
                    target: "missing".into(),
                    label: String::new()
                },
                ""
            )
            .is_err()
        );
        let duplicated = raw.replace(
            "\"links\":[]",
            "\"links\":[{\"id\":\"a\",\"from\":\"a\",\"to\":\"a\",\"text\":\"\"}]",
        );
        assert!(read(&duplicated).is_err());
        assert!(
            apply(
                raw,
                Edit::Move {
                    id: "a".into(),
                    x: f32::NAN,
                    y: 0.
                },
                ""
            )
            .is_err()
        );
    }
}
