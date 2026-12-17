//! JDE profile manager. Keep the underlying profile, template, validation and
//! transient-window logic shared with userDataProfilesEditor.ts.
use super::super::icon_select_box::profile_icon_file;
use super::super::user_data_profile::{open_profile_window, profile_label};
use super::*;
use crate::nls::tr;

fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

/// A live, cancellable query only exists while its row is open.
pub(super) struct ProfileDetails {
    profile_id: String,
    resource: &'static str,
    items: Option<Vec<String>>,
    _task: gpui::Task<()>,
}

enum ProfileContent {
    File(std::path::PathBuf),
    Items(Vec<String>),
}

fn section(label: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .mt(px(7.))
        .mb(px(3.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(17.))
        .child(label)
}

fn row() -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(9.))
        .min_h(px(35.))
}

fn resource_icon(resource: &str) -> &'static str {
    match resource {
        "settings" => "settings-gear",
        "keybindings" => "record-keys",
        "tasks" => "tasklist",
        "mcp" => "server",
        "snippets" => "code",
        _ => "extensions",
    }
}

fn resource_label(resource: &str, title: &'static str) -> &'static str {
    match resource {
        "settings" => local("Settings", "Настройки"),
        "keybindings" => local("Keyboard Shortcuts", "Сочетания клавиш"),
        "snippets" => local("Snippets", "Фрагменты кода"),
        "tasks" => local("Tasks", "Задачи"),
        "mcp" => local("MCP Servers", "Серверы MCP"),
        "extensions" => local("Extensions", "Расширения"),
        _ => title,
    }
}

impl Workbench {
    pub(super) fn preview_profiles_pane(
        &self,
        width: f32,
        profiles: &[Profile],
        current: &Profile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editor = &self.user_data_profiles.editor;
        let ink = self.color("foreground");
        let accent = self.foreground_or("textLink.foreground");
        let compact = width < 670.;
        let creating = editor.new_profile.is_some();
        let sidebar_button =
            |id: &'static str, icon: &'static str, label: &'static str, primary: bool| {
                let color = if primary { accent } else { ink };
                row()
                    .id(id)
                    .debug_selector(move || id.into())
                    .rounded(px(10.))
                    .min_h(px(38.))
                    .px(px(11.))
                    .cursor_pointer()
                    .text_color(color)
                    .when(primary, |r| r.bg(accent.opacity(0.10)))
                    .hover(|r| r.bg(color.opacity(0.16)))
                    .child(self.icon(icon, 17., 16., color))
                    .child(label)
            };
        let buttons = div()
            .id("preview-profile-list")
            .flex()
            .flex_col()
            .gap(px(5.))
            .children(profiles.iter().map(|profile| {
                let selected = editor.selected.as_deref() == Some(&profile.id);
                let active = profile.id == current.id;
                let select = profile.clone();
                let color = if selected { accent } else { ink };
                row()
                    .id(gpui::ElementId::Name(
                        format!("profile-row-{}", profile.id).into(),
                    ))
                    .min_h(px(47.))
                    .rounded(px(11.))
                    .px(px(9.))
                    .cursor_pointer()
                    .when(selected, |r| r.bg(accent.opacity(0.11)))
                    .hover(|r| r.bg(color.opacity(0.14)))
                    .child(self.profile_avatar(profile.icon.as_deref(), None, cx))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(profile_label(profile).to_owned()),
                    )
                    .when(active, |r| r.child(self.icon("check", 16., 14., accent)))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        if w.user_data_profiles.editor.new_profile.is_some() {
                            w.discard_new_profile(window, cx);
                        }
                        w.select_profile(&select, cx);
                        w.focus_profiles_editor(window, cx);
                    }))
            }));
        let sidebar = div()
            .flex_none()
            .w(px(if compact {
                166.
            } else {
                (width * 0.28).clamp(196., 255.)
            }))
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(if compact { 8. } else { 15. }))
            .when(
                self.modal_shows(super::super::modal_editor_group::PROFILES_EDITOR_PATH),
                |bar| bar.rounded_bl(px(17.)),
            )
            .bg(self.color("sideBar.background"))
            .child(
                sidebar_button(
                    "profile-new",
                    "add",
                    local("New Profile", "Новый профиль"),
                    true,
                )
                .on_click(cx.listener(move |w, _, window, cx| {
                    if !creating {
                        w.start_new_profile(None, None, window, cx);
                    }
                })),
            )
            .child(
                self.scrollable("preview-profile-list", None, buttons, cx)
                    .flex_1()
                    .min_h_0(),
            )
            .child(
                sidebar_button(
                    "profile-import",
                    "desktop-download",
                    local("Import Profile", "Импорт профиля"),
                    false,
                )
                .on_click(cx.listener(|w, _, window, cx| w.import_profile(window, cx))),
            );
        let selected = profiles.iter().position(|p| Some(p.id.as_str()) == editor.selected.as_deref());
        let index = if creating { profiles.len() } else { selected.unwrap_or_default() };
        let turn = self.service_passage("jde-profile", index, window);
        let selected = selected.and_then(|i| profiles.get(i)).unwrap_or(current);
        let (body, actions, id) = match &editor.new_profile {
            Some(new) => self.profile_creation_form(new, profiles, window, cx),
            None => self.profile_detail_form(selected, current, window, cx),
        };
        let panel = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(if compact { 12. } else { 21. }))
            .child(self.scrollable(id, None, body, cx).flex_1().min_h_0())
            .child(actions);
        div()
            .flex_1()
            .min_h_0()
            .w(px(width))
            .flex()
            .items_stretch()
            .text_size(px(if compact { 12. } else { 14. }))
            .text_color(ink)
            .child(sidebar)
            .child(turn.reveal(panel, 1))
            .into_any_element()
    }

    fn profile_avatar(
        &self,
        icon: Option<&str>,
        target: Option<IconTarget>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accent = self.foreground_or("textLink.foreground");
        let avatar = self
            .icon(
                icon.map_or("person", |name| profile_icon_file(Some(name))),
                30.,
                18.,
                accent,
            )
            .flex_none()
            .rounded(px(10.))
            .bg(accent.opacity(0.12));
        let Some(target) = target else {
            return avatar.into_any_element();
        };
        avatar
            .id("profile-icon")
            .cursor_pointer()
            .hover(|r| r.bg(accent.opacity(0.23)))
            .child(super::super::output_view::bounds_tracker(
                self.user_data_profiles.editor.icon_bounds.clone(),
            ))
            .child(self.action_hover(
                local("Change Icon", "Изменить значок"),
                "",
                super::super::hover::HoverOptions::mouse(),
            ))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, _, window, cx| {
                w.show_icon_select_box(target.clone(), window, cx)
            }))
            .into_any_element()
    }

    fn profile_field(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let focused = self
            .user_data_profiles
            .editor
            .name_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window));
        let border = if focused {
            self.color("focusBorder")
        } else {
            self.color("foreground").opacity(0.14)
        };
        let input = self.input_text(
            InputId::ProfileName,
            InputLook {
                password: false,
                placeholder: Some(tr("Profile Name").into()),
                focused,
            },
            cx,
        );
        row()
            .child(div().w(px(137.)).child(local("Name", "Название")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(border)
                    .bg(self.color("input.background"))
                    .child(input),
            )
    }

    fn profile_creation_form(
        &self,
        new: &NewProfile,
        profiles: &[Profile],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (gpui::Stateful<gpui::Div>, gpui::Div, &'static str) {
        let name = match (&new.template, &new.copy_from) {
            (Some(template), _) => template["name"].as_str().unwrap_or_default().to_owned(),
            (None, Some(id)) => profiles
                .iter()
                .find(|p| p.id == *id)
                .map(|p| profile_label(p).to_owned())
                .unwrap_or_default(),
            _ => local("Empty Profile", "Пустой профиль").to_owned(),
        };
        let ink = self.color("foreground");
        let validation = self.new_profile_error(cx);
        let valid = validation.is_none();
        let error = new.error.clone().or(validation);
        let has_source = new.copy_from.is_some() || new.template.is_some();
        let title = row()
            .child(self.profile_avatar(new.icon.as_deref(), Some(IconTarget::NewProfile), cx))
            .child(
                div()
                    .flex_1()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(23.))
                    .child(local("New Profile", "Новый профиль")),
            )
            .when(new.copy_from.is_some(), |title| {
                title.child(
                    self.icon("export", 28., 17., ink)
                        .id("profile-export-new")
                        .cursor_pointer()
                        .on_click(cx.listener(|w, _, window, cx| w.export_new_profile(window, cx))),
                )
            });
        let source = row()
            .child(
                div()
                    .w(px(137.))
                    .child(local("Copy From", "Скопировать из")),
            )
            .child(
                row()
                    .id("profile-copy-from")
                    .debug_selector(|| "profile-copy-from".into())
                    .flex_1()
                    .min_w_0()
                    .rounded(px(9.))
                    .px(px(10.))
                    .border_1()
                    .border_color(ink.opacity(0.14))
                    .bg(self.color("input.background"))
                    .cursor_pointer()
                    .hover(|r| r.bg(ink.opacity(0.09)))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .child(self.icon("chevron-down", 16., 14., ink))
                    .on_click(cx.listener(|w, event: &gpui::ClickEvent, window, cx| {
                        w.show_copy_from_menu(event.position(), window, cx)
                    })),
            );
        let mut body = div()
            .id("new-profile-body")
            .flex()
            .flex_col()
            .gap(px(6.))
            .pr(px(6.))
            .child(title)
            .child(self.profile_field(window, cx))
            .children(error.map(|e| div().text_color(self.color("errorForeground")).child(e)))
            .child(source)
            .child(section(local("Include", "Что включить")));
        for (resource, title) in RESOURCES {
            let mut options = vec![
                local("Shared", "Общие").to_owned(),
                local("Empty", "Пусто").to_owned(),
            ];
            if has_source {
                options.insert(0, local("Copy", "Копия").to_owned());
            }
            let active = if has_source && new.copy.contains(resource) {
                0
            } else {
                usize::from(has_source) + usize::from(!new.use_default.contains(resource))
            };
            let choices = self.radio(resource, &options, active, cx, move |w, index, _, cx| {
                w.set_new_profile_source(resource, index, cx)
            });
            body = body.child(
                row()
                    .child(self.icon(resource_icon(resource), 18., 16., ink))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(resource_label(resource, title)),
                    )
                    .child(choices),
            );
        }
        let replaces = new.copy_from.is_some()
            && profiles.iter().any(|p| {
                !p.is_transient && p.name == self.user_data_profiles.editor.name.value.trim()
            });
        let actions = row()
            .flex_wrap()
            .justify_end()
            .child(self.title_button(
                "profile-cancel",
                tr("Cancel"),
                false,
                true,
                cx,
                |w, window, cx| w.discard_new_profile(window, cx),
            ))
            .child(self.title_button(
                "profile-preview",
                tr("Preview"),
                false,
                valid && new.preview.is_none(),
                cx,
                |w, window, cx| w.save_new_profile(true, window, cx),
            ))
            .child(self.title_button(
                "profile-create",
                if replaces {
                    tr("Replace")
                } else {
                    local("Create Profile", "Создать профиль")
                },
                true,
                valid,
                cx,
                |w, window, cx| w.save_new_profile(false, window, cx),
            ));
        (body, actions, "new-profile-body")
    }

    fn profile_detail_form(
        &self,
        profile: &Profile,
        current: &Profile,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (gpui::Stateful<gpui::Div>, gpui::Div, &'static str) {
        let ink = self.color("foreground");
        let accent = self.foreground_or("textLink.foreground");
        let active = profile.id == current.id;
        let target = (!profile.is_default).then(|| IconTarget::Profile(profile.id.clone()));
        let action = |id: &'static str, icon: &'static str, label: &'static str| {
            self.icon(icon, 28., 17., ink)
                .id(id)
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|r| r.bg(ink.opacity(0.10)))
                .child(self.action_hover(label, id, super::super::hover::HoverOptions::mouse()))
        };
        let open_name = profile.name.clone();
        let export = profile.clone();
        let menu = profile.clone();
        let title =
            row()
                .child(self.profile_avatar(profile.icon.as_deref(), target, cx))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_family("JDE Halo Display")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(23.))
                        .child(profile_label(profile).to_owned()),
                )
                .child(
                    action(
                        "profile-open-window",
                        "empty-window",
                        local("Open in New Window", "Открыть в новом окне"),
                    )
                    .on_click(move |_, _, cx| {
                        open_profile_window(
                            crate::CliProfile {
                                name: Some(open_name.clone()),
                                ..Default::default()
                            },
                            cx,
                        )
                    }),
                )
                .child(
                    action(
                        "profile-export",
                        "export",
                        local("Export Profile", "Экспортировать профиль"),
                    )
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.export_profile(export.clone(), window, cx)
                    })),
                )
                .child(
                    action(
                        "profile-more",
                        "ellipsis",
                        local("More Actions", "Другие действия"),
                    )
                    .on_click(cx.listener(
                        move |w, event: &gpui::ClickEvent, window, cx| {
                            w.show_profile_actions(
                                menu.clone(),
                                gpui::Bounds::new(event.position(), gpui::size(px(1.), px(1.))),
                                window,
                                cx,
                            );
                        },
                    )),
                );
        let checked =
            self.setting(NEW_WINDOW_PROFILE_SETTING).as_str() == Some(profile.name.as_str());
        let next = profile.clone();
        let toggle = row()
            .id("profile-use-new")
            .debug_selector(|| "profile-use-new".into())
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .child(local("Use for New Windows", "Использовать в новых окнах")),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(px(39.))
                    .h(px(22.))
                    .p(px(3.))
                    .rounded(px(11.))
                    .bg(if checked { accent } else { ink.opacity(0.20) })
                    .when(checked, |t| t.justify_end())
                    .child(div().size(px(16.)).rounded(px(8.)).bg(if checked {
                        self.color("button.foreground")
                    } else {
                        ink
                    })),
            )
            .on_click(cx.listener(move |w, _, _, cx| w.toggle_new_window_profile(&next, cx)));
        let mut body = div()
            .id("profile-body")
            .flex()
            .flex_col()
            .gap(px(5.))
            .pr(px(6.))
            .child(title)
            .when(!profile.is_default, |body| {
                body.child(self.profile_field(window, cx))
            })
            .child(toggle)
            .child(section(local("Profile Contents", "Содержимое профиля")));
        for (resource, title) in RESOURCES {
            let from_default = profile
                .use_default_flags
                .as_ref()
                .is_some_and(|flags| flags.get(resource) == Some(&true));
            let select = profile.clone();
            let expanded = self
                .user_data_profiles
                .editor
                .details
                .as_ref()
                .filter(|details| details.profile_id == profile.id && details.resource == resource);
            let name = row()
                .id(resource)
                .flex_1()
                .min_w_0()
                .rounded(px(8.))
                .px(px(5.))
                .cursor_pointer()
                .hover(|r| r.bg(ink.opacity(0.06)))
                .child(self.icon(resource_icon(resource), 18., 16., ink))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(resource_label(resource, title)),
                )
                .child(self.icon(
                    if expanded.is_some() {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    16.,
                    14.,
                    ink,
                ))
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.open_profile_contents(&select, active, resource, window, cx)
                }));
            let id = profile.id.clone();
            let source = (!profile.is_default).then(|| {
                self.radio(
                    resource,
                    &[
                        local("Shared", "Общие").to_owned(),
                        local("Own", "Свои").to_owned(),
                    ],
                    usize::from(!from_default),
                    cx,
                    move |w, index, window, cx| {
                        w.set_profile_use_default(&id, resource, index == 0, window, cx)
                    },
                )
            });
            body = body.child(row().child(name).children(source));
            if let Some(details) = expanded {
                let mut list = div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .pl(px(33.))
                    .text_size(px(13.))
                    .text_color(self.foreground_or("descriptionForeground"));
                match &details.items {
                    None => list = list.child(local("Loading…", "Загрузка…")),
                    Some(items) if items.is_empty() => {
                        list = list.child(local("No items", "Здесь пока пусто"))
                    }
                    Some(items) => {
                        list = list.children(
                            items
                                .iter()
                                .map(|name| div().truncate().child(name.clone())),
                        )
                    }
                }
                body = body.child(list);
            }
        }
        let add = profile.clone();
        let folder = self.title_button(
            "profile-add-folder",
            tr("Add Folder"),
            false,
            true,
            cx,
            move |w, window, cx| w.add_profile_folder(add.clone(), window, cx),
        );
        body = body.child(
            row()
                .mt(px(7.))
                .child(self.icon("folder", 18., 16., ink))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(local("Folders and Workspaces", "Папки и рабочие области")),
                )
                .child(folder),
        );
        for uri in profile.workspaces.as_deref().unwrap_or_default() {
            let path = crate::uri::percent_decode(uri.strip_prefix("file://").unwrap_or(uri));
            body = body.child(
                div()
                    .flex_none()
                    .pl(px(28.))
                    .truncate()
                    .text_color(self.foreground_or("descriptionForeground"))
                    .child(path),
            );
        }
        let apply = profile.clone();
        let actions = if active {
            row()
                .justify_end()
                .text_color(accent)
                .child(self.icon("check", 18., 16., accent))
                .child(local("Current Profile", "Текущий профиль"))
        } else {
            row().justify_end().child(self.title_button(
                "profile-use-current",
                local("Apply to Window", "Применить к окну"),
                true,
                true,
                cx,
                move |w, window, cx| w.switch_profile(&apply, window, cx),
            ))
        };
        (body, actions, "profile-body")
    }

    fn open_profile_contents(
        &mut self,
        profile: &Profile,
        active: bool,
        resource: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = match resource {
            "settings" if active => return self.open_settings_editor(None, None, window, cx),
            "keybindings" if active => return self.open_keybindings_editor(None, window, cx),
            "tasks" if active => {
                let outcome = self.execute_command(
                    "workbench.action.tasks.openUserTasks",
                    Vec::new(),
                    window,
                    cx,
                );
                return super::super::keyboard::report_failure(outcome, cx);
            }
            "settings" => Some(&profile.settings_resource),
            "keybindings" => Some(&profile.keybindings_resource),
            "tasks" => Some(&profile.tasks_resource),
            "mcp" => Some(&profile.mcp_resource),
            _ => None,
        };
        // Optional profile files need not exist yet. Do not open an error tab
        // or silently create one just because the user inspects their profile.
        let file = path.cloned();
        // Directory scans must never run during layout or block the next hover.
        let details = &mut self.user_data_profiles.editor.details;
        if details
            .as_ref()
            .is_some_and(|details| details.profile_id == profile.id && details.resource == resource)
        {
            *details = None;
            return cx.notify();
        }
        let path = profile.snippets_home.clone();
        let user = self.extensions_viewlet.user.as_ref().map(|user| {
            exthost::extension_management::UserExtensions {
                extensions_file: profile.extensions_resource.clone(),
                ..user.clone_for_profile()
            }
        });
        let scanned = cx.background_executor().spawn(async move {
            if let Some(file) = file {
                return if file.is_file() {
                    ProfileContent::File(file)
                } else {
                    ProfileContent::Items(Vec::new())
                };
            }
            let mut names: Vec<String> = if resource == "snippets" {
                std::fs::read_dir(path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            } else {
                user.into_iter()
                    .flat_map(|user| user.scan().unwrap_or_default())
                    .map(|extension| {
                        extension.description["displayName"]
                            .as_str()
                            .unwrap_or(&extension.id)
                            .to_owned()
                    })
                    .collect()
            };
            names.sort_unstable();
            ProfileContent::Items(names)
        });
        let task = cx.spawn_in(window, async move |w, cx| {
            let result = scanned.await;
            let _ = w.update_in(cx, |w, window, cx| match result {
                ProfileContent::Items(names) => {
                    if let Some(details) = &mut w.user_data_profiles.editor.details {
                        details.items = Some(names);
                        cx.notify();
                    }
                }
                ProfileContent::File(path) => {
                    w.user_data_profiles.editor.details = None;
                    if w.profiles_editor_focused(window) {
                        w.open_preferences_file(files::user_data::SCHEME, path, window, cx);
                    }
                }
            });
        });
        *details = Some(ProfileDetails {
            profile_id: profile.id.clone(),
            resource,
            items: None,
            _task: task,
        });
        cx.notify();
    }
}
