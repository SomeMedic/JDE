//! titlebarActions.ts: the `ToggleTitleBarConfigAction`s, and the title bar's context menus with window.ts
//! `provideCustomTitleContextMenu`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{Bounds, ClickEvent, Context, Div, FontWeight, Pixels, Point, Rgba, Size, Stateful, Window, div, prelude::*, px};
use serde_json::{Value, json};

use super::{HoverContent, HoverOptions, Workbench};
use crate::commands::Outcome;
use crate::contextkey;
use crate::menus::{EDITOR_ACTIONS_TOGGLE, Entry, MenuAction, MenuId, MenuItem, TITLE_BAR_TOGGLES, compare_menu_items, menu_actions, menu_group_actions};

const REVEAL_PATH_COMMAND: &str = "workbench.action.revealPathInFinder";
/// The command center's one item, `CommandCenterCenter`.
const QUICK_OPEN_WITH_MODES: &str = "workbench.action.quickOpenWithModes";
/// titlebarActions.ts `TitleBarLeadingActionsGroup`.
pub(super) const TITLE_BAR_LEADING_GROUP: &str = "0_leading";

/// Git's statusbar.ts CheckoutStatusBar emits the icon and the user-facing ref as one
/// title. Match the first command by its icon too, since DTOs may wrap its command id.
fn checkout_ref(command: &Value) -> Option<(&str, &str)> {
    let title = command["title"].as_str()?;
    let (icon, label) = title.strip_prefix("$(")?.split_once(')')?;
    if !icon.starts_with("git-branch") && !matches!(icon, "git-commit" | "tag" | "lock" | "loading~spin") {
        return None;
    }
    let label = label.trim();
    (!label.is_empty()).then_some((if icon == "loading~spin" { "loading" } else { icon }, label))
}

impl Workbench {
    pub(super) fn preview_layout_menu(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let context = self.title_bar_context(window);
        let customize = MenuAction::Command {
            id: "workbench.action.customizeLayout".into(),
            title: crate::nls::tr("Customize Layout...").into(),
            enabled: true,
            checked: false,
            alt: None,
        };
        let mut actions = vec![customize, MenuAction::Separator];
        actions.extend(menu_actions(&self.menus, MenuId::TitleBarContext, &context));
        self.show_context_menu_actions(actions, &context, Bounds { origin: pointer, size: Size::default() }, Vec::new(), window, cx);
    }

