use super::{draw_app, draw_view, native};
use draw_view::{DrawView, Geometry, Rect, Shape};
use std::collections::HashSet;

const UNSUPPORTED: &str =
    "Этот исходник пока можно просматривать. Преобразование потеряло бы объекты или геометрию.";

pub(super) fn convert(raw: &str) -> Result<String, String> {
    let source = draw_app::expanded(raw)?;
    let document = roxmltree::Document::parse(&source).map_err(|_| UNSUPPORTED)?;
    let view = DrawView::parse(raw).ok_or(UNSUPPORTED)?;
    let id = if let Some(id) = &view.page_id {
        id.clone()
    } else {
        let nonce = getrandom::u64().map_err(|_| "Не удалось создать идентификатор схемы.")?;
        format!("legacy-{nonce:016x}")
    };
    let ids = view
        .objects
        .iter()
        .map(|object| object.id.as_str())
        .collect::<HashSet<_>>();

    // Сравниваем с исходником, так как просмотр может пропускать геометрию, которую
    // не умеет отображать. Преобразователь должен в этом случае сохранить оригинал.
    for element in document.descendants().filter(roxmltree::Node::is_element) {
        let supported = match element.tag_name().name() {
            "mxGraphModel" | "root" => true,
            "object" | "UserObject" => element.attribute("link").is_none(),
            "mxCell" => element.attributes().all(|attr| {
                matches!(
                    attr.name(),
                    "id" | "value" | "parent" | "vertex" | "edge" | "style" | "source" | "target"
                )
            }),
            "mxGeometry" => element.attributes().all(|attr| {
                matches!(
                    attr.name(),
                    "as" | "x" | "y" | "width" | "height" | "relative"
                )
            }),
            "Array" => element.attribute("as") == Some("points"),
            "mxPoint" => element
                .attribute("as")
                .is_none_or(|role| matches!(role, "sourcePoint" | "targetPoint")),
            _ => false,
        };
        if !supported {
            return Err(UNSUPPORTED.into());
        }
    }
    for cell in document.descendants().filter(|n| n.has_tag_name("mxCell")) {
        let object_id = draw_view::cell_id(cell).ok_or(UNSUPPORTED)?;
        if !ids.contains(object_id)
            && !(matches!(object_id, "0" | "1")
                && cell.attribute("vertex") != Some("1")
                && cell.attribute("edge") != Some("1")
                && draw_view::geometry_of(cell).is_none())
        {
            return Err(UNSUPPORTED.into());
        }
        let style = cell.attribute("style").unwrap_or("");
        if let Some(shape) = style
            .split(';')
            .find_map(|part| part.strip_prefix("shape="))
            && !matches!(
                shape,
                "" | "rectangle"
                    | "ellipse"
                    | "rhombus"
                    | "text"
                    | "umlFrame"
                    | "umlLifeline"
                    | "line"
            )
        {
            return Err(UNSUPPORTED.into());
        }
        if style.split(';').next().is_some_and(|part| {
            !part.is_empty()
                && !part.contains('=')
                && !matches!(part, "ellipse" | "rhombus" | "text" | "line" | "rectangle")
        }) {
            return Err(UNSUPPORTED.into());
        }
    }

    let mut blocks = Vec::new();
    let mut links = Vec::new();
    for (order, object) in view.objects.iter().enumerate() {
        let parent = object.parent.as_deref().filter(|p| ids.contains(*p));
        match &object.geometry {
            Geometry::Vertex(rect, shape, header, mirror) => {
                let shape = match shape {
                    Shape::Box => "rectangle",
                    Shape::Oval => "oval",
                    Shape::Diamond => "diamond",
                    Shape::Text => "text",
                    Shape::Frame => "frame",
                    Shape::Lifeline => "lifeline",
                    Shape::Line => "line",
                };
                blocks.push(serde_json::json!({
                    "id": object.id, "text": object.label,
                    "x": rect.origin.0, "y": rect.origin.1, "width": rect.w, "height": rect.h,
                    "shape": shape, "header": (*header != 48.).then_some(*header), "mirror": mirror, "dashed": object.dashed,
                    "moveable": object.moveable, "parent": parent, "order": order,
                }));
            }
            Geometry::Edge(route, arrow) => {
                let points = route.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>();
                links.push(serde_json::json!({
                    "id": object.id, "text": object.label,
                    "from": object.source.as_deref(), "to": object.target.as_deref(),
                    "points": points, "arrow": arrow, "dashed": object.dashed,
                    "parent": parent, "order": order,
                }));
            }
        }
    }
    let result = serde_json::to_string(&serde_json::json!({
        "version": 1, "id": id, "blocks": blocks, "links": links,
    }))
    .map_err(|_| UNSUPPORTED)?;
    let result = native::read(&result)?.encode()?;
    let restored = DrawView::parse(&result).ok_or(UNSUPPORTED)?;
    if !equivalent(&view, &restored, &ids) {
        return Err(UNSUPPORTED.into());
    }
    Ok(result)
}

