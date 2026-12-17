//! JDE Service 01. The editor uses the real workspace, settings and trust model.
//! Workspace text is always plain text; only static product links use Markdown.
use super::*;
use crate::quick_input::path_label;
use crate::workbench::dialog_view::{CustomDialog, DialogButton};
use gpui::{Role, relative};

fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

fn action(target: &str, trust: bool) -> &'static str {
    match (target, trust) {
        (_, false) => local("Revoke Trust", "Отозвать доверие"),
        ("folder", true) => local("Trust Folder", "Доверять папке"),
        ("workspace", true) => local("Trust Workspace", "Доверять рабочей области"),
        _ => local("Trust Window", "Доверять окну"),
    }
}

impl Workbench {
    fn trust_location(&self) -> String {
        if let Some(workspace) = self.workspace() {
            if let Some(file) = &workspace.file {
                return path_label(file, None);
            }
            if let Some(folder) = workspace.folders.first() {
                return folder.local_path().map_or_else(|| folder.uri().to_string(false), |path| path_label(path, None));
            }
        }
        local("Current Window", "Текущее окно").to_owned()
    }

    /// The prompt must not apply to a different project if the workspace changed during confirmation.
    pub(super) fn confirm_trust_change(&mut self, trust: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace_trust.is_trusted() == trust {
            return;
        }
        let label = action(self.trust_target(), trust);
        let description = if trust {
            local(
                "Tasks, debugging and extensions will be able to run code here.",
                "Задачи, отладка и расширения смогут запускать код.",
            )
        } else {
            local("Restrictions will apply again.", "Снова начнут действовать ограничения.")
        };
        self.prompt_for_trust_action(label, format!("{description}\n{}", self.trust_location()), window, cx, move |w, window, cx| {
            if w.workspace_trust.is_trusted() != trust {
                w.set_workspace_trust(trust, window, cx);
                if !trust && w.workspace_trust.is_trusted() {
                    w.notify_error(local(
                        "This project is still trusted. Check the trusted parent folders and trust settings.",
                        "Доверие к проекту сохранилось. Проверьте родительские папки в списке доверенных и настройки доверия.",
                    ));
                }
            }
        });
    }

