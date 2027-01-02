use super::*;

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Usage {
    reads: u64,
    compared: u64,
    full_bytes: u64,
    sent_bytes: u64,
    #[serde(default)]
    cache_hits: u64,
}

impl Usage {
    fn difference(&self) -> String {
        if self.compared == 0 || self.full_bytes == 0 {
            return "Пока нет сравнимых чтений".into();
        }
        let bytes = self.full_bytes.abs_diff(self.sent_bytes);
        let tokens = bytes.div_ceil(3);
        let direction = if self.full_bytes >= self.sent_bytes {
            "меньше"
        } else {
            "больше"
        };
        let percent =
            format!("{:.1}", 100. * bytes as f64 / self.full_bytes as f64).replace('.', ",");
        format!("Объём ответа на {percent}% {direction} · ≈ {tokens} токенов {direction}")
    }
}
impl Desk {
    pub(super) fn usage_toggle(&mut self, cx: &mut Context<Self>) {
        let v = &mut self.code;
        v.show_usage = !v.show_usage;
        cx.notify();
        if !v.show_usage {
            return;
        }
        v.usage = None;
        let root = v.map.root.clone();
        let job = cx.background_executor().spawn(async move {
            let buf = agent(&root, &["-code-stats"])?;
            let result = serde_json::from_slice::<Usage>(&buf)
                .map_err(|_| "Обновите локальный агент".to_owned());
            Ok::<_, String>((root, result))
        });
        cx.spawn(async move |this, cx| {
            let reply = job.await;
            let _ = this.update(cx, |this, cx| {
                let v = &mut this.code;
                match reply {
                    Ok((root, result)) if root == v.map.root => v.usage = Some(result),
                    Err(e) => v.usage = Some(Err(e)),
                    _ => return,
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn usage_panel(&self) -> AnyElement {
        let mut panel = v_flex()
            .flex_none()
            .gap(px(5.))
            .p(px(14.))
            .bg(c(pal::SUBTLE));
        panel=match &self.code.usage{
            None=>panel.child(caption("Получаю статистику агента…")),
            Some(Err(e))=>panel.child(caption(e)),
            Some(Ok(u))=>{
                panel.child(text(&u.difference(),16.,pal::TEXT).font_weight(FontWeight::SEMIBOLD))
                .child(text(&format!("Чтений через MCP  {}   ·   Сравнено  {}   ·   Файлы  {} Б   ·   Ответы  {} Б",u.reads,u.compared,u.full_bytes,u.sent_bytes),13.,pal::TEXT))
                .when(u.cache_hits>0,|p|p.child(caption(&format!("Ответов из кеша агента  {}",u.cache_hits))))
                .child(caption("Оценка для этого репозитория по 3 байта на токен. Каждый ответ сравнивается с чтением файла целиком."))
                .child(caption("Граф работает локально. Число предотвращённых запросов к модели неизвестно."))
            }
        };
        panel.into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Usage;
    #[test]
    fn compares_only_measured_reads() {
        let mut u = Usage::default();
        assert!(u.difference().contains("нет"));
        u.compared = 1;
        u.full_bytes = 300;
        u.sent_bytes = 120;
        assert!(u.difference().contains("60 токенов меньше"));
        u.sent_bytes = 330;
        assert!(u.difference().contains("10 токенов больше"));
    }
}
