use super::line_error;
use crate::view::wiki::diagrams::native::{Block, Diagram, Link, Shape};
use std::collections::HashMap;

const LANE: f32 = 234.;
const LEFT: f32 = 132.;
const HEADER: f32 = 56.;
const LINE: f32 = 21.;
const MAX_DEPTH: usize = 8;
const MAX_PARTICIPANTS: usize = 32;

struct Participant<'a> {
    id: &'a str,
    label: &'a str,
    declared: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Alt,
    Opt,
    Loop,
    Par,
    Critical,
    Break,
}

impl Frame {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "alt" => Self::Alt,
            "opt" => Self::Opt,
            "loop" => Self::Loop,
            "par" => Self::Par,
            "critical" => Self::Critical,
            "break" => Self::Break,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Alt => "alt",
            Self::Opt => "opt",
            Self::Loop => "loop",
            Self::Par => "par",
            Self::Critical => "critical",
            Self::Break => "break",
        }
    }

    fn branch(self, command: &str) -> bool {
        matches!(
            (self, command),
            (Self::Alt, "else") | (Self::Par, "and") | (Self::Critical, "option")
        )
    }
}

enum Placement {
    Over(usize, usize),
    Left(usize),
    Right(usize),
}

enum Event<'a> {
    Message {
        from: usize,
        to: usize,
        label: &'a str,
        dashed: bool,
        arrow: bool,
        number: Option<u32>,
    },
    Note(Placement, &'a str),
    Open(Frame, &'a str),
    Branch(&'a str),
    Close,
}

#[derive(Default)]
struct Sequence<'a> {
    participants: Vec<Participant<'a>>,
    indices: HashMap<&'a str, usize>,
    events: Vec<(usize, Event<'a>)>,
}

impl<'a> Sequence<'a> {
    fn participant(&mut self, id: &'a str, line: usize) -> Result<usize, String> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(line_error(
                line,
                "Укажите короткий идентификатор участника из букв A–Z, цифр, '-' и '_'.",
            ));
        }
        if let Some(&index) = self.indices.get(id) {
            return Ok(index);
        }
        if self.participants.len() == MAX_PARTICIPANTS {
            return Err(line_error(
                line,
                "В последовательности допускается до 32 участников.",
            ));
        }
        let index = self.participants.len();
        self.indices.insert(id, index);
        self.participants.push(Participant {
            id,
            label: id,
            declared: false,
        });
        Ok(index)
    }

    fn note(&mut self, value: &'a str, line: usize) -> Result<Event<'a>, String> {
        let (position, body) = value
            .split_once(':')
            .ok_or_else(|| line_error(line, "У заметки нет двоеточия."))?;
        let (direction, names) = word(position.trim());
        let target = match direction.to_ascii_lowercase().as_str() {
            "over" => {
                let (a, b) = names.split_once(',').unwrap_or((names, names));
                Placement::Over(
                    self.participant(a.trim(), line)?,
                    self.participant(b.trim(), line)?,
                )
            }
            "left" | "right" => {
                let (of, name) = word(names);
                if !of.eq_ignore_ascii_case("of") {
                    return Err(line_error(
                        line,
                        "Укажите 'Note left of A' или 'Note right of A'.",
                    ));
                }
                let index = self.participant(name, line)?;
                if direction.eq_ignore_ascii_case("left") {
                    Placement::Left(index)
                } else {
                    Placement::Right(index)
                }
            }
            _ => {
                return Err(line_error(
                    line,
                    "Допустимы Note over, Note left of и Note right of.",
                ));
            }
        };
        Ok(Event::Note(target, label(body, line)?))
    }

    fn message(
        &mut self,
        source: &'a str,
        line: usize,
        number: Option<u32>,
    ) -> Result<Event<'a>, String> {
        let (direction, body) = source
            .split_once(':')
            .ok_or_else(|| line_error(line, "Ожидалось сообщение вида A->>B: Подпись."))?;
        let arrows = [
            ("-->>", true, true),
            ("->>", false, true),
            ("-->", true, false),
            ("->", false, false),
        ];
        let Some((from, to, dashed, arrow)) =
            arrows.into_iter().find_map(|(marker, dashed, arrow)| {
                direction
                    .split_once(marker)
                    .map(|(from, to)| (from.trim(), to.trim(), dashed, arrow))
            })
        else {
            return Err(line_error(line, "Ожидалась стрелка ->>, -->>, -> или -->."));
        };
        Ok(Event::Message {
            from: self.participant(from, line)?,
            to: self.participant(to, line)?,
            label: label(body, line)?,
            dashed,
            arrow,
            number,
        })
    }
}

fn word(value: &str) -> (&str, &str) {
    value
        .split_once(char::is_whitespace)
        .map_or((value, ""), |(first, rest)| (first, rest.trim_start()))
}

