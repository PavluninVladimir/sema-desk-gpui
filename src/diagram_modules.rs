// Trusted, compiled-in editors only. Documents select a language, never a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Launch {
    Text,
    Draw,
    Local(&'static str),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    pub launch: Launch,
    languages: &'static [&'static str],
    name: &'static str,
    starter: &'static str,
}
macro_rules! modules {
    ($($id:ident: $name:literal, $langs:expr, $launch:expr, $starter:expr;)*)=>{
        #[allow(non_upper_case_globals)]
        impl Kind {
            $(pub const $id:Self=Self{name:$name,languages:$langs,launch:$launch,starter:$starter};)*
            pub const ALL:[Self;[$(Self::$id),*].len()]=[$(Self::$id),*];
        }
    }
}
modules! {
    Mermaid: "Mermaid", &["mermaid"], Launch::Text, "flowchart LR\n    A[Начало] --> B[Действие] --> C[Конец]";
    Bpmn: "BPMN 2.0", &["bpmn"], Launch::Local("bpmn/index.html"), include_str!("diagram_modules/bpmn.txt");
    Draw: "Схема Сёмы", &["sema","drawio","draw.io"], Launch::Draw, r#"{"version":1,"id":"template","blocks":[],"links":[]}"#;
    Sketch: "Excalidraw", &["excalidraw"], Launch::Local("index.html"), include_str!("diagram_modules/excalidraw.txt");
    Swagger: "Swagger", &["swagger","openapi"], Launch::Local("swagger/index.html"), r#"{
  "openapi": "3.0.3",
  "info": {"title": "Мой API", "version": "1.0.0"},
  "paths": {"/status": {"get": {"summary": "Проверить состояние", "responses": {"200": {"description": "Сервис доступен"}}}}}
}"#;
}
impl Kind {
    pub fn resolve(lang: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| {
            k.languages
                .iter()
                .any(|name| name.eq_ignore_ascii_case(lang))
        })
    }
    pub fn language(self) -> &'static str {
        self.languages[0]
    }
    pub fn label(self) -> &'static str {
        self.name
    }
    pub fn template(self) -> &'static str {
        self.starter
    }
    pub fn visual(self) -> bool {
        self.launch != Launch::Text
    }
}
#[cfg(test)]
mod tests {
    use super::{Kind, Launch};
    #[test]
    fn registry_is_unambiguous_and_local() {
        for module in Kind::ALL {
            for lang in module.languages {
                assert_eq!(Kind::resolve(lang), Some(module))
            }
            if let Launch::Local(entry) = module.launch {
                assert!(
                    entry
                        .split('/')
                        .all(|part| !matches!(part, "" | "." | "..") && !part.contains(':'))
                );
            }
        }
        assert_eq!(Kind::resolve("OpenAPI"), Some(Kind::Swagger));
        assert_eq!(Kind::resolve("../index.html"), None);
    }
}
