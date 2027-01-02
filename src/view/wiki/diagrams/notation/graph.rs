use super::{line_error, native};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};

const MAX_OBJECTS: usize = 220;
const MAX_EDGES: usize = 450;
const GAP: f32 = 34.;
const STEP: f32 = 76.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Class,
    State,
    UseCase,
    Other,
}

#[derive(Clone, Copy)]
enum Direction {
    Right,
    Left,
    Down,
    Up,
}

fn header(value: &str, line: usize) -> Result<(Kind, Direction), String> {
    let mut parts = value.split_whitespace();
    let name = parts.next().unwrap_or("").trim_end_matches(';');
    let normalized = name.to_ascii_lowercase().replace(['-', '_'], "");
    let (kind, fallback) = match normalized.as_str() {
        "class" | "classdiagram" => (Kind::Class, Direction::Right),
        "state" | "statediagram" | "statediagramv2" => (Kind::State, Direction::Down),
        "usecase" | "usecasediagram" => (Kind::UseCase, Direction::Right),
        "activity" | "activitydiagram" | "interactionoverview" | "interactionoverviewdiagram" => {
            (Kind::Other, Direction::Down)
        }
        "flowchart"
        | "graph"
        | "object"
        | "objectdiagram"
        | "component"
        | "componentdiagram"
        | "compositestructure"
        | "compositestructurediagram"
        | "package"
        | "packagediagram"
        | "deployment"
        | "deploymentdiagram"
        | "profile"
        | "profilediagram"
        | "communication"
        | "communicationdiagram"
        | "timing"
        | "timingdiagram" => (Kind::Other, Direction::Right),
        _ => {
            return Err(line_error(
                line,
                format!("Неизвестный тип диаграммы «{name}»."),
            ));
        }
    };
    let direction = parts
        .next()
        .map(|part| direction(part.trim_end_matches(';')))
        .transpose()
        .map_err(|message| line_error(line, message))?
        .unwrap_or(fallback);
    if parts.next().is_some() {
        return Err(line_error(
            line,
            "После типа допускается только направление.",
        ));
    }
    Ok((kind, direction))
}

fn direction(value: &str) -> Result<Direction, &'static str> {
    match value {
        "LR" => Ok(Direction::Right),
        "RL" => Ok(Direction::Left),
        "TD" | "TB" => Ok(Direction::Down),
        "BT" => Ok(Direction::Up),
        _ => Err("Ожидалось направление LR, RL, TD, TB или BT."),
    }
}

struct Node {
    id: String,
    title: String,
    shape: native::Shape,
    members: Vec<String>,
}

struct Edge {
    from: usize,
    to: usize,
    label: String,
    dashed: bool,
    arrow: bool,
    line: usize,
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Node>,
    ids: HashMap<String, usize>,
    edges: Vec<Edge>,
}

pub(super) fn stable_id(prefix: char, parts: &[&str]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update((part.len() as u64).to_le_bytes());
        digest.update(part.as_bytes());
    }
    let digest = digest.finalize();
    let hash = digest[..10]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("{prefix}{hash}")
}

fn valid_ident(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 120
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

fn clear_text(value: &str) -> Result<String, &'static str> {
    let trimmed = value.trim();
    let text = if let Some(quoted) = trimmed.strip_prefix('"') {
        quoted.strip_suffix('"').ok_or("Не закрыты кавычки.")?
    } else {
        trimmed
    };
    let text = text
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("\\n", "\n");
    if text.chars().count() > 500
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
    {
        return Err("Подпись должна содержать не больше 500 знаков.");
    }
    Ok(text)
}

fn node_parts(
    token: &str,
    default: native::Shape,
) -> Result<(&str, Option<String>, native::Shape), &'static str> {
    let token = token.trim();
    if token == "[*]" {
        return Ok(("[*]", Some("●".into()), native::Shape::Oval));
    }
    let Some(offset) = token.find(['[', '{', '(']) else {
        if !valid_ident(token) {
            return Err("Ожидался идентификатор блока, например A[Подпись].");
        }
        return Ok((token, None, default));
    };
    let id = token[..offset].trim();
    if !valid_ident(id) {
        return Err("Неверный идентификатор блока.");
    }
    let (open, close, shape) = match token.as_bytes()[offset] {
        b'[' => ('[', ']', native::Shape::Rectangle),
        b'{' => ('{', '}', native::Shape::Diamond),
        _ => ('(', ')', native::Shape::Oval),
    };
    let body = &token[offset + open.len_utf8()..];
    let body = body.strip_suffix(close).ok_or("Не закрыта фигура блока.")?;
    Ok((id, Some(clear_text(body)?), shape))
}

