use super::{graph::stable_id, line_error, native};

const X0: f32 = 190.;
const PLOT: f32 = 860.;
const Y0: f32 = 42.;
const STRIDE: f32 = 47.;
const LIMIT: usize = 60;

#[derive(Debug)]
struct Sample {
    time: f64,
    state: usize,
}

fn block(id: String, text: String, x: f32, y: f32, width: f32) -> native::Block {
    native::Block {
        id,
        text,
        x,
        y,
        shape: native::Shape::Text,
        width: Some(width),
        height: Some(22.),
        header: None,
        mirror: false,
        dashed: false,
        moveable: false,
        parent: None,
        order: None,
    }
}

fn line(id: String, points: Vec<[f32; 2]>, arrow: bool, dashed: bool) -> native::Link {
    native::Link {
        id,
        from: None,
        to: None,
        text: String::new(),
        points,
        arrow,
        dashed,
        parent: None,
        order: None,
    }
}

pub(super) fn compile(
    source: &str,
    id: &str,
    header_line: usize,
    header: &str,
) -> Result<String, String> {
    if header.split_whitespace().count() > 1 {
        return Err(line_error(
            header_line,
            "После timingDiagram сразу перечислите отметки времени с новой строки.",
        ));
    }
    let mut samples: Vec<Sample> = Vec::new();
    let mut states: Vec<(String, String)> = Vec::new();
    for (index, row) in source.lines().enumerate().skip(header_line) {
        let line = index + 1;
        let row = row.trim();
        if row.is_empty() || row.starts_with("%%") || row.starts_with("//") {
            continue;
        }
        let (time, state) = row
            .split_once(':')
            .ok_or_else(|| line_error(line, "Ожидалась строка «время: состояние»."))?;
        let time: f64 = time
            .trim()
            .parse()
            .map_err(|_| line_error(line, "Время должно быть числом в миллисекундах."))?;
        if !time.is_finite() || !(0. ..=1e12).contains(&time) {
            return Err(line_error(
                line,
                "Время должно быть конечным неотрицательным числом до 10¹² мс.",
            ));
        }
        if samples.last().is_some_and(|last| last.time >= time) {
            return Err(line_error(line, "Время должно строго возрастать."));
        }
        if samples.len() == LIMIT {
            return Err(line_error(
                line,
                "Не больше 60 отметок на одной временной диаграмме.",
            ));
        }
        let state = state.trim();
        if state.is_empty()
            || state.chars().count() > 500
            || state.chars().any(|ch| ch.is_control())
        {
            return Err(line_error(
                line,
                "Укажите непустое состояние длиной до 500 знаков.",
            ));
        }
        let index = states
            .iter()
            .position(|(name, _)| name == state)
            .unwrap_or_else(|| {
                states.push((state.into(), time.to_string()));
                states.len() - 1
            });
        samples.push(Sample { time, state: index });
    }
    let Some(last) = samples.last() else {
        return Err(line_error(
            header_line,
            "Добавьте хотя бы одну отметку времени.",
        ));
    };
    let extent = last.time.max(1.) * 1.12;
    let x = |time: f64| X0 + (time / extent) as f32 * PLOT;
    let y = |state: usize| Y0 + state as f32 * STRIDE;
    let axis = y(states.len() - 1) + 35.;
    let right = X0 + PLOT;
    let mut blocks = Vec::new();
    let mut links = vec![
        line(
            "timing-x".into(),
            vec![[X0, axis], [right + 12., axis]],
            true,
            false,
        ),
        line(
            "timing-y".into(),
            vec![[X0, axis], [X0, Y0 - 20.]],
            true,
            false,
        ),
    ];
    blocks.push(block(
        "timing-axis-label".into(),
        "Время, мс".into(),
        right - 16.,
        axis + 54.,
        96.,
    ));
    for (i, (name, first_time)) in states.into_iter().enumerate() {
        let key = stable_id('s', &[&first_time]);
        let at = y(i);
        blocks.push(block(key.clone(), name, 12., at - 11., X0 - 22.));
        links.push(line(
            format!("{key}-grid"),
            vec![[X0 + 1., at], [right, at]],
            false,
            true,
        ));
    }
    let mut step = Vec::new();
    let mut rows = [f32::NEG_INFINITY; 3];
    for (i, sample) in samples.iter().enumerate() {
        let at = x(sample.time);
        if i > 0 {
            step.push([at, y(samples[i - 1].state)]);
        }
        step.push([at, y(sample.state)]);
        let time = sample.time.to_string();
        let key = stable_id('t', &[&time]);
        links.push(line(
            format!("{key}-tick"),
            vec![[at, axis - 4.], [at, axis + 5.]],
            false,
            false,
        ));
        // Точные деления остаются на оси даже там, где подписи слишком близки.
        let width = (time.chars().count() as f32 * 7. + 10.).max(26.);
        if let Some((row, end)) = rows
            .iter_mut()
            .enumerate()
            .find(|(_, end)| at - width / 2. > **end + 4.)
        {
            blocks.push(block(
                key,
                time,
                at - width / 2.,
                axis + 6. + row as f32 * 18.,
                width,
            ));
            *end = at + width / 2.;
        }
    }
    step.push([right, y(last.state)]);
    links.push(line("timing-step".into(), step, false, false));
    native::Diagram {
        version: 1,
        id: id.into(),
        blocks,
        links,
    }
    .encode()
    .map_err(|error| line_error(header_line, error))
}

#[cfg(test)]
mod tests {
    use super::{compile, native};

    #[test]
    fn timing_has_proportional_axis_and_step_transitions() {
        let xml = compile(
            "timingDiagram\n0: Ожидание\n20: Работа\n300: Готово",
            "test",
            1,
            "timingDiagram",
        )
        .unwrap();
        let graph = native::read_graph(&xml).unwrap();
        let p = &graph
            .links
            .iter()
            .find(|line| line.id == "timing-step")
            .unwrap()
            .points;
        assert_eq!(p[1][0], p[2][0]);
        assert_ne!(p[1][1], p[2][1]);
        assert!(((p[1][0] - p[0][0]) / (p[3][0] - p[0][0]) - 20. / 300.).abs() < 0.0001);
        assert!(graph.blocks.iter().any(|block| block.text == "Время, мс"));
    }

    #[test]
    fn timing_locates_invalid_or_repeated_time() {
        for source in [
            "timingDiagram\n0: А\n0: Б",
            "timingDiagram\n20: А\n10: Б",
            "timingDiagram\n1: А\nNaN: Б",
        ] {
            let error = compile(source, "test", 1, "timingDiagram").unwrap_err();
            assert!(error.starts_with("Строка 3:"), "{error}");
        }
    }
}
