use super::*;
use crate::api::LocalSecrets;

pub(super) struct Panel {
    desk: Entity<Desk>,
    visible: Rc<Cell<bool>>,
    scope: LocalSecrets,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.visible.set(false);
    }
}

enum Navigation<'a> {
    Workspace,
    Section(&'a dsl::Screen),
    Panel,
}

fn navigation<'a>(doc: &'a dsl::Document, current: &str) -> Option<Navigation<'a>> {
    if is_workspace(doc) {
        Some(Navigation::Workspace)
    } else if let Some(section) = rail::context(doc, current) {
        Some(Navigation::Section(section))
    } else if doc.panel_kind != "mail" && !doc.panel.is_empty() {
        Some(Navigation::Panel)
    } else {
        None
    }
}

impl Desk {
    // Только нативные кнопки ниже могут открыть локальный режим. Этот вызов
    // не входит в диспетчер действий, который получает документы с сервера.
    pub(super) fn open_local_secrets(
        &mut self,
        scope: LocalSecrets,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let route = scope.entry();
        self.open_local_secrets_at(scope, route, window, cx);
    }

    pub(super) fn open_local_secrets_at(
        &mut self,
        scope: LocalSecrets,
        route: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !scope.allows_screen(&route) {
            return;
        }
        let Some(client) = self
            .client
            .as_ref()
            .filter(|client| client.secret_scope().is_none())
        else {
            return;
        };
        if self
            .local_secrets_panel
            .as_ref()
            .is_some_and(|panel| panel.scope == scope && panel.desk.read(cx).screen == route)
        {
            return;
        }
        let client = client.local_secret_client(scope.clone());
        #[cfg(target_os = "macos")]
        html_letter::hide(cx);
        let visible = Rc::new(Cell::new(true));
        let child = cx.new(|cx| {
            let mut desk = Self::blank(self.profile.clone(), visible.clone(), cx);
            desk.phase = Phase::Ready;
            desk.client = Some(client);
            desk.load(route, cx);
            desk
        });
        cx.observe(&child, |_, _, cx| cx.notify()).detach();
        self.local_secrets_panel = Some(Panel {
            desk: child,
            visible,
            scope,
        });
        window.focus(&self.centre_focus, cx);
        cx.notify();
    }

    pub(super) fn close_local_secrets(&mut self, cx: &mut Context<Self>) {
        if self.local_secrets_panel.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn local_vault_visible(&self) -> bool {
        self.local_secrets_panel
            .as_ref()
            .is_some_and(|panel| panel.scope == LocalSecrets::Vault)
    }

    pub(super) fn local_project_secrets_visible(&self, scope: &LocalSecrets) -> bool {
        self.local_secrets_panel
            .as_ref()
            .is_some_and(|panel| &panel.scope == scope)
    }

    pub(super) fn local_secrets_pane(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.local_secrets_panel.as_ref()?;
        // Меню принадлежит активному пространству. Изолированный дочерний
        // экран рисует только содержимое хранилища и не участвует в навигации.
        let mut row = h_flex().size_full();
        if let Some(doc) = self.doc.as_ref() {
            let navigation = navigation(doc, &self.screen);
            let menu = navigation
                .as_ref()
                .and_then(|_| rail::workspace_visibility(self.sidebar_visible, width));
            row = row.child(self.rail(doc, menu, false, cx));
            if menu == Some(true) {
                row = match navigation {
                    Some(Navigation::Workspace) => row.child(self.workspace_navigation(doc, cx)),
                    Some(Navigation::Section(section)) => row.child(self.sidebar(doc, section, cx)),
                    Some(Navigation::Panel) => row.child(self.panel(doc, cx)),
                    None => row,
                };
            }
        } else {
            row = row.child(self.space_only_rail(cx));
        }
        let tabs = self.doc.as_ref().and_then(|doc| {
            matches!(panel.scope, LocalSecrets::Project(_))
                .then(|| self.workspace_tabs(doc, cx))
                .flatten()
        });
        let close = Button::new("local-secrets-close")
            .ghost()
            .label("Назад")
            .on_click(cx.listener(|this, _, win, cx| {
                this.close_local_secrets(cx);
                win.focus(&this.centre_focus, cx);
            }));
        Some(
            row.child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .track_focus(&self.centre_focus)
                    .when_some(tabs, |pane, tabs| {
                        pane.child(div().flex_none().px(px(24.)).pt(px(12.)).child(tabs))
                    })
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .p(px(12.))
                            .gap(px(12.))
                            .border_b_1()
                            .border_color(c(pal::BORDER))
                            .child(close)
                            .child(
                                text("На этом Mac", 14., pal::TEXT)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(div().flex_1().min_h_0().min_w_0().child(panel.desk.clone()))
                    .on_key_down(cx.listener(|this, env: &KeyDownEvent, win, cx| {
                        if env.keystroke.key == "escape"
                            && this.local_secrets_panel.as_ref().is_some_and(|panel| {
                                !panel.desk.read(cx).busy && panel.desk.read(cx).pending.is_none()
                            })
                        {
                            this.close_local_secrets(cx);
                            win.focus(&this.centre_focus, cx);
                            cx.stop_propagation();
                        }
                    })),
            )
            .into_any_element(),
        )
    }

    pub(super) fn project_local_secret_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        let scope = LocalSecrets::project_from_settings(&self.screen)?;
        if self.client.as_ref()?.secret_scope().is_some() || self.space_panel || self.dock.embedded
        {
            return None;
        }
        Some(
            Button::new("local-project-secrets")
                .label("Пароли и секреты")
                .icon(Icon::default().path("icons/lock.svg"))
                .tooltip("Привязать секреты к соответствующему проекту на этом Mac")
                .accessibility_label("Пароли и секреты проекта на этом Mac")
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.open_local_secrets(scope.clone(), win, cx)
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Navigation, dsl, navigation};

    #[test]
    fn project_secrets_keep_the_workspace_navigation() {
        let doc = dsl::Document {
            screen: "tasks:personal~hub:summary@Project".into(),
            screens: vec![dsl::Screen {
                id: "tasks:personal~wiki".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(matches!(
            navigation(&doc, &doc.screen),
            Some(Navigation::Workspace)
        ));
    }

    #[test]
    fn vault_keeps_the_current_profiles_nested_navigation() {
        let doc = dsl::Document {
            screen: "settings:agents".into(),
            screens: vec![dsl::Screen {
                id: "settings".into(),
                children: vec![dsl::Screen {
                    id: "settings:agents".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(matches!(
            navigation(&doc, &doc.screen),
            Some(Navigation::Section(section)) if section.id == "settings"
        ));
        assert!(navigation(&dsl::Document::default(), "vault").is_none());
    }
}