impl Graph {
    fn node(
        &mut self,
        token: &str,
        default: native::Shape,
        label: Option<String>,
    ) -> Result<usize, &'static str> {
        let (id, title, shape) = node_parts(token, default)?;
        let specified = label.or(title);
        if let Some(&index) = self.ids.get(id) {
            if let Some(title) = specified {
                self.nodes[index].title = title;
                if token.contains(['[', '(', '{']) {
                    self.nodes[index].shape = shape;
                }
            }
            return Ok(index);
        }
        if self.nodes.len() >= MAX_OBJECTS {
            return Err("Слишком много блоков для автоматического размещения.");
        }
        let index = self.nodes.len();
        self.ids.insert(id.into(), index);
        self.nodes.push(Node {
            id: stable_id('n', &[id]),
            title: specified.unwrap_or_else(|| id.into()),
            shape,
            members: Vec::new(),
        });
        Ok(index)
    }
}

const ARROWS: [&str; 16] = [
    "<|--", "--|>", "<|..", "..|>", "<-->", "-->>", "-.->", "-->", "<--", "*--", "o--", "--*",
    "--o", "->", "--", "..>",
];

fn top_level(token: &str, find: impl Fn(&str) -> bool) -> Result<Option<usize>, &'static str> {
    let mut expected = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for (i, ch) in token.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        if expected.is_empty() && find(&token[i..]) {
            return Ok(Some(i));
        }
        match ch {
            '[' => expected.push(']'),
            '(' => expected.push(')'),
            '{' => expected.push('}'),
            ']' | ')' | '}' if expected.pop() != Some(ch) => {
                return Err("Несогласованные скобки в строке.");
            }
            _ => {}
        }
    }
    if quoted || !expected.is_empty() {
        Err("Закройте скобки или кавычки.")
    } else {
        Ok(None)
    }
}

fn first_arrow(text: &str) -> Result<Option<(usize, &'static str)>, &'static str> {
    let Some(index) = top_level(text, |tail| {
        ARROWS.iter().any(|arrow| tail.starts_with(arrow))
    })?
    else {
        return Ok(None);
    };
    Ok(ARROWS
        .iter()
        .find(|arrow| text[index..].starts_with(**arrow))
        .map(|&arrow| (index, arrow)))
}

fn split_title(text: &str) -> Result<(&str, Option<&str>), &'static str> {
    let Some(index) = top_level(text, |tail| tail.starts_with(':'))? else {
        return Ok((text, None));
    };
    Ok((&text[..index], Some(&text[index + 1..])))
}

fn defaults(kind: Kind) -> native::Shape {
    match kind {
        Kind::State | Kind::UseCase => native::Shape::Oval,
        _ => native::Shape::Rectangle,
    }
}

fn take_declaration(line: &str) -> (&str, Option<&str>) {
    let Some((tag, rest)) = line.split_once(char::is_whitespace) else {
        return (line, None);
    };
    if matches!(
        tag,
        "class"
            | "state"
            | "object"
            | "component"
            | "package"
            | "actor"
            | "usecase"
            | "device"
            | "node"
            | "artifact"
            | "part"
            | "port"
            | "interface"
            | "stereotype"
            | "activity"
    ) {
        (rest.trim(), Some(tag))
    } else {
        (line, None)
    }
}

fn declaration(
    graph: &mut Graph,
    statement: &str,
    kind: Kind,
    shape: native::Shape,
) -> Result<(), &'static str> {
    let (token, label) = split_title(statement)?;
    if let Some((from, to)) = token.split_once(" as ") {
        if from.trim_start().starts_with('"') {
            graph.node(to, shape, Some(clear_text(from)?))?;
        } else {
            graph.node(from, shape, Some(clear_text(to)?))?;
        }
    } else if let Some(label) = label {
        let text = clear_text(label)?;
        if kind == Kind::Class && (text.starts_with(['+', '-', '#', '~']) || text.contains('(')) {
            let node = graph.node(token, shape, None)?;
            graph.nodes[node].members.push(text);
        } else {
            graph.node(token, shape, Some(text))?;
        }
    } else {
        graph.node(token, shape, None)?;
    }
    Ok(())
}

