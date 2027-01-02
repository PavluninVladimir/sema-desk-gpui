use crate::gpui::RenderImage;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageDecoder as _, ImageFormat, ImageReader, Limits};
use markdown::mdast::Node;
use std::{collections::HashMap, io::Cursor, ops::Range, sync::Arc};

const JPEG: &str = "data:image/jpeg;base64,";
const PNG: &str = "data:image/png;base64,";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENCODED: usize = MAX_BYTES.div_ceil(3) * 4;
const MAX_DIMENSION: u32 = 8192;
const MAX_IMAGE_PIXELS: u64 = 12_000_000;
const MAX_PAGE_PIXELS: u64 = 24_000_000;
const MAX_IMAGES: usize = 8;

pub(super) struct Candidate {
    pub(super) range: Range<usize>,
    pub(super) alt: String,
    url: String,
    line: usize,
}

fn image_format(url: &str) -> Option<(ImageFormat, &str)> {
    if let Some(payload) = url.strip_prefix(JPEG) {
        Some((ImageFormat::Jpeg, payload))
    } else {
        url.strip_prefix(PNG)
            .map(|payload| (ImageFormat::Png, payload))
    }
}

pub(super) fn standalone_images(raw: &str) -> Vec<Candidate> {
    if !raw.contains(JPEG) && !raw.contains(PNG) {
        return Vec::new();
    }
    let Ok(Node::Root(root)) = markdown::to_mdast(raw, &markdown::ParseOptions::gfm()) else {
        return Vec::new();
    };
    root.children
        .into_iter()
        .filter_map(|node| match node {
            Node::Paragraph(paragraph) => Some(paragraph.children),
            _ => None,
        })
        .flatten()
        .filter_map(|node| {
            let Node::Image(image) = node else {
                return None;
            };
            let position = image.position?;
            let (_, payload) = image_format(&image.url)?;
            if image.title.is_some()
                || position.start.line != position.end.line
                || payload.is_empty()
                || payload.len() > MAX_ENCODED
            {
                return None;
            }
            let start = raw[..position.start.offset]
                .rfind('\n')
                .map_or(0, |i| i + 1);
            let end = raw[position.end.offset..]
                .find('\n')
                .map_or(raw.len(), |i| position.end.offset + i);
            if !raw[start..position.start.offset].trim().is_empty()
                || !raw[position.end.offset..end].trim().is_empty()
            {
                return None;
            }
            Some(Candidate {
                range: start..(end + usize::from(end < raw.len())),
                alt: image.alt.chars().take(240).collect(),
                url: image.url,
                line: position.start.line - 1,
            })
        })
        .collect()
}

pub(super) fn editor_images(body: &str, origin: usize) -> impl Iterator<Item = (usize, Candidate)> {
    let source = &body[origin..];
    let first = body[..origin].lines().count();
    standalone_images(source)
        .into_iter()
        .filter_map(move |image| {
            // A fold retains its first row. Use the separator so it displays
            // the preview in the same position as the hidden image Markdown.
            let preceding = source[..image.range.start].strip_suffix('\n')?;
            let separator = preceding.rsplit('\n').next()?;
            separator
                .trim()
                .is_empty()
                .then_some((first + image.line - 1, image))
        })
}

#[derive(Clone)]
pub(super) struct Embedded {
    pub(super) image: Arc<RenderImage>,
    pub(super) width: u32,
    pub(super) height: u32,
}

fn decode(url: &str, pixel_budget: u64) -> Option<Embedded> {
    let (format, payload) = image_format(url)?;
    if payload.is_empty() || payload.len() > MAX_ENCODED {
        return None;
    }
    let bytes = STANDARD.decode(payload).ok()?;
    if bytes.len() > MAX_BYTES || image::guess_format(&bytes).ok()? != format {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > pixel_budget.min(MAX_IMAGE_PIXELS) {
        return None;
    }
    let mut rgba = image::DynamicImage::from_decoder(decoder)
        .ok()?
        .into_rgba8();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Embedded {
        image: Arc::new(RenderImage::new([image::Frame::new(rgba)])),
        width,
        height,
    })
}

#[derive(Default)]
pub(super) struct Cache {
    page: String,
    version: i64,
    pixels: u64,
    images: HashMap<String, Option<Embedded>>,
}

impl Cache {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
    pub(super) fn get(&mut self, page: &str, version: i64, image: &Candidate) -> Option<Embedded> {
        if self.page != page || self.version != version {
            *self = Self {
                page: page.into(),
                version,
                ..Self::default()
            };
        }
        if let Some(cached) = self.images.get(&image.url) {
            return cached.clone();
        }
        if self.images.len() >= MAX_IMAGES {
            return None;
        }
        let decoded = decode(&image.url, MAX_PAGE_PIXELS - self.pixels);
        if let Some(decoded) = &decoded {
            self.pixels += u64::from(decoded.width) * u64::from(decoded.height);
        }
        self.images.insert(image.url.clone(), decoded.clone());
        decoded
    }
}

use super::{EditorState, c, pal, px, text, v_flex};
use gpui_kit::component::input::{Spacer, SpacerProvider};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, MouseButton, ObjectFit, WeakEntity, div, img};
use std::{cell::RefCell, rc::Rc};

const PREVIEW_ROWS: usize = 6;
const PREVIEW_WIDTH: f32 = 268.;
const PREVIEW_HEIGHT: f32 = 198.;

#[derive(Default)]
struct EditorImages {
    body: String,
    rows: HashMap<usize, Candidate>,
    cache: Cache,
}

pub(super) struct EditorPreviews {
    editor: WeakEntity<EditorState>,
    snapshot: RefCell<EditorImages>,
}

