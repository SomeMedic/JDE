//! Structured consent stays plain text. Only the host supplies icons and actions.
use super::*;

pub(in crate::workbench) struct Notice {
    pub icon: &'static str,
    pub intro: String,
    pub sections: Vec<Section>,
    pub caution: String,
}

pub(in crate::workbench) struct Section {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
    pub compact: bool,
}

impl Workbench {
    /// Keep the guarded Cancel focus. Consent is a primary action, not deletion.
    #[cfg(all(feature = "jde-ui", target_os = "macos"))]
    pub(in crate::workbench) fn present_consent(&mut self, notice: Notice) {
        let shown = self.dialogs.last_mut().expect("just queued");
        debug_assert_eq!(Some(shown.focused), shown.dialog.cancel);
        debug_assert!(shown.inputs.is_empty() && shown.dialog.checkbox.is_none());
        shown.destructive = None;
        shown.notice = Some(Box::new(notice));
    }

    pub(super) fn notice_content(&self, title: &str, notice: &Notice) -> AnyElement {
        let accent = self.foreground_or("focusBorder");
        let muted = self.color("descriptionForeground");
        let mut content = div()
            .flex_none()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(13.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pr(px(24.))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(42.))
                            .rounded(px(13.))
                            .bg(self.color("button.secondaryBackground"))
                            .child(self.icon(notice.icon, 24., 22., accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .line_height(px(22.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.to_owned()),
                            )
                            .child(
                                div()
                                    .text_color(muted)
                                    .line_height(px(18.))
                                    .child(notice.intro.clone()),
                            ),
                    ),
            );
        for section in &notice.sections {
            let mut rows = div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .px(px(13.))
                .py(px(11.))
                .rounded(px(12.))
                .bg(self.color("editor.background"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(section.title),
                );
            for (icon, text) in &section.rows {
                rows = rows.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(9.))
                        .when(section.compact, |row| {
                            row.text_color(muted)
                                .text_size(px(12.))
                                .line_height(px(17.))
                        })
                        .child(div().flex_none().mt(px(1.)).child(self.icon(
                            icon,
                            17.,
                            15.,
                            if section.compact { muted } else { accent },
                        )))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .child(text.clone()),
                        ),
                );
            }
            content = content.child(rows);
        }
        div()
            .id("dialog-message-row")
            .debug_selector(|| "dialog-consent".into())
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(9.))
            .pt(px(9.))
            .child(
                content.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .child(self.icon("shield", 18., 16., accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(muted)
                                .child(notice.caution.clone()),
                        ),
                ),
            )
            .into_any_element()
    }
}