    /// Removing a parent can affect other workspaces, so name the actual entry.
    pub(super) fn confirm_remove_trusted_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let label = local("Remove from Trusted Folders", "Убрать из доверенных папок");
        let description = local("This may also affect projects inside this folder.", "Это может затронуть и другие проекты в этой папке.");
        self.prompt_for_trust_action(label, format!("{description}\n{}", path_label(&path, None)), window, cx, move |w, window, cx| {
            if w.workspace_trust.trusted_paths().any(|entry| entry == path) {
                w.delete_trusted_folder(&path, window, cx);
            }
        });
    }

    fn prompt_for_trust_action(
        &mut self,
        label: &'static str,
        detail: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) {
        let workspace = self.workspace().cloned();
        let answer = self.show_custom_dialog(
            CustomDialog {
                icon: "shield",
                message: format!("{label}?"),
                detail: Some(detail),
                details: vec![],
                inputs: vec![],
                checkbox: None,
                checkbox_checked: false,
                buttons: [label, crate::nls::tr("Cancel")]
                    .map(|s| DialogButton {
                        label: s.to_string(),
                        detail: None,
                    })
                    .into(),
                cancel: Some(1),
            },
            cx,
        );
        self.guard_destructive_choice(0);
        cx.spawn_in(window, async move |w, cx| {
            if answer.await.is_ok_and(|result| result.button == 0) {
                let _ = w.update_in(cx, |w, window, cx| {
                    if w.trust_editor.open && w.workspace() == workspace.as_ref() {
                        apply(w, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn trust_header(&self, trusted: bool, cx: &mut Context<Self>) -> Div {
        let target = self.trust_target();
        let title = match (trusted, target) {
            (false, _) => local("Restricted Mode", "Ограниченный режим").to_string(),
            (true, "folder") => {
                let name = self.workspace().and_then(|w| w.folders.first()).map_or("", |f| f.name.as_str());
                if crate::nls::is_russian() {
                    format!("Вы доверяете папке {name}")
                } else {
                    format!("You Trust the {name} Folder")
                }
            }
            (true, "workspace") => local("You Trust This Workspace", "Вы доверяете рабочей области").to_string(),
            _ => local("You Trust This Window", "Вы доверяете этому окну").to_string(),
        };
        let description = match (trusted, target == "folder") {
            (false, _) => local(
                "You can read and edit files. Only allow code to run if you trust the source of this project.",
                "Просматривать и редактировать файлы можно. Разрешайте запуск кода, только если доверяете источнику проекта.",
            ),
            (true, true) => local(
                "JDE can run code from this folder. You can revoke trust at any time.",
                "JDE может запускать код из этой папки. Вы можете отозвать доверие в любой момент.",
            ),
            (true, false) => local(
                "JDE can run code here. You can revoke trust at any time.",
                "JDE может запускать код. Вы можете отозвать доверие в любой момент.",
            ),
        };
        let links = local(
            "[Learn More](https://aka.ms/vscode-workspace-trust)  ·  [Trust Settings](command:workbench.trust.configure)",
            "[Подробнее](https://aka.ms/vscode-workspace-trust)  ·  [Настройки доверия](command:workbench.trust.configure)",
        );
        let muted = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or(if trusted { "textLink.foreground" } else { "editorInfo.foreground" });
        let (bg, fg) = if trusted {
            (self.color("button.secondaryBackground"), self.foreground_or("button.secondaryForeground"))
        } else {
            (self.color("button.background"), self.foreground_or("button.foreground"))
        };
        let id = if trusted { "trust-deny" } else { "trust-grant" };
        let label = action(target, !trusted);
        let heading = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(60.))
                    .rounded(px(21.))
                    .bg(gpui::Rgba { a: 0.12, ..accent })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.icon("shield", 36., 36., accent))
                    .child(div().absolute().bottom(px(4.)).right(px(4.)).rounded_full().bg(accent).child(self.icon(
                        if trusted { "check" } else { "lock" },
                        20.,
                        14.,
                        self.color("editor.background"),
                    ))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_family("JDE Halo Display")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(25.))
                            .line_height(px(32.))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .text_color(muted)
                            .child(self.icon(if target == "window" { "window" } else { "folder" }, 16., 16., muted))
                            .child(div().flex_1().min_w_0().truncate().child(self.trust_location())),
                    ),
            )
            .child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .role(Role::Button)
                    .aria_label(label)
                    .tab_index(0)
                    .flex_none()
                    .max_w(relative(0.35))
                    .px(px(15.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_center()
                    .bg(bg)
                    .text_color(fg)
                    .cursor_pointer()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus(|f| f.border_color(self.color("focusBorder")))
                    .hover(|style| style.bg(self.color(if trusted { "button.secondaryHoverBackground" } else { "button.hoverBackground" })))
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| w.confirm_trust_change(!trusted, window, cx)))
                    .child(label),
            );
        div()
            .flex_none()
            .px(px(31.))
            .pt(px(25.))
            .pb(px(18.))
            .text_size(px(14.))
            .line_height(px(21.))
            .child(heading)
            .child(div().mt(px(15.)).child(description))
            .child(self.trust_linked_text("trust-header", links, cx).mt(px(3.)))
    }

    pub(super) fn trust_features(&self, trusted: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let muted = self.foreground_or("descriptionForeground");
        let limited = if trusted { muted } else { self.foreground_or("editorInfo.foreground") };
        let full = if trusted { self.foreground_or("textLink.foreground") } else { muted };
        let heading = |label: &'static str, selected, color| {
            div()
                .h(px(36.))
                .flex()
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .when(selected, |cell| cell.child(div().size(px(7.)).rounded_full().bg(color)))
                .child(label)
        };
        let mut features = div().flex_1().min_w_0().child(
            div()
                .h(px(36.))
                .flex()
                .items_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.))
                .child(local("Features", "Возможности")),
        );
        let mut restricted = div().w(relative(0.34)).child(heading(local("Restricted Mode", "Ограниченный режим"), !trusted, limited));
        let mut allowed = div().w(relative(0.22)).child(heading(local("Trusted", "С доверием"), trusted, full));
        let settings = if self.trust_target() == "folder" {
            local("Folder Settings", "Настройки папки")
        } else {
            local("Workspace Settings", "Настройки рабочей области")
        };
        let restricted_settings = local("[Limited](command:settings.filterUntrusted)", "[Частично](command:settings.filterUntrusted)");
        let restricted_extensions = local(
            "[Limited](command:workbench.extensions.action.listWorkspaceUnsupportedExtensions)",
            "[Частично](command:workbench.extensions.action.listWorkspaceUnsupportedExtensions)",
        );
        for (icon, label, status, link) in [
            ("tasklist", local("Tasks", "Задачи"), local("Disabled", "Отключены"), false),
            ("debug-alt", local("Debugging", "Отладка"), local("Disabled", "Отключена"), false),
            ("settings", settings, restricted_settings, true),
            ("extensions", local("Extensions", "Расширения"), restricted_extensions, true),
        ] {
            if icon == "settings" && self.trust_target() == "window" {
                continue;
            }
            let cell = || div().h(px(37.)).flex().gap(px(9.)).items_center();
            features = features.child(
                cell()
                    .child(self.icon(icon, 17., 16., self.color("foreground")))
                    .child(div().min_w_0().truncate().child(label)),
            );
            let status = if link { self.trust_linked_text(icon, status, cx) } else { div().child(status) };
            restricted = restricted.child(
                cell()
                    .text_color(limited)
                    .child(self.icon(if link { "info" } else { "lock" }, 15., 14., limited))
                    .child(status),
            );
            allowed = allowed.child(cell().text_color(full).child(self.icon("check", 15., 15., full)).child(local("Enabled", "Доступны")));
        }
        div()
            .mx(px(31.))
            .px(px(17.))
            .py(px(12.))
            .rounded(px(14.))
            .bg(self.color("sideBar.background"))
            .flex()
            .text_size(px(14.))
            .child(features)
            .child(self.trust_section(UNTRUSTED, restricted, window))
            .child(self.trust_section(TRUSTED, allowed, window))
    }

    pub(super) fn trusted_folders(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let uris: Vec<_> = self
            .workspace()
            .into_iter()
            .flat_map(|w| w.folders.iter().filter_map(|f| f.local_path().map(Path::to_path_buf)).chain(w.file.clone()))
            .collect();
        let entries = trusted_entries(self.workspace_trust.trusted_paths().collect(), &uris);
        let label = local("Add Folder", "Добавить папку");
        let accent = self.foreground_or("textLink.foreground");
        let add = div()
            .id("trust-add-folder")
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .debug_selector(|| "trust-add-folder".into())
            .cursor_pointer()
            .px(px(6.))
            .py(px(4.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(7.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .border_1()
            .border_color(gpui::transparent_black())
            .focus(|f| f.border_color(self.color("focusBorder")))
            .hover(|style| style.bg(self.color("toolbar.hoverBackground")))
            .on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.add_trusted_folders(window, cx)))
            .child(self.icon("add", 16., 15., accent))
            .child(label);
        let header = div()
            .flex()
            .justify_between()
            .items_center()
            .mb(px(6.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(local("Trusted Folders", "Доверенные папки")),
            )
            .child(add);
        let mut folders = div().px(px(31.)).pt(px(19.)).pb(px(24.)).text_size(px(14.)).child(header);
        if entries.is_empty() {
            return folders.child(
                div()
                    .text_color(self.foreground_or("descriptionForeground"))
                    .child(crate::nls::tr("You haven't trusted any folders or workspace files yet.")),
            );
        }
        for (index, (path, related)) in entries.iter().enumerate() {
            folders = folders.child(self.trusted_folder_row(index, path, *related, window, cx));
        }
        folders
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn preview_trust_change_requires_confirmation_and_escape_preserves_existing_rules(cx: &mut gpui::TestAppContext) {
        let (dir, workbench, cx) = trust_editor_window("preview-trust-prompt", cx);
        let before = workbench.read_with(cx, |w, _| w.workspace_trust.is_trusted());
        workbench.update_in(cx, |w, window, cx| w.confirm_trust_change(!before, window, cx));
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| {
            assert_eq!(w.dialogs.len(), 1);
            assert_eq!(w.dialogs[0].dialog.cancel, Some(1));
            assert_eq!(w.workspace_trust.is_trusted(), before);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| {
            assert!(w.dialogs.is_empty());
            assert_eq!(w.workspace_trust.is_trusted(), before);
            assert_eq!(w.workspace_trust.trusted_paths().collect::<Vec<_>>(), [dir.join("old")]);
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_trust_actions_describe_their_actual_scope_in_russian() {
        let _ru = crate::nls::test_pack::russian();
        assert_eq!(action("folder", true), "Доверять папке");
        assert_eq!(action("workspace", true), "Доверять рабочей области");
        assert_eq!(action("window", true), "Доверять окну");
        assert_eq!(action("folder", false), "Отозвать доверие");
    }
}