fn label(value: &str, line: usize) -> Result<&str, String> {
    let value = value.trim();
    if value.is_empty()
        || value.chars().count() > 450
        || value.chars().any(|c| c.is_control() && c != '\t')
    {
        return Err(line_error(
            line,
            "Подпись должна содержать от 1 до 450 знаков.",
        ));
    }
    Ok(value)
}

fn parse(source: &str) -> Result<Sequence<'_>, String> {
    if source.len() > 64 * 1024 {
        return Err(line_error(1, "Текст последовательности превышает 64 КиБ."));
    }
    let mut lines = source
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .map(|(i, s)| (i + 1, s.trim()))
        .filter(|(_, s)| !s.is_empty() && !s.starts_with("%%"));
    let (header, kind) = lines
        .next()
        .ok_or_else(|| line_error(1, "Ожидался заголовок sequenceDiagram или sequence."))?;
    if !matches!(
        kind.to_ascii_lowercase().as_str(),
        "sequencediagram" | "sequence"
    ) {
        return Err(line_error(
            header,
            "Ожидался заголовок sequenceDiagram или sequence.",
        ));
    }
    let mut sequence = Sequence::default();
    let mut stack = Vec::new();
    let mut autonumber: Option<(u32, u32)> = None;
    for (line, value) in lines {
        let (first, rest) = word(value);
        let command = first.to_ascii_lowercase();
        let event = match command.as_str() {
            "participant" | "actor" => {
                let (id, rest) = word(rest);
                let name = if rest.is_empty() {
                    id
                } else {
                    let (as_word, text) = word(rest);
                    if !as_word.eq_ignore_ascii_case("as") {
                        return Err(line_error(line, "Ожидалось participant A as Название."));
                    }
                    label(text, line)?
                };
                if name.chars().count() > 64 {
                    return Err(line_error(
                        line,
                        "Название участника должно содержать до 64 знаков.",
                    ));
                }
                let index = sequence.participant(id, line)?;
                let participant = &mut sequence.participants[index];
                if participant.declared {
                    return Err(line_error(line, "Этот участник уже объявлен."));
                }
                participant.label = name;
                participant.declared = true;
                continue;
            }
            "autonumber" => {
                let mut values = rest.split_whitespace();
                let mut number = || {
                    values.next().map_or(Some(1), |value| {
                        value.parse::<u32>().ok().filter(|n| *n > 0)
                    })
                };
                let (Some(start), Some(step)) = (number(), number()) else {
                    return Err(line_error(
                        line,
                        "Начало и шаг autonumber должны быть положительными целыми числами.",
                    ));
                };
                if values.next().is_some() {
                    return Err(line_error(
                        line,
                        "Допустимы только начало и шаг autonumber.",
                    ));
                }
                autonumber = Some((start, step));
                continue;
            }
            "note" => sequence.note(rest, line)?,
            "else" | "and" | "option" => {
                if !stack
                    .last()
                    .is_some_and(|(frame, _): &(Frame, usize)| frame.branch(&command))
                {
                    return Err(line_error(
                        line,
                        "Ветка не соответствует открытому фрагменту.",
                    ));
                }
                Event::Branch(if rest.is_empty() {
                    first
                } else {
                    label(rest, line)?
                })
            }
            "end" => {
                if !rest.is_empty() || stack.pop().is_none() {
                    return Err(line_error(
                        line,
                        "Нет открытого фрагмента для end или после end есть лишний текст.",
                    ));
                }
                Event::Close
            }
            _ => {
                if let Some(frame) = Frame::parse(&command) {
                    if stack.len() == MAX_DEPTH {
                        return Err(line_error(line, "Слишком много вложенных фрагментов."));
                    }
                    stack.push((frame, line));
                    Event::Open(
                        frame,
                        if rest.is_empty() {
                            ""
                        } else {
                            label(rest, line)?
                        },
                    )
                } else {
                    let event = sequence.message(value, line, autonumber.map(|(n, _)| n))?;
                    if let Some((number, step)) = &mut autonumber {
                        *number = number.checked_add(*step).ok_or_else(|| {
                            line_error(line, "Переполнилась нумерация сообщений.")
                        })?;
                    }
                    event
                }
            }
        };
        if sequence.events.len() == 300 {
            return Err(line_error(line, "Слишком много событий для одного холста."));
        }
        sequence.events.push((line, event));
    }
    if let Some((_, line)) = stack.last() {
        return Err(line_error(*line, "Этот фрагмент не закрыт словом end."));
    }
    if sequence.participants.is_empty() {
        return Err(line_error(header, "Добавьте участника или сообщение."));
    }
    Ok(sequence)
}

