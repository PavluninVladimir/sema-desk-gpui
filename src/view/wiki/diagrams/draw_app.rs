//! Чтение XML и сжатых листов прежнего формата draw.io.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::io::Read;

const FILE_LIMIT: usize = 128 * 1024;
const EXPANDED_LIMIT: usize = 1024 * 1024;
const INVALID: &str = "Не удалось прочитать исходный XML схемы.";
const TOO_BIG: &str = "Файл схемы превышает 128 КиБ.";

fn parse(xml: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 25_000,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID.to_owned())
}

fn inflate(payload: &str, budget: usize) -> Result<String, String> {
    let bytes = STANDARD.decode(payload.trim()).map_err(|_| INVALID)?;
    let mut data = Vec::new();
    flate2::read::DeflateDecoder::new(bytes.as_slice())
        .take(budget as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() > budget {
        return Err("Схема прежнего формата слишком велика после распаковки.".into());
    }
    // draw.io applies encodeURIComponent before raw DEFLATE. '+' is literal.
    let mut decoded = Vec::with_capacity(data.len());
    let mut bytes = data.into_iter();
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let mut hex = || (bytes.next()? as char).to_digit(16).map(|d| d as u8);
            hex().ok_or(INVALID)? * 16 + hex().ok_or(INVALID)?
        } else {
            b
        });
    }
    String::from_utf8(decoded).map_err(|_| INVALID.into())
}

fn model(node: roxmltree::Node<'_, '_>) -> bool {
    node.has_tag_name("mxGraphModel") && node.children().any(|n| n.has_tag_name("root"))
}

// Preserve every page in the saved source. A preview must not merge unrelated
// pages: draw.io reuses cell IDs across them.
pub(super) fn expanded(raw: &str) -> Result<String, String> {
    if raw.len() > FILE_LIMIT {
        return Err(TOO_BIG.into());
    }
    let doc = parse(raw)?;
    let root = doc.root_element();
    if model(root) {
        return Ok(raw.to_owned());
    }
    if !root.has_tag_name("mxfile") {
        return Err(INVALID.into());
    }
    let mut first = None;
    let mut budget = EXPANDED_LIMIT;
    for page in root.children().filter(|n| n.has_tag_name("diagram")) {
        if first.is_some() {
            return Err("Встроенный просмотр XML поддерживает один лист.".into());
        }
        let xml = if let Some(child) = page.first_element_child() {
            if !model(child) || child.next_sibling_element().is_some() {
                return Err(INVALID.into());
            }
            raw[child.range()].to_owned()
        } else {
            let xml = inflate(page.text().ok_or(INVALID)?, budget)?;
            if !model(parse(&xml)?.root_element()) {
                return Err(INVALID.into());
            }
            budget -= xml.len();
            xml
        };
        first.get_or_insert(xml);
    }
    first.ok_or_else(|| INVALID.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn packed(data: &str) -> String {
        let mut zip = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        zip.write_all(data.as_bytes()).unwrap();
        format!(
            "<mxfile><diagram>{}</diagram></mxfile>",
            STANDARD.encode(zip.finish().unwrap())
        )
    }

    #[test]
    fn preview_recovers_unicode_and_literal_percent_and_plus() {
        let xml = r#"<mxGraphModel><root label="Я+%"/></mxGraphModel>"#;
        assert_eq!(expanded(xml).unwrap(), xml);
        assert_eq!(
            expanded(&format!("<mxfile><diagram>{xml}</diagram></mxfile>")).unwrap(),
            xml
        );
        assert_eq!(
            expanded(&packed(
                "%3CmxGraphModel%3E%3Croot%20label%3D%22%D0%AF+%25%22%2F%3E%3C%2FmxGraphModel%3E"
            ))
            .unwrap(),
            xml
        );
        assert!(expanded(&packed("%GG")).is_err());
        assert!(expanded(&packed(&"a".repeat(EXPANDED_LIMIT + 1))).is_err());
        assert!(expanded("<mxfile><diagram>not-a-page</diagram></mxfile>").is_err());
    }
}
