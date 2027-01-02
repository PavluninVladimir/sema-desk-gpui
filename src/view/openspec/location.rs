use super::*;
use std::path::Path;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Location {
    pub(super) repository: String,
    pub(super) folder: String,
}

impl From<&Source> for Location {
    fn from(source: &Source) -> Self {
        Self {
            repository: source.label.clone(),
            folder: source.repo.clone(),
        }
    }
}

impl Location {
    fn folder_name(&self) -> &str {
        Path::new(&self.folder)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&self.folder)
    }
}

impl Row {
    pub(super) fn location_tooltip(&self) -> String {
        let mut lines = vec![format!("Проект · {}", self.source.name)];
        lines.extend(self.locations.iter().map(|location| {
            format!(
                "Репозиторий · {} · Папка · {}",
                location.repository, location.folder
            )
        }));
        lines.join("\n")
    }

    pub(super) fn location_preview(&self) -> Vec<Div> {
        let primary = Location::from(&self.source);
        let suffix = match self.locations.len().saturating_sub(1) {
            0 => String::new(),
            n => format!(" · ещё {n}"),
        };
        [
            format!("Проект · {}", self.source.name),
            format!("Репозиторий · {}{suffix}", primary.repository),
            format!("Папка · {}{suffix}", primary.folder_name()),
        ]
        .into_iter()
        .map(|line| text(&line, 12., pal::MUTED).w_full().min_w_0().truncate())
        .collect()
    }
}

impl Desk {
    pub(super) fn openspec_location(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        v_flex()
            .min_w_0()
            .gap(px(7.))
            .child(review::paragraph(&format!("Проект · {}", row.source.name)))
            .children(row.locations.iter().enumerate().map(|(i, location)| {
                let folder = location.folder.clone();
                let label = format!("Папка · {folder}");
                v_flex()
                    .min_w_0()
                    .rounded(px(7.))
                    .bg(c(pal::BG))
                    .p(px(8.))
                    .gap(px(4.))
                    .child(
                        review::heading(&format!("Репозиторий · {}", location.repository))
                            .whitespace_normal(),
                    )
                    .child(review::paragraph(&label))
                    .child(
                        h_flex().child(
                            Button::new(eid(format!("openspec-copy-path-{i}")))
                                .small()
                                .ghost()
                                .label("Скопировать путь")
                                .tooltip(s(&label))
                                .accessibility_label(s(&format!(
                                    "Скопировать путь · {}",
                                    location.repository
                                )))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        folder.clone(),
                                    ));
                                })),
                        ),
                    )
            }))
    }
}
