use super::*;

fn continuation(line: &str) -> Option<(usize, String)> {
    let indent = &line[..line.len() - line.trim_start().len()];
    let rest = line.trim_start();
    let (prefix, tail) = rest.split_once(' ')?;
    let mut next = match prefix {
        "-" | "*" | "+" | ">" => format!("{prefix} "),
        _ => format!(
            "{}. ",
            prefix
                .strip_suffix('.')?
                .parse::<u64>()
                .ok()?
                .checked_add(1)?
        ),
    };
    let content = if matches!(tail.get(..4), Some("[ ] " | "[x] " | "[X] ")) {
        next.push_str("[ ] ");
        &tail[4..]
    } else {
        tail
    };
    if content.trim().is_empty() {
        Some((line.len(), String::new()))
    } else {
        Some((0, format!("\n{indent}{next}")))
    }
}
impl Desk {
    pub(super) fn toggle_wiki_read(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &self.wiki.editor {
            self.wiki.snippet = None;
            self.wiki.reading = !self.wiki.reading;
            if !self.wiki.reading {
                e.body.update(cx, |b, cx| b.focus(win, cx))
            }
            cx.notify()
        }
    }
    pub(super) fn wiki_key(&mut self, ev: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if self.wiki.diagram_edit.is_some() {
            return;
        }
        if self
            .wiki
            .editor
            .as_ref()
            .is_some_and(|e| e.recovery.is_some())
        {
            return;
        }
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        if self.wiki.snippet.is_some() {
            if key == "escape" || (key == "enter" && (mods.platform || mods.control)) {
                self.wiki.snippet = None;
                cx.notify();
                win.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if matches!(key, "up" | "down" | "enter" | "escape")
            && !mods.platform
            && !mods.control
            && !mods.shift
            && let Some(e) = &self.wiki.editor
            && e.body.read(cx).focus_handle(cx).is_focused(win)
            && let Some((range, names)) = self.suggestions(cx)
        {
            let i = self.wiki.choice % names.len();
            match key {
                "up" => self.wiki.choice = (i + names.len() - 1) % names.len(),
                "down" => self.wiki.choice = (i + 1) % names.len(),
                "escape" => {
                    self.wiki.dismissed = Some((e.body.read(cx).selected_range().end, e.serial))
                }
                _ => self.insert_completion(range, names[i].clone(), win, cx),
            }
            win.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "escape" && self.wiki.extras {
            self.wiki.extras = false;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if (mods.platform || mods.control)
            && !mods.shift
            && !mods.alt
            && key == "e"
            && self.wiki.editor.is_none()
            && let Some(page) = self.doc.as_ref().and_then(|d| d.wiki.as_ref())
        {
            self.navigate(format!("{ROOT}:edit:{}", page.current.id), cx);
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.wiki.focus_mode {
            self.wiki.focus_mode = false;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let Some(e) = &self.wiki.editor else { return };
        let cmd = mods.platform || mods.control;
        if cmd && key == "j" {
            self.toggle_wiki_advice(cx);
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        if cmd && key == "e" {
            self.toggle_wiki_read(win, cx);
            cx.stop_propagation();
            return;
        }
        let b = e.body.read(cx);
        if self.wiki.reading || !b.focus_handle(cx).is_focused(win) {
            return;
        }
        let selected = b.selected_range();
        let body = b.value();
        let (range, insert, selection) = if cmd && matches!(key, "b" | "i" | "k") {
            let (left, right) = match key {
                "b" => ("**", "**"),
                "i" => ("*", "*"),
                _ => ("[[", "]]"),
            };
            let start = selected.start + left.len();
            (
                selected.clone(),
                format!("{left}{}{right}", &body[selected.clone()]),
                start..start + selected.len(),
            )
        } else if key == "enter" && !cmd && !mods.shift && !mods.alt && selected.is_empty() {
            let pos = selected.start;
            if pos < properties::end(&body) {
                return;
            }
            let prev = &body[..pos];
            if prev
                .lines()
                .filter(|l| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~"))
                .count()
                % 2
                == 1
            {
                return;
            }
            let line = prev.rsplit('\n').next().unwrap_or("");
            let Some((remove, insert)) = continuation(line) else {
                return;
            };
            let end = pos - remove + insert.len();
            (pos - remove..pos, insert, end..end)
        } else if cmd && key == "enter" {
            let base = body[..selected.start].rfind('\n').map_or(0, |n| n + 1);
            let Some(done) = check(&body[base..]) else {
                return;
            };
            (
                base + 3..base + 4,
                if done { " ".into() } else { "x".into() },
                selected,
            )
        } else {
            return;
        };
        e.body.update(cx, |b, cx| {
            b.set_selections(vec![(range, false)], cx);
            b.replace(insert, win, cx);
            b.set_selections(vec![(selection, false)], cx)
        });
        self.wiki_changed(cx);
        cx.stop_propagation();
        win.prevent_default()
    }
}
#[cfg(test)]
mod tests {
    use super::continuation;
    #[test]
    fn lists() {
        assert_eq!(continuation("  2. Задача"), Some((0, "\n  3. ".into())));
        assert_eq!(continuation("- [x] Готово"), Some((0, "\n- [ ] ".into())));
        assert_eq!(continuation("- [ ] "), Some((6, String::new())));
        assert_eq!(continuation("2026 год"), None);
    }
}

fn candidates(
    text: &str,
    pos: usize,
    w: &WikiWorkspace,
    project: &str,
) -> Option<(std::ops::Range<usize>, Vec<String>)> {
    let prefix = text.get(..pos)?;
    if pos < properties::end(text)
        || prefix
            .lines()
            .filter(|l| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~"))
            .count()
            % 2
            == 1
    {
        return None;
    }
    let line = prefix.rsplit('\n').next()?;
    if line.matches('`').count() % 2 == 1 {
        return None;
    }
    let (link, needle) = if let Some((_, q)) = line.rsplit_once("[[")
        && !q.contains([']', '[', '|'])
    {
        (true, q)
    } else if let Some((prev, q)) = line.rsplit_once('#')
        && (prev.is_empty() || prev.ends_with(char::is_whitespace))
        && !q.contains(char::is_whitespace)
    {
        (false, q)
    } else {
        return None;
    };
    let query = needle.to_lowercase();
    let mut names = vec![];
    for p in w.pages.iter().filter(|p| p.project == project) {
        if link {
            names.push(p.title.clone())
        }
        if let Some(values) = p.properties.get(if link { "aliases" } else { "tags" }) {
            names.extend(values.iter().cloned())
        }
    }
    names.retain(|n| !n.is_empty() && n.to_lowercase().contains(&query));
    if !link {
        let mut seen = std::collections::HashSet::new();
        names.retain(|name| seen.insert(name.to_lowercase()));
    }
    names.sort();
    names.dedup();
    names.truncate(6);
    if names.is_empty() {
        return None;
    }
    let mut end = pos;
    if link {
        if text[pos..].starts_with("]]") {
            end += 2
        }
        for name in &mut names {
            name.push_str("]]")
        }
    }
    Some((pos - needle.len()..end, names))
}
impl Desk {
    fn suggestions(&self, cx: &App) -> Option<(std::ops::Range<usize>, Vec<String>)> {
        let e = self.wiki.editor.as_ref()?;
        let b = e.body.read(cx);
        if self.wiki.reading || !b.selected_range().is_empty() {
            return None;
        }
        let pos = b.selected_range().end;
        if self.wiki.dismissed == Some((pos, e.serial)) {
            return None;
        }
        candidates(
            &b.value(),
            pos,
            self.doc.as_ref()?.wiki.as_ref()?,
            &e.page.project,
        )
    }
    fn insert_completion(
        &mut self,
        range: std::ops::Range<usize>,
        name: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &self.wiki.editor {
            e.body.update(cx, |b, cx| {
                b.set_selections(vec![(range, false)], cx);
                b.replace(name, win, cx);
                b.focus(win, cx)
            });
            self.wiki.choice = 0;
            self.wiki_changed(cx);
        }
    }
    pub(super) fn completion_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (range, names) = self.suggestions(cx)?;
        let mut bar = h_flex().flex_wrap().gap(px(4.));
        for (i, n) in names.iter().enumerate() {
            let r = range.clone();
            let name = n.clone();
            let label = format!(
                "{}{}",
                if i == self.wiki.choice % names.len() {
                    "› "
                } else {
                    ""
                },
                n.trim_end_matches("]]")
            );
            bar = bar.child(
                Button::new(eid(format!("suggest-{i}")))
                    .small()
                    .ghost()
                    .label(label)
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.insert_completion(r.clone(), name.clone(), win, cx)
                    })),
            )
        }
        Some(bar.into_any_element())
    }
}
