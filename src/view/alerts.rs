use super::*;
const KEY: &str = "nativeAlerts";
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn desk_alert_permission() -> std::ffi::c_int;
    fn desk_alert_post();
    fn desk_task_signals(profile: u64, triples: *const i64, count: usize);
}
fn request() -> i32 {
    #[cfg(target_os = "macos")]
    // SAFETY: функция без параметров в alerts.m имеет результат C int.
    // Выполняется вне UI-потока. В Rust нет переданных в блок указателей.
    unsafe {
        desk_alert_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        -2
    }
}
#[derive(Default)]
pub(super) struct Alerts {
    profile_id: u64,
    schedule: Option<Vec<[i64; 3]>>,
    enabled: bool,
    asking: bool,
    last: Option<i64>,
}
impl Alerts {
    pub(super) fn load(dir: &std::path::Path) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        dir.hash(&mut hash);
        Self {
            profile_id: hash.finish(),
            enabled: crate::link::read_flag(dir, KEY)
                .unwrap_or(false),
            ..Self::default()
        }
    }
    fn changed(&mut self, id: i64) -> bool {
        let prev = self.last.replace(self.last.unwrap_or_default().max(id));
        self.enabled && prev.is_some_and(|seen| id > seen)
    }
    fn label(&self, rows: &mut [dsl::Component]) {
        for row in rows {
            for a in &mut row.actions {
                if matches!(a.action.as_str(), "$desk_alerts" | "$push") {
                    row.subtitle = "Уведомления на этом компьютере".into();
                    row.caption = "О новых запросах, пока Сёма запущен.".into();
                    a.label = if self.asking {
                        "Запрашиваем разрешение…"
                    } else if self.enabled {
                        "Выключить"
                    } else {
                        "Включить"
                    }
                    .into();
                    a.style = if self.enabled {
                        String::new()
                    } else {
                        "primary".into()
                    };
                }
            }
            self.label(&mut row.children);
        }
    }
    fn schedule_change(&self, signals: Option<&[[i64; 3]]>) -> Option<Vec<[i64; 3]>> {
        // Отсутствие снимка не отменяет сигналы. Явное отключение должно
        // очистить системную очередь даже во время переподключения.
        let next = if self.enabled { signals? } else { &[] };
        (self.schedule.as_deref() != Some(next)).then(|| next.to_vec())
    }
    fn sync_schedule(&mut self, signals: Option<&[[i64; 3]]>) {
        let Some(next) = self.schedule_change(signals) else {
            return;
        };
        #[cfg(target_os = "macos")]
        // SAFETY: каждая запись содержит три i64 подряд. Функция собирает
        // собственные объекты до возврата и не сохраняет указатель.
        unsafe { desk_task_signals(self.profile_id, next.as_ptr().cast(), next.len()) }
        self.schedule = Some(next);
    }
    pub(super) fn reset_profile(&mut self) {
        self.last = None;
        self.sync_schedule(Some(&[]));
    }

    pub(super) fn update(&mut self, doc: &mut dsl::Document, visible: bool) {
        self.sync_schedule(doc.desk_signals.as_deref());
        self.label(&mut doc.components);
        if self.changed(doc.desk_alert) && visible {
            #[cfg(target_os = "macos")]
            // SAFETY: нет аргументов или передаваемых ссылок, Objective-C сам
            // удерживает запрос. Метод асинхронно ставит одно оповещение в очередь.
            unsafe {
                desk_alert_post()
            }
        }
    }
}
impl Desk {
    pub(super) fn change_alerts(&mut self, cx: &mut Context<Self>) {
        if self.alerts.asking {
            return;
        }
        if self.alerts.enabled {
            self.save_alerts(false, cx);
            return;
        }
        self.alerts.asking = true;
        if let Some(doc) = self.doc.as_mut().map(Arc::make_mut) {
            self.alerts.label(&mut doc.components);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_executor().spawn(async { request() }).await;
            let _ = this.update(cx, |this, cx| {
                this.alerts.asking = false;
                if answer == 1 {
                    this.save_alerts(true, cx);
                    return;
                }
                if let Some(doc) = this.doc.as_mut().map(Arc::make_mut) {
                    this.alerts.label(&mut doc.components);
                }
                this.info=Some(match answer{
     0=>"Разрешите уведомления для Сёмы в системных настройках macOS, затем нажмите «Включить».",
     -2=>"Системные уведомления доступны в установленном приложении для macOS.",
     _=>"Не удалось получить разрешение на уведомления. Попробуйте ещё раз."
    }.into());
                #[cfg(target_os = "macos")]
                if answer == 0 && this.visible.get() {
                    open_path(
                        "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn save_alerts(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match crate::link::save_value(&self.profile.data, KEY, enabled.into())
        {
            Ok(()) => {
                self.alerts.enabled = enabled;
                self.alerts.sync_schedule(
                    self.doc.as_ref().and_then(|doc| doc.desk_signals.as_deref()),
                );
                if let Some(doc) = self.doc.as_mut().map(Arc::make_mut) {
                    self.alerts.label(&mut doc.components);
                }
                self.info = Some(
                    if enabled {
                        "Уведомления включены."
                    } else {
                        "Уведомления выключены."
                    }
                    .into(),
                );
            }
            Err(e) => self.error = Some(format!("Не удалось сохранить настройку уведомлений. {e}")),
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::Alerts;
    #[test]
    fn disabling_clears_pending_requests_even_without_a_document() {
        let list = [[7, 1800000000, 1]];
        let mut alerts = Alerts {
            enabled: true,
            schedule: Some(list.to_vec()),
            ..Default::default()
        };
        assert_eq!(alerts.schedule_change(None), None);
        assert_eq!(alerts.schedule_change(Some(&list)), None);
        assert_eq!(alerts.schedule_change(Some(&[])), Some(vec![]));
        alerts.enabled = false;
        assert_eq!(alerts.schedule_change(None), Some(vec![]));
        alerts.schedule = Some(vec![]);
        assert_eq!(alerts.schedule_change(Some(&list)), None);
        alerts.enabled = true;
        assert_eq!(alerts.schedule_change(Some(&list)), Some(list.to_vec()));
    }
    #[test]
    fn no_replay_or_duplicates() {
        let mut a = Alerts {
            enabled: true,
            ..Default::default()
        };
        assert!(!a.changed(171));
        assert!(!a.changed(171));
        assert!(a.changed(175));
        assert!(!a.changed(0));
        assert!(!a.changed(175));
        a.enabled = false;
        assert!(!a.changed(198));
        a.enabled = true;
        assert!(!a.changed(198));
        assert!(a.changed(199));
    }
}