fn statement(graph: &mut Graph, text: &str, kind: Kind, line: usize) -> Result<(), &'static str> {
    let (mut text, tag) = take_declaration(text);
    let shape = match tag {
        Some("actor" | "usecase" | "state") => native::Shape::Oval,
        Some(_) => native::Shape::Rectangle,
        None => defaults(kind),
    };
    let Some((operator, mut arrow)) = first_arrow(text)? else {
        return declaration(graph, text, kind, shape);
    };
    let mut left = graph.node(&text[..operator], shape, None)?;
    text = &text[operator + arrow.len()..];
    loop {
        if graph.edges.len() >= MAX_EDGES {
            return Err("Слишком много связей.");
        }
        text = text.trim_start();
        let (inline, rest) = if let Some(remainder) = text.strip_prefix('|') {
            let (label, rest) = remainder
                .split_once('|')
                .ok_or("Закройте подпись стрелки знаком |.")?;
            (Some(label), rest)
        } else {
            (None, text)
        };
        let (chain, label) = split_title(rest)?;
        let next = first_arrow(chain)?;
        let right_token = next.map_or(chain, |(position, _)| &chain[..position]);
        let right = if kind == Kind::State && right_token.trim() == "[*]" {
            graph.node("__final_state_marker__(◎)", native::Shape::Oval, None)?
        } else {
            graph.node(right_token, defaults(kind), None)?
        };
        let label = if next.is_none() {
            inline.or(label)
        } else {
            inline
        };
        let reverse = arrow.starts_with('<') && !arrow.ends_with('>');
        let (from, to) = if reverse {
            (right, left)
        } else {
            (left, right)
        };
        graph.edges.push(Edge {
            from,
            to,
            label: clear_text(label.unwrap_or(""))?,
            dashed: arrow.contains('.'),
            arrow: arrow != "--" && arrow != "*--" && arrow != "o--",
            line,
        });
        let Some((position, next_arrow)) = next else {
            break;
        };
        left = right;
        text = &rest[position + next_arrow.len()..];
        arrow = next_arrow;
    }
    Ok(())
}

