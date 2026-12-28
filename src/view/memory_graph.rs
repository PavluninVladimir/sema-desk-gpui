use super::{Desk, c, dsl, eid, pal, s, text};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

// Те же пределы представления, что у PWA. Сервер отдельно ограничивает саму выдачу.
const DRAWN: usize = 44;
const LISTED: usize = 200;
pub(super) const EYES_ACTION: &str = "set_graph_eyes";

pub(super) fn eyes_select(doc: &dsl::Document) -> Option<dsl::Select> {
    if doc.screen != "memory:graph" && !doc.screen.starts_with("memory:node:") {
        return None;
    }
    let mut select = doc
        .header_selects
        .iter()
        .find(|select| select.action.action == EYES_ACTION && select.name == "value")?
        .clone();
    if select.label.is_empty() {
        select.label = "Глазами".into();
    }
    Some(select)
}

struct PlacedNode<'a> {
    node: &'a dsl::GraphNode,
    at: [f32; 2],
    diameter: f32,
}

#[derive(Default)]
struct Diagram<'a> {
    nodes: Vec<PlacedNode<'a>>,
    lines: Vec<[[f32; 2]; 2]>,
}

fn diagram(graph: &dsl::Graph) -> Diagram<'_> {
    let known: HashSet<_> = graph.nodes.iter().map(|node| node.id.as_str()).collect();
    let focus = graph.nodes.iter().find(|node| node.selected);
    let mut weight = HashMap::new();
    let mut neighbors = HashSet::new();
    for edge in &graph.edges {
        let (from, to) = (edge.from.as_str(), edge.to.as_str());
        if !known.contains(from) || !known.contains(to) {
            continue;
        }
        *weight.entry(from).or_insert(0) += 1;
        *weight.entry(to).or_insert(0) += 1;
        if let Some(focus) = focus {
            if from == focus.id {
                neighbors.insert(to);
            } else if to == focus.id {
                neighbors.insert(from);
            }
        }
    }

    let mut ranked: Vec<_> = graph.nodes.iter().collect();
    ranked.sort_by_key(|node| {
        Reverse((
            node.selected,
            neighbors.contains(node.id.as_str()),
            weight.get(node.id.as_str()).copied().unwrap_or(0),
        ))
    });
    ranked.truncate(DRAWN);

    // Как в PWA, выбранный узел в центре, дальше кольца по мере связности.
    // Доли от размеров поля одинаково размещают линии и интерактивные узлы.
    let mut positions = HashMap::new();
    let mut diagram = Diagram::default();
    let (mut ring, mut place, mut capacity) = (0, 0, 1);
    let rings = match ranked.len() {
        0 | 1 => 0,
        2..=9 => 1,
        10..=25 => 2,
        _ => 3,
    };
    let step = (304.0_f32 / rings.max(1) as f32).min(118.);
    for node in ranked {
        if place == capacity {
            ring += 1;
            place = 0;
            capacity = (TAU * 118. * ring as f32 / 92.) as usize;
        }
        let angle = TAU * (place as f32 + ring as f32 / 4.) / capacity as f32;
        let distance = ring as f32 * step;
        let at = [
            0.5 + distance * angle.cos() / 1080.,
            0.5 + distance * angle.sin() / 700.,
        ];
        let degree = weight.get(node.id.as_str()).copied().unwrap_or(0);
        let diameter = 12. + (degree as f32 * 2.).min(16.);
        positions.insert(node.id.as_str(), at);
        diagram.nodes.push(PlacedNode { node, at, diameter });
        place += 1;
    }
    let mut drawn = HashSet::new();
    for edge in &graph.edges {
        let (from, to) = (edge.from.as_str(), edge.to.as_str());
        let (Some(a), Some(b)) = (positions.get(from), positions.get(to)) else {
            continue;
        };
        // Между парой узлов достаточно одной линии, даже если отношений несколько.
        if from != to && drawn.insert((from.min(to), from.max(to))) {
            diagram.lines.push([*a, *b]);
        }
    }
    diagram
}

fn node_target(node: &dsl::GraphNode) -> Option<&str> {
    let id = node.target.strip_prefix("memory:node:")?;
    // У некоторых узлов перехода нет. Адрес не подставляется по одному только ID.
    (id == node.id && id.bytes().all(|byte| byte.is_ascii_digit()) && id.parse::<i64>().ok()? > 0)
        .then_some(node.target.as_str())
}

fn area_color(color: &str) -> Hsla {
    if let Some(hex) = color.strip_prefix('#').filter(|hex| hex.len() == 6) {
        if let Ok(value) = u32::from_str_radix(hex, 16) {
            return rgb(value).into();
        }
    }
    c(pal::ACCENT)
}

fn node_name(node: &dsl::GraphNode) -> String {
    if node.area.is_empty() {
        node.label.clone()
    } else {
        format!("{} · {}", node.label, node.area)
    }
}

