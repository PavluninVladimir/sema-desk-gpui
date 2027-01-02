//! UI-DSL Сёмы: документ экрана, как его отдаёт Sema Server
//! (`server/internal/api/ui.go` в репозитории sema). Приложение не знает
//! предметной области: оно рисует компоненты и отправляет действия.
//! Поля, которых здесь нет, просто пропускаются — новый сервер не роняет
//! старое приложение.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

/// Версия словаря, которую читает приложение (`X-Sema-UI`). Незнакомые
/// типы компонентов не ломают экран: они показываются строкой-заглушкой.
pub const DICTIONARY: u32 = 33;

// Go сериализует пустой nil-срез значений роли как null даже внутри map.
// Другие типы остаются ошибками протокола.
fn option_sets<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, Vec<String>>, D::Error> {
    let sets: HashMap<String, Option<Vec<String>>> = null_default(d)?;
    Ok(sets.into_iter().map(|(k, v)| (k, v.unwrap_or_default())).collect())
}

fn null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Document {
    pub space_exchange: Option<SpaceExchange>,
    pub wiki: Option<WikiWorkspace>,
    pub desk_alert: i64,
    pub desk_signals: Option<Vec<[i64; 3]>>,
    pub dictionary: u32,
    pub layout: String,
    pub title: String,
    pub heading: String,
    pub subheading: String,
    pub status: Option<Badge>,
    pub toolbar_actions: Vec<Action>,
    pub toolbar_menu: Vec<Action>,
    #[serde(deserialize_with = "null_default")]
    pub header_selects: Vec<Select>,
    pub notice: Option<Notice>,
    pub panel: Vec<PanelItem>,
    pub mail_page: Option<MailPage>,
    pub mail_sender: Option<MailSender>,
    pub mail_projects: bool,
    pub panel_title: String,
    pub panel_kind: String,
    pub active_panel: String,
    pub composer: Option<Composer>,
    pub screen: String,
    pub screens: Vec<Screen>,
    pub active: String,
    pub footer: String,
    pub tabs: Vec<Filter>,
    pub active_tab: String,
    pub subtabs: Vec<Filter>,
    pub active_subtab: String,
    pub filters: Vec<Filter>,
    pub active_filter: String,
    #[serde(deserialize_with = "option_sets")]
    pub option_sets: HashMap<String, Vec<String>>,
    #[serde(deserialize_with = "null_default")]
    pub components: Vec<Component>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Filter {
    pub id: String,
    pub title: String,
    pub badge: String,
    pub level: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MailSender {
    pub key: String,
    pub name: String,
    pub email: String,
    pub exchange: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MailPage {
    pub key: String,
    pub total: usize,
    pub next: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PanelItem {
    pub thread_keys: Vec<String>,
    pub sender_key: String,
    pub unread: bool,
    pub starred: bool,
    pub day_label: String,
    pub preview: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub group: String,
    pub level: String,
    pub meta: String,
    pub depth: u32,
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Composer {
    pub placeholder: String,
    pub field: String,
    pub submit: Action,
    pub attach: Option<Action>,
    pub peer: String,
    pub call: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Notice {
    pub text: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Screen {
    pub icon: String,
    pub add: Option<Action>,
    pub id: String,
    pub title: String,
    pub badge: String,
    pub level: String,
    pub group: String,
    pub pinned: bool,
    pub children: Vec<Screen>,
    pub no_self: bool,
    pub open: bool,
    pub divider: bool,
    pub initials: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Select {
    pub name: String,
    pub value: String,
    // С optionsRef сервер передаёт options: null, даже если набор заполнен.
    #[serde(deserialize_with = "null_default")]
    pub options: Vec<String>,
    pub action: Action,
    pub label: String,
    pub options_ref: String,
}

impl Select {
    pub fn choice(&self, value: &str) -> (Action, HashMap<String, String>) {
        let mut action = self.action.clone();
        action.label = value.to_owned();
        (action, HashMap::from([(self.name.clone(), value.to_owned())]))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Component {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub text: String,
    pub style: String,
    pub role: String,
    pub meta: String,
    pub title: String,
    pub subtitle: String,
    pub caption: String,
    pub badge: String,
    pub avatar: String,
    pub toggle: String,
    pub selects: Vec<Select>,
    pub badges: Vec<Badge>,
    pub progress: Option<f64>,
    pub unit: String,
    pub columns: Vec<String>,
    pub cells: Vec<Cell>,
    pub layout: String,
    pub tint: String,
    pub menu: Vec<Action>,
    pub detail: String,
    pub dot: String,
    pub level: String,
    pub props: Vec<Prop>,
    pub facts: Vec<Prop>,
    pub graph: Option<Graph>,
    pub expanded: bool,
    pub expand: String,
    #[serde(deserialize_with = "null_default")]
    pub children: Vec<Component>,
    pub collapsed: bool,
    pub lazy: String,
    #[serde(deserialize_with = "null_default")]
    pub fields: Vec<Field>,
    pub submit: Option<Action>,
    pub deferred: bool,
    #[serde(deserialize_with = "null_default")]
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Graph {
    #[serde(deserialize_with = "null_default")]
    pub nodes: Vec<GraphNode>,
    #[serde(deserialize_with = "null_default")]
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub area: String,
    pub color: String,
    pub dim: bool,
    pub selected: bool,
    pub target: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Field {
    pub signatures: Vec<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub label: String,
    pub hint: String,
    pub value: String,
    pub revision: String,
    pub disabled: Vec<String>,
    pub group: String,
    pub more: bool,
    pub options: Vec<String>,
    #[serde(rename = "option_labels")]
    pub option_labels: Vec<String>,
    pub unit: String,
    pub instant: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Cell {
    pub title: String,
    pub state: String,
    pub text: String,
    pub level: String,
    pub select: Option<Select>,
    pub action: Action,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prop {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Action {
    pub action: String,
    pub target: String,
    pub label: String,
    pub style: String,
    pub prompt: String,
    pub confirm: String,
    pub confirm_ok: String,
    pub value: String,
    pub secure: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Badge {
    pub text: String,
    pub color: String,
    pub level: String,
}

impl Component {
    // В строке figs сервер передаёт пары «значение + подпись» без поля type.
    // Явно типизированные метрики и обычные карточки рисуются как прежде.
    pub fn inline_figure(&self, child: &Component) -> Option<String> {
        if self.kind != "figs" || !child.kind.is_empty() || child.text.is_empty() {
            return None;
        }
        Some(if child.unit.is_empty() {
            child.text.clone()
        } else {
            format!("{} {}", child.text, child.unit)
        })
    }

    /// Главная строка: у строк настроек имя лежит в subtitle, а title пуст.
    pub fn name(&self) -> &str {
        if !self.title.is_empty() { &self.title } else { &self.subtitle }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_accept_plain_values_only_in_their_group() {
        let group: Component = serde_json::from_str(
            r#"{"type":"figs","children":[{"title":"отказов","text":"0"},{"title":"занимают","text":"12","unit":"МиБ"},{"type":"metric","text":"4"}]}"#,
        ).unwrap();
        assert_eq!(group.inline_figure(&group.children[0]).as_deref(), Some("0"));
        assert_eq!(group.inline_figure(&group.children[1]).as_deref(), Some("12 МиБ"));
        assert_eq!(group.inline_figure(&group.children[2]), None);
        assert_eq!(Component::default().inline_figure(&group.children[0]), None);
    }

    #[test]
    fn null_components_and_unknown_fields_do_not_break() {
        let d: Document = serde_json::from_str(
            r#"{"title":"Сёма","components":null,"новое":1,"screens":[{"id":"inbox","title":"Почта","children":[]}]}"#,
        )
        .unwrap();
        assert!(d.components.is_empty());
        assert_eq!(d.screens[0].id, "inbox");
    }

    #[test]
    fn models_without_providers_keep_valid_choices_and_roles() {
        let doc: Document = serde_json::from_str(
            r#"{"screen":"settings:models","optionSets":{"модели":null,"запасные":["нет"],"слышащие":["нет","голос"]},"components":[{"type":"table","children":[{"cells":[{"select":{"optionsRef":"модели","options":null}},{"select":{"optionsRef":"слышащие","options":null}}]}]}]}"#
        ).unwrap();
        let select = doc.components[0].children[0].cells[0].select.as_ref().unwrap();
        assert!(select.options.is_empty());
        assert!(doc.option_sets[&select.options_ref].is_empty());
        let speech = doc.components[0].children[0].cells[1].select.as_ref().unwrap();
        assert_eq!(doc.option_sets[&speech.options_ref], ["нет", "голос"]);
        assert_eq!(doc.option_sets["запасные"], ["нет"]);
        assert_eq!(doc.option_sets["слышащие"], ["нет", "голос"]);
        let full: Document = serde_json::from_str(r#"{"optionSets":{"модели":["A","B"]}}"#).unwrap();
        assert_eq!(full.option_sets["модели"], ["A","B"]);
        assert!(serde_json::from_str::<Document>(r#"{"optionSets":null}"#).unwrap().option_sets.is_empty());
        assert!(serde_json::from_str::<Document>(r#"{"optionSets":{"модели":42}}"#).is_err());
    }

    #[test]
    fn field_option_labels_keep_their_name() {
        let f: Field =
            serde_json::from_str(r#"{"type":"segments","name":"x","label":"X","options":["a"],"option_labels":["А"]}"#)
                .unwrap();
        assert_eq!(f.option_labels, vec!["А"]);
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all="PascalCase")]
pub struct WikiWorkspace {
    #[serde(deserialize_with="null_default")]
    pub processes:Vec<DiagramEntry>,
    #[serde(deserialize_with="null_default")]
    pub diagrams:Vec<DiagramEntry>,
    pub project:String,
    pub current:WikiPage,
    #[serde(deserialize_with="null_default")]
    pub pages:Vec<WikiPage>,
    #[serde(deserialize_with="null_default")]
    pub backlinks:Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all="PascalCase")]
pub struct WikiPage {
    #[serde(rename="ID")]
    pub id:String,
    pub title:String,
    pub body:String,
    pub parent:String,
    pub project:String,
    pub favorite:bool,
    pub created:i64,
    pub updated:i64,
    pub properties:std::collections::HashMap<String,Vec<String>>,
    pub property_types:std::collections::HashMap<String,String>,
    pub version:i64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all="PascalCase")]
pub struct DiagramEntry {
    #[serde(rename="XML")]
    pub xml:String,
    #[serde(rename="ProcessID")]
    pub process_id:String,
    pub name:String,
    #[serde(rename="PageID")]
    pub page_id:String,
    pub version:i64,
    pub title:String,
    pub project:String,
    pub language:String,
    pub offset:usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpaceExchange {
    pub profile_status: String,
    pub profile_peer: String,
    pub profile_selected: bool,
    pub listen: String,
    pub paired: bool,
    pub connected: bool,
}