fn center(index: usize) -> f32 {
    LEFT + index as f32 * LANE
}

fn wrap(text: &str, width: f32) -> Vec<String> {
    let capacity = ((width - 10.) / 9.5).max(5.) as usize;
    let mut rows = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        if !row.is_empty() && row.chars().count() + word.chars().count() + 1 > capacity {
            rows.push(std::mem::take(&mut row));
        }
        if !row.is_empty() {
            row.push(' ');
        }
        for ch in word.chars() {
            if row.chars().count() == capacity {
                rows.push(std::mem::take(&mut row));
            }
            row.push(ch);
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn block(id: String, text: String, shape: Shape, rect: [f32; 4]) -> Block {
    let [x, y, width, height] = rect;
    Block {
        id,
        text,
        x,
        y,
        shape,
        width: Some(width),
        height: Some(height),
        header: None,
        mirror: false,
        dashed: false,
        moveable: false,
        parent: None,
        order: None,
    }
}

fn text_blocks(
    blocks: &mut Vec<Block>,
    id: &str,
    rows: Vec<String>,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let height = rows.len() as f32 * LINE;
    for (index, row) in rows.into_iter().enumerate() {
        blocks.push(block(
            format!("{id}-{index}"),
            row,
            Shape::Text,
            [x, y + index as f32 * LINE, width, LINE],
        ));
    }
    height
}

pub(super) fn compile(source: &str, id: &str) -> Result<String, String> {
    let Sequence {
        participants,
        events,
        ..
    } = parse(source)?;
    let mut diagram = Diagram {
        version: 1,
        id: id.into(),
        blocks: Vec::new(),
        links: Vec::new(),
    };
    let mut frames = Vec::new();
    let mut y = HEADER + 25.;
    let right = center(participants.len() - 1) + 146.;
    let mut last_line = 1;
    let participant_id = |index: usize| format!("seq-p-{}", participants[index].id);

    for (index, (line, event)) in events.into_iter().enumerate() {
        last_line = line;
        let key = format!("seq-e-{index}");
        match event {
            Event::Message {
                from,
                to,
                label,
                dashed,
                arrow,
                number,
            } => {
                let caption = number.map_or_else(|| label.to_owned(), |n| format!("{n}. {label}"));
                let (start, end) = (center(from), center(to));
                let is_self = from == to;
                let x = if is_self {
                    start + 10.
                } else {
                    start.min(end) + 6.
                };
                let width = if is_self {
                    LANE - 26.
                } else {
                    (end - start).abs() - 12.
                };
                let rows = wrap(&caption, width);
                let standalone = is_self || rows.len() != 1;
                if standalone {
                    y += text_blocks(
                        &mut diagram.blocks,
                        &format!("{key}-label"),
                        rows,
                        x,
                        y,
                        width,
                    ) + 3.;
                } else {
                    y += 25.;
                }
                let points = if is_self {
                    vec![
                        [start, y],
                        [start + 53., y],
                        [start + 53., y + 28.],
                        [start, y + 28.],
                    ]
                } else {
                    vec![[start, y], [end, y]]
                };
                diagram.links.push(Link {
                    id: key,
                    from: Some(participant_id(from)),
                    to: Some(participant_id(to)),
                    text: if standalone { String::new() } else { caption },
                    points,
                    arrow,
                    dashed,
                    parent: None,
                    order: Some(2000 + index),
                });
                y += if is_self { 43. } else { 23. };
            }
            Event::Note(placement, text) => {
                let (x, width) = match placement {
                    Placement::Over(a, b) => {
                        (center(a.min(b)) - 72., (center(a) - center(b)).abs() + 144.)
                    }
                    Placement::Left(index) => (center(index) - 131., 122.),
                    Placement::Right(index) => (center(index) + 10., 122.),
                };
                let rows = wrap(text, width - 18.);
                let height = rows.len() as f32 * LINE + 16.;
                diagram.blocks.push(block(
                    format!("{key}-note"),
                    String::new(),
                    Shape::Rectangle,
                    [x, y, width, height],
                ));
                text_blocks(
                    &mut diagram.blocks,
                    &format!("{key}-note-text"),
                    rows,
                    x + 8.,
                    y + 8.,
                    width - 16.,
                );
                y += height + 12.;
            }
            Event::Open(frame, text) => {
                let x = 9. + frames.len() as f32 * 13.;
                let width = right - x * 2.;
                let slot = diagram.blocks.len();
                diagram.blocks.push(block(
                    format!("{key}-frame"),
                    frame.label().into(),
                    Shape::Frame,
                    [x, y, width, 16.],
                ));
                frames.push(slot);
                let rows = wrap(text, width - 68.);
                let label_height = text_blocks(
                    &mut diagram.blocks,
                    &format!("{key}-frame-text"),
                    rows,
                    x + 54.,
                    y + 4.,
                    width - 66.,
                );
                y += label_height.max(24.) + 12.;
            }
            Event::Branch(text) => {
                let slot = *frames
                    .last()
                    .ok_or_else(|| line_error(line, "Ветка вне фрагмента."))?;
                let x = diagram.blocks[slot].x;
                let width = diagram.blocks[slot].width.unwrap_or(right - x * 2.);
                let mut rule = block(
                    format!("{key}-branch"),
                    String::new(),
                    Shape::Line,
                    [x, y, width, 2.],
                );
                rule.dashed = true;
                diagram.blocks.push(rule);
                y += 6.;
                let rows = wrap(text, width - 34.);
                y += text_blocks(
                    &mut diagram.blocks,
                    &format!("{key}-branch-text"),
                    rows,
                    x + 16.,
                    y,
                    width - 32.,
                ) + 10.;
            }
            Event::Close => {
                let slot = frames
                    .pop()
                    .ok_or_else(|| line_error(line, "Нет открытого фрагмента."))?;
                y += 4.;
                diagram.blocks[slot].height = Some(y - diagram.blocks[slot].y);
                y += 10.;
            }
        }
        if y > 11_800. {
            return Err(line_error(
                line,
                "Последовательность превышает допустимую высоту холста.",
            ));
        }
    }
    for (index, participant) in participants.iter().enumerate() {
        let mut lifeline = block(
            participant_id(index),
            participant.label.into(),
            Shape::Lifeline,
            [center(index) - 93., 10., 186., y + HEADER],
        );
        lifeline.header = Some(HEADER);
        lifeline.mirror = true;
        lifeline.order = Some(index);
        diagram.blocks.push(lifeline);
    }
    for (index, block) in diagram.blocks.iter_mut().enumerate() {
        if block.order.is_none() {
            block.order = Some(100 + index);
        }
    }
    diagram
        .encode()
        .map_err(|error| line_error(last_line, error))
}

#[cfg(test)]
mod tests {
    use super::{Shape, compile};
    use crate::view::wiki::diagrams::native::read;

    #[test]
    fn real_sema_sequence_compiles() {
        let Some(path) = std::env::var_os("SEMA_TEST_SEQUENCE") else {
            return;
        };
        let source = std::fs::read_to_string(path).unwrap();
        let json = compile(&source, "real-sequence").unwrap();
        let view = read(&json).unwrap();
        let count = view.links.len();
        assert_eq!(count, 26, "Сообщения в реальной последовательности");
        assert_eq!(
            view.blocks
                .iter()
                .filter(|block| block.shape == Shape::Lifeline)
                .count(),
            5
        );
        assert_eq!(
            view.blocks
                .iter()
                .filter(|block| block.shape == Shape::Frame)
                .count(),
            8
        );
        assert!(view.blocks.iter().any(|block| block.id.ends_with("-note")));
        assert!(
            view.links
                .iter()
                .any(|link| link.from == link.to && link.points.len() == 4)
        );
        assert!(view.links.iter().any(|link| link.dashed));
        eprintln!("Последовательность Сёмы: {count} сообщений");
    }

    #[test]
    fn labels_wrap_and_ids_remain_stable_when_renamed() {
        let body = "sequence\nparticipant A as Точка\nparticipant B as Узел\nautonumber\nA->>B: Коротко\nB-->>B: Длинная подпись для собственной стрелки с переносом на следующую строку";
        let a = read(&compile(body, "example").unwrap()).unwrap();
        let b = read(
            &compile(
                &body.replace("Точка", "Начало").replace("Коротко", "Ответ"),
                "example",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(a.links[0].text, "1. Коротко");
        assert_eq!(a.links[0].id, b.links[0].id);
        assert_eq!(a.blocks.last().unwrap().id, b.blocks.last().unwrap().id);
        assert!(a.links[1].text.is_empty());
        assert!(
            a.blocks
                .iter()
                .any(|block| block.id == format!("{}-label-1", a.links[1].id))
        );
    }

    #[test]
    fn reports_useful_source_lines() {
        for (text, line) in [
            ("sequence\nA->>B сообщение без двоеточия", 2),
            ("sequence\nalt одна ветка\nA->>B: Сообщение", 2),
            ("sequence\nelse чужая ветка", 2),
            ("sequence\nNote over A, B, C: лишний участник", 2),
            ("sequence\nautonumber 1 0", 2),
            ("sequence\nparticipant A\nparticipant A", 3),
        ] {
            let error = compile(text, "invalid").unwrap_err();
            assert!(error.starts_with(&format!("Строка {line}:")), "{error}");
        }
    }
}