impl Desk {
    pub(super) fn memory_graph(
        &self,
        graph: Option<&dsl::Graph>,
        path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(graph) = graph.filter(|graph| !graph.nodes.is_empty()) else {
            return text("Связей пока нет", 13., pal::MUTED).into_any_element();
        };
        let diagram = diagram(graph);
        let lines = diagram.lines;
        let mut surface = div().relative().w_full().min_w(px(580.)).h(px(445.)).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    if lines.is_empty() {
                        return;
                    }
                    let mut shape = PathBuilder::stroke(px(1.));
                    let to_point = |[x, y]: [f32; 2]| {
                        bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
                    };
                    for [from, to] in &lines {
                        shape.move_to(to_point(*from));
                        shape.line_to(to_point(*to));
                    }
                    if let Ok(strokes) = shape.build() {
                        window.paint_path(strokes, c(pal::MUTED).opacity(0.35));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        for (index, placed) in diagram.nodes.iter().enumerate() {
            let node = placed.node;
            let [x, y] = placed.at;
            let name = node_name(node);
            let color = area_color(&node.color).opacity(if node.dim { 0.35 } else { 1. });
            let diameter = px(placed.diameter);
            let dot = div().size(diameter).rounded_full().bg(color);
            let hit_size = 34.;
            let marker = div()
                .absolute()
                .left(relative(x))
                .top(relative(y))
                .ml(px(-hit_size / 2.))
                .mt(px(-hit_size / 2.))
                .size(px(hit_size))
                .flex()
                .items_center()
                .justify_center();
            let marker = if let Some(target) = node_target(node).map(str::to_owned) {
                marker.child(
                    Button::new(eid(format!("{path}.node.{index}")))
                        .ghost()
                        .size_full()
                        .p_0()
                        .rounded_full()
                        .disabled(self.busy)
                        .when(node.selected, |button| {
                            button.border_2().border_color(c(pal::ACCENT))
                        })
                        .accessibility_label(s(&name))
                        .tooltip(s(&name))
                        .child(dot)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate(target.clone(), cx);
                        })),
                )
            } else {
                marker.child(dot)
            };
            surface = surface.child(marker).child(
                text(
                    &node.label,
                    11.,
                    if node.dim { pal::FAINT } else { pal::TEXT },
                )
                .absolute()
                .left(relative(x))
                .top(relative(y))
                .w(px(90.))
                .ml(px(-45.))
                .mt(px(18.))
                .text_center()
                .truncate(),
            );
        }
        let key = format!("{path}.graph-list");
        let open = self.sections.get(&key).copied().unwrap_or(false);
        let count = format!("{} из {} узлов", diagram.nodes.len(), graph.nodes.len());
        let mut contents = v_flex()
            .w_full()
            .rounded(px(10.))
            .border_1()
            .border_color(c(pal::BORDER))
            .bg(c(pal::CARD))
            .child(
                div()
                    .id(eid(format!("{path}.graph")))
                    .w_full()
                    .overflow_x_scroll()
                    .child(surface),
            )
            .child(
                h_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(8.))
                    .flex_wrap()
                    .child(text(&count, 12., pal::MUTED))
                    .child(
                        Button::new(eid(format!("{path}.graph-toggle")))
                            .ghost()
                            .small()
                            .label(if open {
                                "Свернуть список"
                            } else {
                                "Списком"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sections.insert(key.clone(), !open);
                                cx.notify();
                            })),
                    ),
            );
        if open {
            for (index, node) in graph.nodes.iter().take(LISTED).enumerate() {
                let name = node_name(node);
                let line = if let Some(target) = node_target(node).map(str::to_owned) {
                    Button::new(eid(format!("{path}.listed.{index}")))
                        .ghost()
                        .w_full()
                        .justify_start()
                        .disabled(self.busy)
                        .accessibility_label(s(&name))
                        .tooltip(s(&name))
                        .child(text(&name, 13., pal::TEXT).truncate())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate(target.clone(), cx);
                        }))
                        .into_any_element()
                } else {
                    text(&name, 13., pal::TEXT).p(px(8.)).into_any_element()
                };
                contents = contents.child(div().px(px(6.)).child(line));
            }
        }
        contents.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{DRAWN, diagram, dsl, eyes_select, node_name, node_target};

    #[test]
    fn reads_server_graph_and_connects_only_drawn_nodes() {
        let doc: dsl::Document = serde_json::from_str(
            r##"{"screen":"memory:graph","components":[{"type":"graph","graph":{
                "nodes":[
                    {"id":"1","label":"Опыт","area":"код","color":"#3D7E55","target":"memory:node:1"},
                    {"id":"2","label":"Модель","dim":true,"selected":true,"target":"memory:node:2"},
                    {"id":"3","label":"Частное"}
                ],
                "edges":[{"from":"1","to":"2","label":"проверяет"},{"from":"2","to":"1"},
                         {"from":"2","to":"99"}]
            }}]}"##,
        )
        .unwrap();
        let graph = doc.components[0].graph.as_ref().unwrap();
        let drawn = diagram(graph);
        assert_eq!(drawn.nodes.len(), 3);
        assert_eq!(drawn.nodes[0].node.id, "2");
        assert_eq!(drawn.nodes[0].at, [0.5, 0.5]);
        assert_eq!(drawn.lines, vec![[drawn.nodes[1].at, drawn.nodes[0].at]]);
        assert!(drawn.nodes[0].node.dim);
        assert_eq!(node_target(drawn.nodes[0].node), Some("memory:node:2"));
        assert_eq!(node_target(drawn.nodes[2].node), None);
        assert_eq!(node_name(drawn.nodes[1].node), "Опыт · код");
    }

    #[test]
    fn keeps_focus_and_neighbors_inside_draw_limit() {
        let graph = dsl::Graph {
            nodes: (1..=230)
                .map(|number| dsl::GraphNode {
                    id: number.to_string(),
                    selected: number == 230,
                    ..Default::default()
                })
                .collect(),
            edges: (2..=100)
                .map(|number| dsl::GraphEdge {
                    from: "1".into(),
                    to: number.to_string(),
                })
                .chain([dsl::GraphEdge {
                    from: "230".into(),
                    to: "229".into(),
                }])
                .collect(),
        };
        let drawn = diagram(&graph);
        assert_eq!(drawn.nodes.len(), DRAWN);
        assert_eq!(drawn.nodes[0].node.id, "230");
        assert_eq!(drawn.nodes[1].node.id, "229");
        assert_eq!(drawn.nodes[2].node.id, "1");
        assert!(drawn.lines.len() < graph.edges.len());
        assert!(
            drawn
                .nodes
                .iter()
                .all(|node| node.at.iter().all(|x| (0. ..=1.).contains(x)))
        );
    }

    #[test]
    fn never_invents_a_route_or_accepts_another_nodes_route() {
        for target in [
            "",
            "memory:node:7",
            "memory:node:6?x=1",
            "https://example.test",
            "files",
        ] {
            let node = dsl::GraphNode {
                id: "6".into(),
                target: target.into(),
                ..Default::default()
            };
            assert_eq!(node_target(&node), None, "{target}");
        }
        let empty: dsl::Graph = serde_json::from_str(r#"{"nodes":null,"edges":null}"#).unwrap();
        assert!(diagram(&empty).nodes.is_empty());
    }

    #[test]
    fn graph_eyes_uses_the_server_selection_and_value_key_on_the_node_screen() {
        let payload = |selected: &str, dim: bool| {
            serde_json::from_value::<dsl::Document>(serde_json::json!({
                "screen": "memory:node:6",
                "headerSelects": [{
                    "name": "value", "value": selected, "options": ["вы", "Облако · тест"],
                    "action": {"action": "set_graph_eyes"}
                }],
                "components": [{"type": "graph", "graph": {
                    "nodes": [{"id": "6", "selected": true, "dim": dim, "target": "memory:node:6"}],
                    "edges": null
                }}]
            }))
            .unwrap()
        };
        let before = payload("вы", false);
        let select = eyes_select(&before).unwrap();
        assert_eq!(select.label, "Глазами");
        assert_eq!(select.value, "вы");
        assert_eq!(select.options, ["вы", "Облако · тест"]);
        let (action, params) = select.choice(&select.options[1]);
        assert_eq!(action.action, "set_graph_eyes");
        assert!(action.target.is_empty());
        assert_eq!(params.len(), 1);
        assert_eq!(params["value"], "Облако · тест");

        let after = payload("Облако · тест", true);
        assert_eq!(before.screen, after.screen);
        assert_eq!(eyes_select(&after).unwrap().value, "Облако · тест");
        let graph = after.components[0].graph.as_ref().unwrap();
        let drawn = diagram(graph);
        assert!(drawn.nodes[0].node.dim);
        assert_eq!(node_target(drawn.nodes[0].node), Some("memory:node:6"));
    }

    #[test]
    fn graph_eyes_is_only_available_where_the_server_offers_it() {
        let mut doc: dsl::Document = serde_json::from_str(
            r#"{"screen":"memory:graph","headerSelects":[
                {"name":"value","action":{"action":"set_chat_model"}},
                {"name":"provider","action":{"action":"set_graph_eyes"}}
            ]}"#,
        )
        .unwrap();
        assert!(eyes_select(&doc).is_none());
        doc.header_selects[1].name = "value".into();
        assert!(eyes_select(&doc).is_some());
        doc.screen = "memory:sessions".into();
        assert!(eyes_select(&doc).is_none());
        let empty: dsl::Document =
            serde_json::from_str(r#"{"screen":"memory:graph","headerSelects":null}"#).unwrap();
        assert!(eyes_select(&empty).is_none());
    }
}
