use super::*;
const KEY: &str = "nativeAlerts";
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn desk_alert_permission() -> std::ffi::c_int;
    fn desk_alert_post();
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
    enabled: bool,
    asking: bool,
    last: Option<i64>,
}
impl Alerts {
    pub(super) fn load() -> Self {
        Self {
            enabled: crate::server::data_dir()
                .ok()
                .and_then(|d| crate::link::read_flag(&d, KEY))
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
    pub(super) fn update(&mut self, doc: &mut dsl::Document) {
        self.label(&mut doc.components);
        if self.changed(doc.desk_alert) {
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
                if answer == 0 {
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
        match crate::server::data_dir()
            .and_then(|d| crate::link::save_value(&d, KEY, enabled.into()))
        {
            Ok(()) => {
                self.alerts.enabled = enabled;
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
