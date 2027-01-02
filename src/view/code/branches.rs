use super::*;

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Branches {
    current: String,
    commit: String,
    local: Vec<String>,
    remote: Vec<String>,
    limited: bool,
}
impl Branches {
    fn title(&self) -> String {
        if !self.current.is_empty() {
            self.current.clone()
        } else if !self.commit.is_empty() {
            format!("Коммит {}", self.commit)
        } else {
            "Ветки Git недоступны".into()
        }
    }
}
impl Desk {
    pub(super) fn branch_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.code;
        let label = v.map.git.title();
        let title = format!("Ветки Git · {label}");
        Button::new("git-branches")
            .ghost()
            .w_full()
            .justify_start()
            .selected(v.branches_open)
            .icon(Icon::default().path("icons/git-branch.svg").size(px(16.)))
            .accessibility_label(s(&title))
            .tooltip(s(&title))
            .child(text(&label, 13., pal::TEXT).flex_1().min_w_0().truncate())
            .child(
                Icon::default()
                    .path(if v.branches_open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .size(px(14.)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.code.branches_open = !this.code.branches_open;
                cx.notify()
            }))
            .into_any_element()
    }
    pub(super) fn branch_list(&self) -> AnyElement {
        let git = &self.code.map.git;
        let mut list = v_flex()
            .id("branch-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(5.));
        for (group, items, local) in [
            ("Локальные", &git.local, true),
            ("Удалённые", &git.remote, false),
        ] {
            list = list.child(caption(&format!("{group} · {}", items.len())).mt(px(6.)));
            for (i, name) in items.iter().enumerate() {
                let selected = local && name == &git.current;
                let tip = name.clone();
                list = list.child(
                    div()
                        .id(eid(format!("branch-{local}-{i}")))
                        .flex_none()
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(win, cx)
                        })
                        .child(
                            text(
                                &format!("{}{}", if selected { "✓ " } else { "" }, name),
                                13.,
                                if selected { pal::ACCENT } else { pal::TEXT },
                            )
                            .truncate(),
                        ),
                );
            }
        }
        if git.limited {
            list = list.child(caption("Список неполный"));
        }
        list.child(text(
            "По данным на этом Mac. Для обновления нажмите «Обновить».",
            12.,
            pal::MUTED,
        ))
        .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Branches;
    #[test]
    fn detached_head_is_not_a_branch() {
        let mut b = Branches {
            commit: "aa717".into(),
            ..Default::default()
        };
        assert_eq!(b.title(), "Коммит aa717");
        b.current = "feat/user".into();
        assert_eq!(b.title(), "feat/user");
    }
}