fn layout(graph: &Graph, flow: Direction) -> Result<Vec<native::Block>, String> {
    let count = graph.nodes.len();
    let mut adjacent = vec![Vec::new(); count];
    let mut incoming = vec![0; count];
    for edge in &graph.edges {
        adjacent[edge.from].push(edge.to);
        incoming[edge.to] += 1;
    }
    let mut rank = vec![None; count];
    let mut queue: VecDeque<_> = incoming
        .iter()
        .enumerate()
        .filter(|(_, size)| **size == 0)
        .map(|(i, _)| (i, 0))
        .collect();
    loop {
        while let Some((node, level)) = queue.pop_front() {
            if rank[node].is_some() {
                continue;
            }
            rank[node] = Some(level);
            for &next in &adjacent[node] {
                queue.push_back((next, level + 1));
            }
        }
        let Some(next) = rank.iter().position(Option::is_none) else {
            break;
        };
        queue.push_back((next, 0));
    }
    let horizontal = matches!(flow, Direction::Right | Direction::Left);
    let max_rank = rank.iter().flatten().copied().max().unwrap_or(0);
    let mut widths = vec![0f32; max_rank + 1];
    let mut footprints = vec![0f32; max_rank + 1];
    let mut blocks = Vec::with_capacity(count);
    for (i, node) in graph.nodes.iter().enumerate() {
        let label = std::iter::once(node.title.as_str())
            .chain(node.members.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        if label.chars().count() > 500 {
            return Err(format!("Блок «{}» превышает 500 знаков.", node.title));
        }
        let lines = label.lines().count().max(1);
        let longest = label
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        let width = (longest as f32 * 8. + 44.).clamp(150., 400.);
        let height = (lines as f32 * 19. + 25.).max(if node.shape == native::Shape::Diamond {
            84.
        } else {
            54.
        });
        let r = rank[i].unwrap_or(0);
        let (primary, secondary) = if horizontal {
            (width, height)
        } else {
            (height, width)
        };
        widths[r] = widths[r].max(primary);
        footprints[r] += secondary + GAP;
        blocks.push(native::Block {
            id: node.id.clone(),
            text: label,
            x: 0.,
            y: 0.,
            shape: node.shape,
            width: Some(width),
            height: Some(height),
            header: None,
            mirror: false,
            dashed: false,
            moveable: true,
            parent: None,
            order: None,
        });
    }
    let widest = footprints.iter().copied().fold(0., f32::max);
    let mut next = footprints
        .iter()
        .map(|&size| 24. + (widest - size) / 2.)
        .collect::<Vec<_>>();
    let mut main = vec![24.; widths.len()];
    for r in 1..main.len() {
        main[r] = main[r - 1] + widths[r - 1] + STEP;
    }
    let end = main.last().copied().unwrap_or(24.) + widths.last().copied().unwrap_or(0.);
    for (i, block) in blocks.iter_mut().enumerate() {
        let r = rank[i].unwrap_or(0);
        let (width, height) = block.dimensions();
        let (primary, secondary) = if horizontal {
            (width, height)
        } else {
            (height, width)
        };
        let position = main[r] + (widths[r] - primary) / 2.;
        let on_axis = if matches!(flow, Direction::Up | Direction::Left) {
            end - position - primary + 24.
        } else {
            position
        };
        (block.x, block.y) = if horizontal {
            (on_axis, next[r])
        } else {
            (next[r], on_axis)
        };
        next[r] += secondary + GAP;
    }
    Ok(blocks)
}

fn links(graph: &Graph, blocks: &[native::Block]) -> Vec<native::Link> {
    let mut seen: HashMap<_, usize> = HashMap::new();
    let mut endpoints = HashSet::new();
    let mut edges = Vec::new();
    for edge in &graph.edges {
        let from = &blocks[edge.from];
        let to = &blocks[edge.to];
        let occurrence = seen.entry((edge.from, edge.to)).or_default();
        let number = *occurrence;
        *occurrence += 1;
        let id = stable_id('e', &[&from.id, &to.id, &number.to_string()]);
        let points = if edge.from == edge.to {
            let (w, h) = from.dimensions();
            let turn = 25. + number as f32 * 10.;
            let (x, y) = (from.x + w, from.y);
            vec![
                [x, y + h / 2.],
                [x + turn, y + h / 2.],
                [x + turn, y - turn],
                [x - w / 2., y - turn],
                [x - w / 2., y],
            ]
        } else if !endpoints.insert((edge.from, edge.to)) {
            let (aw, ah) = from.dimensions();
            let (bw, bh) = to.dimensions();
            let a = [from.x + aw / 2., from.y + ah / 2.];
            let b = [to.x + bw / 2., to.y + bh / 2.];
            let d = [b[0] - a[0], b[1] - a[1]];
            let cap =
                |size: (f32, f32)| (d[0].abs() / (size.0 / 2.)).max(d[1].abs() / (size.1 / 2.));
            let (ra, rb) = (cap((aw, ah)), cap((bw, bh)));
            let shift = (number.min(7) as f32) * 13.;
            let length = d[0].hypot(d[1]);
            vec![
                [a[0] + d[0] / ra, a[1] + d[1] / ra],
                [
                    (a[0] + b[0]) / 2. - d[1] / length * shift,
                    (a[1] + b[1]) / 2. + d[0] / length * shift,
                ],
                [b[0] - d[0] / rb, b[1] - d[1] / rb],
            ]
        } else {
            Vec::new()
        };
        edges.push(native::Link {
            id,
            from: Some(from.id.clone()),
            to: Some(to.id.clone()),
            text: edge.label.clone(),
            points,
            arrow: edge.arrow,
            dashed: edge.dashed,
            parent: None,
            order: None,
        });
    }
    edges
}

pub(super) fn compile(
    source: &str,
    id: &str,
    header_line: usize,
    first: &str,
) -> Result<String, String> {
    let (kind, mut flow) = header(first, header_line)?;
    let mut graph = Graph::default();
    let mut group: Option<(usize, usize)> = None;
    for (i, text) in source.lines().enumerate().skip(header_line) {
        let line = i + 1;
        let text = text.trim().trim_end_matches(';').trim_end();
        if text.is_empty() || text.starts_with("%%") || text.starts_with("//") {
            continue;
        }
        if let Some((node, _)) = group {
            if text == "}" {
                group = None;
            } else {
                let member = clear_text(text).map_err(|error| line_error(line, error))?;
                graph.nodes[node].members.push(member);
            }
            continue;
        }
        if let Some(value) = text.strip_prefix("direction ") {
            flow = direction(value.trim()).map_err(|error| line_error(line, error))?;
            continue;
        }
        if kind == Kind::Class
            && let Some(name) = text
                .strip_prefix("class ")
                .and_then(|value| value.strip_suffix('{'))
        {
            let node = graph
                .node(name.trim(), native::Shape::Rectangle, None)
                .map_err(|error| line_error(line, error))?;
            group = Some((node, line));
            continue;
        }
        statement(&mut graph, text, kind, line).map_err(|error| line_error(line, error))?;
    }
    if let Some((_, line)) = group {
        return Err(line_error(
            line,
            "Не закрыт класс. Завершите его отдельной строкой }.",
        ));
    }
    if graph.nodes.is_empty() && !first.starts_with("flowchart") && !first.starts_with("graph") {
        return Err(line_error(header_line, "Добавьте хотя бы один объект."));
    }
    let blocks = layout(&graph, flow).map_err(|error| line_error(header_line, error))?;
    let links = links(&graph, &blocks);
    let last = graph.edges.last().map_or(header_line, |edge| edge.line);
    native::Diagram {
        version: 1,
        id: id.into(),
        blocks,
        links,
    }
    .encode()
    .map_err(|error| line_error(last, error))
}