    /// The project is local window state. The repository and its checkout action
    /// come from the same SCM provider as the active editor's status entries.
    pub(super) fn preview_project_controls(&self, width: f32, foreground: Rgba, bar: &'static str, cx: &mut Context<Self>) -> Div {
        let muted = self.foreground_or("descriptionForeground");
        let mut controls = div().flex().items_center().gap(px(8.)).min_w_0().max_w(px(width));
        if width < 42. {
            return controls;
        }
        let name = self.workspace().map(|workspace| workspace.label()).filter(|name| !name.is_empty()).unwrap_or_else(|| crate::nls::tr("Open Recent").to_string());
        let branch = self.active_scm_provider().and_then(|provider| provider.status_bar_commands.first())
            .and_then(|command| checkout_ref(command).map(|(icon, label)| (command, icon, label)))
            .filter(|_| width >= 148.);
        let project_width = if branch.is_some() { (width * 0.53).min(212.) } else { width.min(244.) };
        let project = div()
            .id("jde-title-project")
            .debug_selector(|| "jde-title-project".into())
            .aria_label(name.clone())
            .flex().items_center().flex_none().max_w(px(project_width)).h(px(32.)).gap(px(4.)).px(px(4.))
            .rounded(px(9.)).cursor_pointer().hover(|item| item.bg(self.color("toolbar.hoverBackground")))
            .active(|item| item.bg(self.color("toolbar.activeBackground")))
            .text_color(foreground).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD)
            .child(self.icon("folder-opened", 19., 18., self.foreground_or("charts.yellow")))
            .when(project_width >= 84., |item| item.child(div().min_w_0().truncate().child(name.clone())))
            .when(project_width >= 60., |item| item.child(self.icon("chevron-down", 12., 12., muted)))
            .child(self.hover_target("jde-title-project", HoverContent::Text(name), HoverOptions::instant()))
            .on_click(cx.listener(|workbench, event: &ClickEvent, window, cx| {
                if !event.modifiers().platform {
                    workbench.execute_command("workbench.action.openRecent", Vec::new(), window, cx);
                }
            }));
        controls = controls.child(self.action_bar_item(bar, "project", project, cx));
        if let Some((command, icon, label)) = branch {
            let checkout = command.clone();
            let enabled = command["id"].as_str().is_some_and(|id| !id.is_empty());
            let branch = div()
                .id("jde-title-branch")
                .debug_selector(|| "jde-title-branch".into())
                .aria_label(label.to_owned())
                .flex().items_center().min_w_0().h(px(30.)).gap(px(6.)).px(px(4.))
                .rounded(px(8.)).text_color(muted).text_size(px(13.))
                .child(self.icon(icon, 15., 15., muted))
                .child(div().min_w_0().truncate().child(label.to_owned()))
                .when(width >= 210., |item| item.child(self.icon("chevron-down", 12., 12., muted)))
                .child(self.hover_target("jde-title-branch", HoverContent::Text(label.to_owned()), HoverOptions::instant()))
                .when(enabled, |item| item.cursor_pointer().hover(|item| item.bg(self.color("toolbar.hoverBackground")))
                    .active(|item| item.bg(self.color("toolbar.activeBackground")))
                    .on_click(cx.listener(move |workbench, event: &ClickEvent, window, cx| {
                        if !event.modifiers().platform {
                            drop(workbench.run_dto_command(&checkout, window, cx));
                        }
                    })));
            controls = controls.child(self.action_bar_item(bar, "branch", branch, cx));
        }
        controls
    }

    pub(super) fn preview_command_label(&self, width: f32, window: &Window) -> Div {
        let show_file = self.editor_show_tabs() == "none" && self.editors.active().is_some();
        let mut label = if show_file {
            self.command_center_label()
        } else if crate::nls::is_russian() {
            "Поиск файлов и команд".to_owned()
        } else {
            "Search files and commands".to_owned()
        };
        // Two borders, horizontal padding, search icon and first gap. Drop
        // the keycap before shortening the prompt, never a document title.
        let size = if self.jde_compact_layout { 13. } else { 14. };
        let remaining = width - 2. - 24. - 18. - 10.;
        let label_width = super::panel::text_width(&label, size, window).ceil();
        if !show_file && label_width > remaining {
            label = crate::nls::tr("Search").to_owned();
        }
        let shortcut = self.keybindings.resolver.lookup_primary_keybinding("workbench.action.showCommands", &self.context_keys)
            .map(|item| crate::keybindings::label(&item.keybinding))
            .filter(|keys| label_width + 10. + 12. + super::panel::text_width(keys, 12., window).ceil() <= remaining);
        let foreground = self.foreground_or("commandCenter.foreground");
        div().debug_selector(|| "command-center-label".into()).flex().items_center().justify_center()
            .min_w_0().w_full().gap(px(10.)).px(px(12.)).text_size(px(size))
            .child(self.icon("search", 18., 16., foreground))
            .when(remaining >= 56. && (show_file || label_width <= remaining || super::panel::text_width(&label, size, window) <= remaining), |row| row.child(div().min_w_0().truncate().child(label)))
            .when_some(shortcut, |row, keys| row.child(div().flex_none().h(px(22.)).px(px(6.)).rounded(px(6.))
                .bg(foreground.opacity(0.10)).text_color(self.foreground_or("descriptionForeground")).text_size(px(12.)).child(keys)))
    }

    pub(super) fn register_title_bar_actions(&mut self) {
        // menuService.ts `createConfigureKeybindingAction` of the command center item, which has no `when`.
        self.commands.register(format!("configureKeybinding/{QUICK_OPEN_WITH_MODES}"), |workbench, _, window, cx| {
            workbench.execute_command(super::keybindings_editor_view::OPEN_COMMAND, vec![json!(format!("@command:{QUICK_OPEN_WITH_MODES}"))], window, cx)
        });
        for (setting, ..) in TITLE_BAR_TOGGLES {
            self.commands.register(format!("toggle.{setting}"), move |workbench, _, _, cx| {
                // `updateValue(section, !value)`
                let enabled = contextkey::truthy(Some(&workbench.setting(setting)));
                let mut settings = workbench.settings.lock().unwrap();
                match settings.update_value_derived(setting, Some(&json!(!enabled))) {
                    Ok(change) if !change.is_empty() => workbench.host.send_configuration_change(&settings, &change),
                    Ok(_) => {}
                    Err(error) => return Outcome::error(format!("writing {setting}: {error}")),
                }
                cx.notify();
                Outcome::done()
            });
        }
        // Hiding keeps the location in profile storage; showing again with tabs moves the actions to the title bar.
        self.commands.register(EDITOR_ACTIONS_TOGGLE, |workbench, _, _, cx| {
            const LOCATION: &str = "workbench.editor.editorActionsLocation";
            let location = workbench.setting(LOCATION);
            if location != "hidden" {
                workbench.update_setting(LOCATION, json!("hidden"));
                workbench.profile_storage.lock().unwrap().set(LOCATION, location.as_str().unwrap_or("default").to_owned());
            } else {
                let stored = workbench.profile_storage.lock().unwrap().get(LOCATION).map(str::to_owned);
                let restored = if workbench.setting("workbench.editor.showTabs") != "none" { "titleBar".to_owned() } else { stored.unwrap_or_else(|| "default".into()) };
                workbench.update_setting(LOCATION, json!(restored));
                workbench.profile_storage.lock().unwrap().delete(LOCATION);
            }
            cx.notify();
            Outcome::done()
        });
    }

    /// The title bar's `contextmenu` listener: `menu` is `TitleBarTitleContext` over the title, else `TitleBarContext`.
    pub(super) fn show_title_bar_context_menu(&mut self, menu: MenuId, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.editors.active().filter(|editor| editor.document().scheme == "file").map(|editor| editor.document().path.clone());
        self.provide_custom_title_context_menu(file.as_deref());
        let context = self.title_bar_context(window);
        self.show_context_menu(menu, &context, Bounds { origin: pointer, size: Size::default() }, Vec::new(), window, cx);
    }

    /// The command center toolbar's own `contextmenu` listener (toolbar.ts): the item's Configure Keybinding, then
    /// the toolbar's `contextMenu: MenuId.TitleBarContext` toggles.
    pub(super) fn show_command_center_context_menu(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let context = self.title_bar_context(window);
        let configure_keybinding = MenuAction::Command { id: format!("configureKeybinding/{QUICK_OPEN_WITH_MODES}"), title: crate::nls::tr("Configure Keybinding").into(), enabled: true, checked: false, alt: None };
        let mut actions = vec![configure_keybinding, MenuAction::Separator];
        actions.extend(menu_actions(&self.menus, MenuId::TitleBarContext, &context));
        self.show_context_menu_actions(actions, &context, Bounds { origin: pointer, size: Size::default() }, Vec::new(), window, cx);
    }

    /// titlebarPart.ts `globalToolbarMenu`: the buttons of `MenuId.TitleBar`'s `group`, `0_leading` or `navigation`; a
    /// submenu is a dropdown (`SubmenuEntryActionViewItem`), left out while it has no actions.
    pub(super) fn title_bar_global_buttons(&self, group: &str, foreground: Rgba, window: &Window, cx: &mut Context<Self>) -> Vec<(String, Stateful<Div>)> {
        let context = self.key_context(window);
        let mut items: Vec<&MenuItem> = self.menus.iter().filter(|item| item.menu == MenuId::TitleBar && item.group == group && item.when.as_ref().is_none_or(|when| when.evaluate(&context))).collect();
        items.sort_by(|a, b| compare_menu_items(a, b));
        let mut buttons = Vec::new();
        for item in items {
            let title = crate::nls::localize_in("TitleBar", &item.title).into_owned();
            let (id, button) = match &item.entry {
                Entry::Command { id, .. } if id == "notifications.toggleList" => (id.clone(), self.notifications_title_bar_item(foreground, cx)),
                Entry::Command { id, .. } => (id.clone(), self.command_button(id, title, Vec::new(), foreground, cx)),
                Entry::Submenu { submenu, .. } if menu_actions(&self.menus, *submenu, &context).is_empty() => continue,
                Entry::Submenu { submenu, .. } => (format!("{submenu:?}"), self.submenu_button(*submenu, self.submenu_icons.get(submenu), title, context.clone(), Vec::new(), foreground, cx)),
            };
            let selector = format!("title-bar-action-{id}");
            buttons.push((id, button.debug_selector(move || selector)));
        }
        buttons
    }

    /// `MenuId.TitleBar`'s groups but `0_leading` and `navigation`, which go to the toolbar's overflow.
    pub(super) fn title_bar_global_secondary_actions(&self, context: &HashMap<String, Value>) -> Vec<MenuAction> {
        menu_group_actions(&self.menus, MenuId::TitleBar, context, |group| group != TITLE_BAR_LEADING_GROUP && group != "navigation")
    }

    fn title_bar_context(&self, window: &Window) -> HashMap<String, Value> {
        let mut context = self.key_context(window);
        for (setting, ..) in TITLE_BAR_TOGGLES {
            context.insert(format!("config.{setting}"), self.setting(setting));
        }
        context
    }

    /// window.ts `provideCustomTitleContextMenu`: one item per segment of the active file's path, from the file up to
    /// `/`, each revealing that path in Finder. Upstream redoes this when the active editor changes; the menu is the
    /// only reader, so the port does it when the menu shows.
    fn provide_custom_title_context_menu(&mut self, file: Option<&Path>) {
        let stale: Vec<String> = self.commands.ids().filter(|id| id.starts_with(REVEAL_PATH_COMMAND)).map(str::to_string).collect();
        for id in stale {
            self.commands.unregister(&id);
        }
        self.menus.retain(|item| !matches!(&item.entry, Entry::Command { id, .. } if id.starts_with(REVEAL_PATH_COMMAND)));
        let Some(file) = file else { return };
        for (index, (path, title)) in reveal_path_items(file).into_iter().enumerate() {
            let id = format!("{REVEAL_PATH_COMMAND}{}", index + 1);
            self.commands.register(id.clone(), move |_, _, _, cx| {
                cx.reveal_path(&path);
                Outcome::done()
            });
            let entry = Entry::Command { id, precondition: None, toggled: None, alt: None };
            self.menus.push(MenuItem { menu: MenuId::TitleBarTitleContext, entry, title, group: "1_file".into(), order: -(index as f64 + 1.), when: None });
        }
    }
}

/// The paths and labels of `provideCustomTitleContextMenu`, by segment count from 1: the label of a folder item is
/// the name of the folder holding the path it reveals, so the file's folder item reveals the file itself.
fn reveal_path_items(file: &Path) -> Vec<(PathBuf, String)> {
    // window.ts splits the resource's `path`, `/c:/a` on Windows.
    let file = crate::uri::Uri::file(&file.to_string_lossy()).path;
    let segments: Vec<&str> = file.split('/').collect();
    let mut items = Vec::new();
    for count in 1..=segments.len() {
        let is_file = count == segments.len();
        let path_offset = if is_file { count } else { count + 1 };
        let path = PathBuf::from(segments[..path_offset].join("/"));
        let named = if is_file { Some(path.as_path()) } else { path.parent() };
        let label = named.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let path = PathBuf::from(crate::uri::Uri::file(&path.to_string_lossy()).fs_path());
        items.push((path, if label.is_empty() { "/".into() } else { label }));
    }
    items
}

#[cfg(test)]
mod tests;