impl EditorPreviews {
    pub(super) fn new(editor: &Entity<EditorState>) -> Rc<Self> {
        Rc::new(Self {
            editor: editor.downgrade(),
            snapshot: RefCell::default(),
        })
    }

    pub(super) fn has_row(&self, row: usize) -> bool {
        self.snapshot.borrow().rows.contains_key(&row)
    }

    pub(super) fn render(&self, row: usize) -> AnyElement {
        let mut snapshot = self.snapshot.borrow_mut();
        let EditorImages { rows, cache, .. } = &mut *snapshot;
        let Some(candidate) = rows.get(&row) else {
            return div().into_any_element();
        };
        let decoded = cache.get("", 0, candidate);
        let caption = if candidate.alt.trim().is_empty() {
            "Встроенное изображение"
        } else {
            &candidate.alt
        };
        let card = v_flex()
            .absolute()
            .top_0()
            .left_0()
            .w(px(PREVIEW_WIDTH))
            .h(px(PREVIEW_HEIGHT))
            .p(px(8.))
            .gap(px(5.))
            .overflow_hidden()
            .rounded(px(7.))
            .bg(c(pal::SURFACE))
            .border_1()
            .border_color(c(pal::BORDER))
            // The generic fold placeholder unfolds on click. An image is
            // displayed here, and its source is available in Markdown mode.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(text(caption, 12., pal::TEXT).truncate().flex_none())
            .map(|card| {
                if let Some(decoded) = decoded {
                    card.child(
                        img(decoded.image)
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .object_fit(ObjectFit::Contain),
                    )
                } else {
                    card.child(text("Не удалось показать изображение", 12., pal::MUTED))
                }
            });
        // GPUI places the placeholder on one row. The spacer below that row
        // reserves the additional room for the absolutely positioned card.
        div()
            .relative()
            .w(px(PREVIEW_WIDTH))
            .h(px(30.))
            .child(card)
            .into_any_element()
    }
}

impl SpacerProvider for EditorPreviews {
    fn spacers(&self, lines: Range<usize>, cx: &App) -> Vec<Spacer> {
        let Some(editor) = self.editor.upgrade() else {
            return Vec::new();
        };
        let editor = editor.read(cx);
        let body = editor.value();
        let mut snapshot = self.snapshot.borrow_mut();
        if snapshot.body.as_str() != &*body {
            let origin = super::properties::end(&body);
            snapshot.rows = editor_images(&body, origin).collect();
            snapshot.body = body.to_string();
        }
        let map = editor.display_map();
        snapshot
            .rows
            .keys()
            .filter(|&&row| lines.contains(&row) && map.is_folded_at(row))
            .map(|&row| Spacer::below(row, PREVIEW_ROWS))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{JPEG, PNG, decode, editor_images, standalone_images};
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use image::{DynamicImage, ImageFormat, RgbaImage};
    use std::io::Cursor;

    fn data(format: ImageFormat) -> String {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::new(4, 3))
            .write_to(&mut bytes, format)
            .unwrap();
        STANDARD.encode(bytes.into_inner())
    }

    #[test]
    fn only_own_lines_outside_other_markdown_constructs_are_candidates() {
        let body = format!(
            "Текст\n\n![Фото]({PNG}AA==)\r\n\n![Фото]({JPEG}BB==) рядом\n\n```md\n![В коде]({JPEG}CC==)\n```\n\n> ![В цитате]({PNG}DD==)\n\n![Сеть](https://example.test/x.png)\n![Файл](file:///a.png)\n![SVG](data:image/svg+xml;base64,AA==)\n"
        );
        let images = standalone_images(&body);
        assert_eq!(
            editor_images(&body, 0)
                .map(|(row, _)| row)
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert_eq!(
            &body[images[0].range.clone()],
            format!("![Фото]({PNG}AA==)\r\n")
        );
        assert_eq!(images[0].alt, "Фото");
    }

    #[test]
    fn decodes_large_embedded_screenshot() {
        let mut pixels = RgbaImage::new(540, 440);
        let mut value = 0x1357_9bdf_u32;
        for pixel in pixels.pixels_mut() {
            value ^= value << 13;
            value ^= value >> 17;
            value ^= value << 5;
            let [r, g, b, _] = value.to_le_bytes();
            *pixel = image::Rgba([r, g, b, 255]);
        }
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        assert!(bytes.get_ref().len() >= 500 * 1024);
        let url = format!("{PNG}{}", STANDARD.encode(bytes.into_inner()));
        let body = format!("# Статья\n\n![Снимок]({url})\n\nТекст.");
        assert_eq!(standalone_images(&body).len(), 1);
        let image = decode(&url, 540 * 440).unwrap();
        assert_eq!((image.width, image.height), (540, 440));
    }

    #[test]
    fn decodes_only_valid_matching_raster_data_within_pixel_budget() {
        for (prefix, format) in [(JPEG, ImageFormat::Jpeg), (PNG, ImageFormat::Png)] {
            let url = format!("{prefix}{}", data(format));
            let image = decode(&url, 12).unwrap();
            assert_eq!((image.width, image.height), (4, 3));
            assert!(decode(&url, 11).is_none());
        }
        assert!(decode(&format!("{JPEG}{}", data(ImageFormat::Png)), 12).is_none());
        assert!(decode(&format!("{PNG}???="), 12).is_none());
        assert!(decode(&format!("{PNG}iVBORw0KGgo="), 12).is_none());
        assert!(decode(&format!("{PNG}{}", "A".repeat(super::MAX_ENCODED + 1)), 12).is_none());
    }
}
