use super::native;
use std::fmt::Display;

mod graph;
mod sequence;
mod timing;

const MAX_SOURCE: usize = 96 * 1024;
const MAX_LINES: usize = 2400;

pub(super) const TEMPLATES: &[(&str, &str)] = &[
    (
        "Блок-схема",
        "flowchart LR\nA(Начало) -> B{Доступ разрешён?}\nB -> C[Открыть] : Да\nB -> D[Отказать] : Нет",
    ),
    (
        "Диаграмма последовательности",
        "sequenceDiagram\nparticipant C as Клиент\nparticipant S as Сервер\nC->>S: Запросить документ\nS-->>C: Вернуть документ",
    ),
    (
        "Диаграмма классов",
        "classDiagram\nclass Order {\n  +number: String\n  +submit()\n}\nclass Item {\n  +price: Money\n}\nOrder *-- Item : содержит",
    ),
    (
        "Диаграмма объектов",
        "objectDiagram LR\nobject cart[Корзина №42]\nobject book[Книга]\ncart -> book : содержит",
    ),
    (
        "Диаграмма компонентов",
        "componentDiagram LR\ncomponent UI[Сёма на Mac] -> API[Сервер] : запрос\nAPI -> DB[Хранилище]",
    ),
    (
        "Диаграмма составной структуры",
        "compositeStructureDiagram LR\npart Core[Ядро] -> Port[Порт] : соединитель\nPort -> Adapter[Адаптер]",
    ),
    (
        "Диаграмма пакетов",
        "packageDiagram TD\npackage Desktop[Сёма на Mac] -> Domain[Предметная область] : импорт\npackage Tests[Проверки] -> Domain",
    ),
    (
        "Диаграмма развёртывания",
        "deploymentDiagram LR\ndevice Mac[Компьютер] -> Server[Сервер] : HTTPS\nServer -> Store[Том данных]",
    ),
    (
        "Диаграмма профилей",
        "profileDiagram LR\nstereotype Local[«local»] -> Component[Component] : расширяет\nLocal -> Tag[«tag» путь]",
    ),
    (
        "Диаграмма деятельности",
        "activityDiagram TD\nStart(Начало) -> Check{Данные полны?}\nCheck -> Save[Сохранить] : Да\nCheck -> Edit[Запросить правку] : Нет\nEdit -> Check",
    ),
    (
        "Диаграмма состояний",
        "stateDiagram-v2\n[*] --> Draft\nDraft: Черновик\nDraft --> Ready : Опубликовать\nReady --> [*]",
    ),
    (
        "Диаграмма вариантов использования",
        "useCaseDiagram LR\nactor User[Пользователь]\nusecase Create(Создать план)\nusecase Track(Проверить ход работы)\nUser -> Create\nUser -> Track",
    ),
    (
        "Диаграмма коммуникации",
        "communicationDiagram LR\nobject UI[Интерфейс] -> Agent[Агент] : 1. Начать\nAgent -> UI : 2. Показать итог",
    ),
    (
        "Обзор взаимодействия",
        "interactionOverviewDiagram TD\nA(Начало) -> B[Получить запрос]\nB -> C{Подтверждён?}\nC -> D[Запустить взаимодействие] : Да\nC -> E(Завершить) : Нет",
    ),
    (
        "Временная диаграмма",
        "timingDiagram\n0: Ожидание\n20: Работа\n300: Готово",
    ),
];

pub(super) fn compile(source: &str, id: &str) -> Result<String, String> {
    if source.len() > MAX_SOURCE || source.lines().count() > MAX_LINES {
        return Err("Исходник превышает 96 КиБ или 2400 строк.".into());
    }
    let (header_line, header) = source
        .lines()
        .enumerate()
        .find_map(|(i, line)| {
            let line = line.trim();
            (!line.is_empty() && !line.starts_with("%%") && !line.starts_with("//"))
                .then_some((i + 1, line))
        })
        .ok_or_else(|| line_error(1, "Укажите тип диаграммы."))?;
    let kind = header.split_whitespace().next().unwrap_or("");
    let output = match kind {
        "sequence" | "sequenceDiagram" => sequence::compile(source, id)?,
        "timing" | "timingDiagram" => timing::compile(source, id, header_line, header)?,
        _ => graph::compile(source, id, header_line, header)?,
    };
    native::read_graph(&output).map_err(|error| line_error(header_line, error))?;
    Ok(output)
}

fn line_error(line: usize, message: impl Display) -> String {
    format!("Строка {line}: {message}")
}

#[cfg(test)]
mod tests {
    use super::{TEMPLATES, compile};
    use crate::view::wiki::diagrams::native;

    #[test]
    fn all_fifteen_templates_compile_to_native_json() {
        assert_eq!(TEMPLATES.len(), 15);
        for (name, source) in TEMPLATES {
            let result =
                compile(source, "template").unwrap_or_else(|error| panic!("{name}: {error}"));
            let diagram = native::read(&result).unwrap();
            assert_eq!(diagram.id, "template", "{name}");
            assert!(
                diagram.blocks.len() >= 2 && !diagram.links.is_empty(),
                "{name}"
            );
            assert_eq!(result.lines().count(), 1, "{name}");
        }
    }

    #[test]
    fn graph_reports_syntax_line_and_keeps_object_ids() {
        let first = compile(
            "flowchart LR\nA[Начало] -> B{Доступ?}\nB --> A : Назад",
            "schedule",
        )
        .unwrap();
        let second = compile(
            "flowchart TD\nB{Нужен доступ?} --> A : Вернуться\nA[Старт] -> B",
            "schedule",
        )
        .unwrap();
        let old = native::read(&first).unwrap();
        let new = native::read(&second).unwrap();
        for item in &old.blocks {
            assert!(new.blocks.iter().any(|other| other.id == item.id));
        }
        for item in &old.links {
            assert!(new.links.iter().any(|other| other.id == item.id));
        }
        let error = compile("%% заголовок\nflowchart LR\nA[не закрыто -> B", "broken").unwrap_err();
        assert!(error.starts_with("Строка 3:"), "{error}");
    }
}
