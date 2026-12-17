//! JDE shortcuts surface. Keep the existing search model, focus handles, list,
//! column resizing and edit commands shared with the regular workbench.
use super::*;

fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

impl Workbench {
    pub(super) fn shortcut_controls(
        &self,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = &self.keybindings_editor;
        let foreground = self.color("foreground");
        let accent = self.foreground_or("textLink.foreground");
        let recording = editor.recording;
        let focused = editor.search_focus.is_focused(window);
        let placeholder = if recording {
            tr(RECORDING_PLACEHOLDER)
        } else {
            local(
                "Search Commands or Shortcuts",
                "Найти команду или сочетание клавиш",
            )
        };
        let compact = width < 720.;
        let action = |id: &'static str, icon: &'static str, label: &'static str, checked: bool| {
            let ink = if checked { accent } else { foreground };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(38.))
                .px(px(if compact { 9. } else { 14. }))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(10.))
                .cursor_pointer()
                .text_color(ink)
                .bg(if checked {
                    accent.opacity(0.13)
                } else {
                    foreground.opacity(0.05)
                })
                .hover(|button| button.bg(ink.opacity(0.15)))
                .child(self.icon(icon, 17., 16., ink))
                .when(!compact, |button| button.child(label))
                .when(compact, |button| {
                    button.child(self.action_hover(
                        label,
                        id,
                        super::super::hover::HoverOptions::mouse(),
                    ))
                })
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        };
        let title = div()
            .text_size(px(if compact { 20. } else { 26. }))
            .font_family("JDE Halo Display")
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(32.))
            .truncate()
            .child(tr("Keyboard Shortcuts"));
        let search = div()
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .flex()
            .items_center()
            .px(px(11.))
            .gap(px(9.))
            .rounded(px(11.))
            .bg(self.color("input.background"))
            .border_1()
            .border_color(if focused {
                self.color("focusBorder")
            } else {
                self.theme
                    .color("input.border")
                    .unwrap_or(foreground.opacity(0.16))
            })
            .child(self.icon("search", 17., 16., accent))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .h(px(25.))
                    .flex()
                    .child(self.input_text(
                        InputId::KeybindingsSearch,
                        InputLook {
                            password: false,
                            placeholder: Some(placeholder.into()),
                            focused,
                        },
                        cx,
                    )),
            )
            .when(!editor.search.value.is_empty(), |row| {
                row.child(
                    self.icon("close", 21., 15., foreground)
                        .id("keybindings.editor.clearSearchResults")
                        .cursor_pointer()
                        .rounded(px(6.))
                        .hover(|item| item.bg(foreground.opacity(0.1)))
                        .child(self.action_hover(
                            tr("Clear Keybindings Search Input"),
                            "keybindings.editor.clearSearchResults",
                            super::super::hover::HoverOptions::mouse(),
                        ))
                        .on_click(cx.listener(|w, _, window, cx| {
                            w.set_keybindings_search(String::new(), window, cx);
                            w.focus_keybindings_search(window, cx);
                        })),
                )
            })
            .child(
                self.icon(
                    "sort-precedence",
                    22.,
                    16.,
                    if editor.sort_by_precedence {
                        accent
                    } else {
                        foreground
                    },
                )
                .id("keybindings.editor.toggleSortByPrecedence")
                .cursor_pointer()
                .rounded(px(6.))
                .hover(|item| item.bg(foreground.opacity(0.1)))
                .child(self.action_hover(
                    tr("Sort by Precedence (Highest first)"),
                    "keybindings.editor.toggleSortByPrecedence",
                    super::super::hover::HoverOptions::mouse(),
                ))
                .on_click(cx.listener(|w, _, window, cx| {
                    w.keybindings_editor.sort_by_precedence =
                        !w.keybindings_editor.sort_by_precedence;
                    w.render_keybindings_entries(false, true, window, cx);
                    w.focus_keybindings_search(window, cx);
                })),
            );
        let record = action(
            "keybindings.editor.recordSearchKeys",
            "record-keys",
            if recording {
                local("Stop", "Остановить")
            } else {
                local("Record", "Записать")
            },
            recording,
        )
        .on_click(cx.listener(|w, _, window, cx| {
            w.set_recording_keys(!w.keybindings_editor.recording, window, cx)
        }));
        let user = action(
            "jde-user-shortcuts",
            "filter",
            local("My Changes", "Мои изменения"),
            editor.only_user,
        )
        .on_click(cx.listener(|w, _, window, cx| {
            w.keybindings_editor.only_user = !w.keybindings_editor.only_user;
            w.render_keybindings_entries(true, true, window, cx);
            w.focus_keybindings_search(window, cx);
        }));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(16.))
            .pb(px(15.))
            .child(title)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(search)
                    .child(record)
                    .child(user),
            )
    }

    pub(super) fn shortcut_assignment(
        &self,
        entry: &Entry,
        chords: &[Chord],
        width: f32,
        height: f32,
        existing: Option<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let foreground = self.color("foreground");
        let muted = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("textLink.foreground");
        let enabled = !chords.is_empty();
        let command = if entry.row.command_label.is_empty() {
            &entry.row.command
        } else {
            &entry.row.command_label
        };
        let compact = height < 300.;
        let box_width = (width - 24.).clamp(0., 480.);
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .child(
                div()
                    .truncate()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(21.))
                    .child(local("Assign Shortcut", "Назначить сочетание")),
            )
            .child(
                self.icon("close", 26., 16., muted)
                    .id("assignment-close")
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|i| i.bg(foreground.opacity(0.09)))
                    .on_click(cx.listener(|w, _, window, cx| w.hide_define(None, window, cx))),
            );
        let mut keys = div()
            .w_full()
            .h(px(if compact { 48. } else { 86. }))
            .rounded(px(12.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .overflow_hidden()
            .border_1()
            .border_color(self.color("focusBorder"))
            .bg(self.color("input.background"));
        if chords.is_empty() {
            keys = keys.child(self.icon("record-keys", 30., 28., accent));
        }
        let count = chords
            .iter()
            .map(|chord| chord.key_caps().len())
            .sum::<usize>();
        let dense = count > 6 || box_width < 370.;
        for (i, chord) in chords.iter().enumerate() {
            let group = div().flex().gap(px(if dense { 3. } else { 6. })).children(
                chord.key_caps().into_iter().map(|label| {
                    div()
                        .min_w(px(if dense { 23. } else { 40. }))
                        .h(px(if dense { 30. } else { 40. }))
                        .px(px(5.))
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded(px(8.))
                        .bg(foreground.opacity(0.10))
                        .text_size(px(if dense { 14. } else { 21. }))
                        .child(label)
                }),
            );
            keys = keys
                .when(i > 0, |row| {
                    row.child(self.icon("chevron-right", 13., 13., muted))
                })
                .child(group);
        }
        let help = local(
            "Press a shortcut, then Enter",
            "Нажмите сочетание клавиш, затем Enter",
        );
        let label = keybindings::user_settings_label(chords);
        let hint = div()
            .flex()
            .justify_center()
            .text_size(px(13.))
            .text_color(muted)
            .map(|row| match existing {
                None => row.child(help),
                Some(text) => row.child(
                    div()
                        .id("existing-keybindings")
                        .text_color(accent)
                        .cursor_pointer()
                        .truncate()
                        .child(text)
                        .on_click(cx.listener(move |w, _, window, cx| {
                            w.hide_define(None, window, cx);
                            w.set_keybindings_search(format!("\"{label}\""), window, cx);
                            w.focus_keybindings_search(window, cx);
                        })),
                ),
            });
        let actions = div()
            .flex()
            .justify_end()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("assignment-cancel")
                    .debug_selector(|| "assignment-cancel".into())
                    .h(px(36.))
                    .px(px(13.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_color(muted)
                    .hover(|item| item.bg(foreground.opacity(0.09)))
                    .child(tr("Cancel"))
                    .on_click(cx.listener(|w, _, window, cx| w.hide_define(None, window, cx))),
            )
            .child(
                div()
                    .id("assignment-apply")
                    .debug_selector(|| "assignment-apply".into())
                    .h(px(36.))
                    .px(px(15.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .bg(self.color("button.background"))
                    .text_color(self.color("button.foreground"))
                    .when(!enabled, |b| b.opacity(0.45))
                    .when(enabled, |b| {
                        b.cursor_pointer()
                            .hover(|item| item.bg(self.color("button.hoverBackground")))
                            .on_click(cx.listener(|w, _, window, cx| w.accept_define(window, cx)))
                    })
                    .child(local("Assign", "Назначить")),
            );
        let body = div()
            .w(px(box_width))
            .rounded(px(19.))
            .p(px(if compact { 12. } else { 24. }))
            .flex()
            .flex_col()
            .gap(px(if compact { 6. } else { 14. }))
            .bg(self.color("editor.background"))
            .text_color(foreground)
            .child(title)
            .child(div().text_color(muted).truncate().child(command.clone()))
            .child(keys)
            .child(hint)
            .child(actions);
        div()
            .id("define-keybinding-widget")
            .debug_selector(|| "define-keybinding-widget".into())
            .track_focus(&self.keybindings_editor.define_focus)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x080e1a8c))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(super::super::floating::surface(body, self, 19.))
    }
}