fn equivalent(original: &DrawView, updated: &DrawView, ids: &HashSet<&str>) -> bool {
    original
        .page_id
        .as_ref()
        .is_none_or(|id| updated.page_id.as_ref() == Some(id))
        && original.objects.len() == updated.objects.len()
        && original.objects.iter().zip(&updated.objects).all(|(a, b)| {
            a.id == b.id
                && a.label == b.label
                && a.dashed == b.dashed
                && a.moveable == b.moveable
                && a.parent.as_deref().filter(|p| ids.contains(*p)) == b.parent.as_deref()
                && a.source == b.source
                && a.target == b.target
                && same_geometry(&a.geometry, &b.geometry)
        })
}

fn same_geometry(a: &Geometry, b: &Geometry) -> bool {
    match (a, b) {
        (
            Geometry::Vertex(a, shape_a, header_a, mirror_a),
            Geometry::Vertex(b, shape_b, header_b, mirror_b),
        ) => {
            let rect = |r: &Rect| (r.origin.0, r.origin.1, r.w, r.h);
            rect(a) == rect(b) && shape_a == shape_b && header_a == header_b && mirror_a == mirror_b
        }
        (Geometry::Edge(a, arrow_a), Geometry::Edge(b, arrow_b)) => a == b && arrow_a == arrow_b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{DrawView, Geometry, Shape, convert, draw_view::Point};
    use std::io::Write;

    #[test]
    fn converts_the_real_sema_sequence_with_matching_geometry() {
        let Some(path) = std::env::var_os("SEMA_TEST_DRAWIO") else {
            return;
        };
        let raw = std::fs::read_to_string(path).unwrap();
        let json = convert(&raw).unwrap();
        let view = DrawView::parse(&json).unwrap();
        assert_eq!(view.page_id.as_deref(), Some("7WikpSRjkVp6SKg35EC5"));
        assert_eq!(
            view.objects.len(),
            DrawView::parse(&raw).unwrap().objects.len()
        );
        assert_eq!(
            view.objects
                .iter()
                .filter(|o| matches!(o.geometry, Geometry::Vertex(_, Shape::Lifeline, ..)))
                .count(),
            5
        );
        let object = view.objects.iter().find(|o| o.id == "31").unwrap();
        let Geometry::Edge(route, true) = &object.geometry else {
            panic!("Ожидалась стрелка")
        };
        assert_eq!(route.first(), Some(&Point(75., 111.)));
        assert_eq!(route.last(), Some(&Point(513., 111.)));
        assert!(!json.contains("<mx"));
        if let Some(output) = std::env::var_os("SEMA_TEST_NATIVE_OUT") {
            let output = std::path::Path::new(&output);
            let dir = output.parent().unwrap().canonicalize().unwrap();
            assert!(dir.starts_with("/private/tmp/diagram54"));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(output.file_name().unwrap()))
                .unwrap();
            file.write_all(json.as_bytes()).unwrap();
        }
    }

    #[test]
    fn does_not_convert_unknown_or_discarded_objects() {
        let xml = r#"<mxfile><diagram id="known"><mxGraphModel><root>
            <mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="a" parent="1" vertex="1" style="shape=image">
                <mxGeometry width="150" height="50" as="geometry"/>
            </mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
        assert!(convert(xml).is_err());
    }

    #[test]
    fn assigns_an_identity_to_anonymous_xml_without_renaming_objects() {
        let xml = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="a" parent="1" vertex="1" value="Старый блок">
                <mxGeometry x="10" y="12" width="150" height="50" as="geometry"/>
            </mxCell>
        </root></mxGraphModel>"#;
        let json = convert(xml).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["id"].as_str().unwrap().starts_with("legacy-"));
        assert_eq!(parsed["blocks"][0]["id"], "a");
        assert_eq!(parsed["blocks"][0]["text"], "Старый блок");
        assert_eq!(parsed["blocks"][0]["x"], 10.0);
    }

    #[test]
    fn keeps_an_arrow_defined_only_by_explicit_points() {
        let xml = r#"<mxfile><diagram id="points"><mxGraphModel><root>
            <mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="a" parent="1" edge="1" style="dashed=1;endArrow=none">
                <mxGeometry relative="1" as="geometry">
                    <mxPoint x="10" y="12" as="sourcePoint"/>
                    <mxPoint x="30" y="35" as="targetPoint"/>
                </mxGeometry>
            </mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
        let json = convert(xml).unwrap();
        let data: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(data["links"][0]["id"], "a");
        assert_eq!(
            data["links"][0]["points"],
            serde_json::json!([[10.0, 12.0], [30.0, 35.0]])
        );
        assert_eq!(data["links"][0]["arrow"], false);
        assert!(data["links"][0].get("from").is_none());
    }
}
