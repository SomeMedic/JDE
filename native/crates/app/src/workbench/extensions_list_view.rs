//! The Extensions view as extensionsViewlet.ts and extensionsList.ts draw it (media/extensionsViewlet.css,
//! extension.css, extensionActions.css, extensionsWidgets.css): the search box with its clear and filter actions,
//! the views with their headers and count badges, and the virtualized rows. JDE adds catalog filters, entry points
//! for collections and quick search, and compact primary actions around the same panes and commands.

use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, ScrollStrategy, Stateful, Window, div, img, prelude::*, px, uniform_list};
use serde_json::{Value, json};

use super::Workbench;
use super::hover::{HoverContent, HoverOptions};
use super::input_box_view::{InputId, InputLook};
use super::extensions_view::{Pane, SEARCH_HEADER_HEIGHT};
use super::themes::ThemeType;
use super::view_panes::{PaneContainer, ViewPane};
use crate::extension_enablement::EnablementState;
use crate::extensions_model::{Extension, ExtensionState};
use crate::menus::{MenuAction, MenuId};

#[cfg(test)]
mod tests;

/// `EXTENSION_LIST_ELEMENT_HEIGHT`.
/// extensions.ts: the ExtensionContext groups ManageExtensionAction places among its own actions.
const THEME_ACTIONS_GROUP: &str = "_theme_";
const INSTALL_ACTIONS_GROUP: &str = "0_install";
const UPDATE_ACTIONS_GROUP: &str = "0_update";
const ROW_HEIGHT: f32 = 72.;
const CATALOG_FOOTER_HEIGHT: f32 = 42.;

/// An action button of a row or of the extension editor.
pub(super) struct ButtonSpec {
    pub label: String,
    pub prominent: bool,
    pub command: &'static str,
    pub args: Vec<Value>,
    /// The dropdown of `ButtonWithDropDownExtensionAction`: its menu items, which run with the button's `args`.
    pub dropdown: Vec<MenuAction>,
}

impl Workbench {
    /// The Extensions view's title: "Extensions", or "Extensions: <view>" while one view shows.
    pub(super) fn extensions_title(&self) -> String {
        let container = crate::nls::localize_in(super::extensions_view::VIEWLET_ID, "Extensions");
        match self.extensions_viewlet.panes.as_slice() {
            [pane] if !cfg!(feature = "jde-ui") => format!("{container}: {}", crate::nls::localize_in(pane.descriptor.id, crate::nls::tr(pane.descriptor.title))),
            _ => container.into_owned(),
        }
    }

    /// The view's title actions: Refresh and the More Actions menu (extensions.contribution.ts `ViewContainerTitle`).
    pub(super) fn extensions_title_actions(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap(px(4.))
            .when(cfg!(feature = "jde-ui"), |bar| bar.child(self.extensions_filter_button(cx)))
            .child(self.search_action("refresh", "workbench.extensions.action.refreshExtension", true, cx))
            .child(self.icon("ellipsis", 22., 16., self.foreground_or("icon.foreground")).id("extensions-more").rounded(px(4.)).cursor_pointer().hover(|action| action.bg(self.color("toolbar.hoverBackground"))).on_mouse_down(
                MouseButton::Left,
                cx.listener(|workbench, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let anchor = gpui::Bounds::new(event.position, gpui::size(px(0.), px(0.)));
                    workbench.show_context_menu_actions(workbench.extensions_more_actions(), &Default::default(), anchor, Vec::new(), window, cx);
                }),
            ))
    }

    /// The `ViewContainerTitle` menu of extensions.contribution.ts, groups in their order.
    fn extensions_more_actions(&self) -> Vec<MenuAction> {
        let command = |id: &str, title: &str| MenuAction::Command { id: id.into(), title: title.into(), enabled: true, checked: false, alt: None };
        let auto_update_on = self.auto_update_on();
        vec![
            #[cfg(feature = "jde-ui")]
            command("jde.extensions.bookmarks", if crate::nls::is_russian() { "Сохранённые расширения" } else { "Saved Extensions" }),
            #[cfg(feature = "jde-ui")]
            MenuAction::Separator,
            command("workbench.extensions.action.checkForUpdates", crate::nls::tr("Check for Extension Updates")),
            match auto_update_on {
                true => command("workbench.extensions.action.disableAutoUpdate", crate::nls::tr("Disable Auto Update for All Extensions")),
                false => command("workbench.extensions.action.enableAutoUpdate", crate::nls::tr("Enable Auto Update for All Extensions")),
            },
            command("workbench.extensions.action.updateAllExtensions", crate::nls::tr("Update All Extensions")),
            MenuAction::Separator,
            command("workbench.extensions.action.enableAll", crate::nls::tr("Enable All Extensions")),
            command("workbench.extensions.action.disableAll", crate::nls::tr("Disable All Installed Extensions")),
            MenuAction::Command { id: "extension.bisect.start".into(), title: crate::nls::tr("Start Extension Bisect").into(), enabled: self.extensions_viewlet.bisect.is_none(), checked: false, alt: None },
            MenuAction::Separator,
            MenuAction::Submenu { title: crate::nls::tr("Views").into(), actions: Vec::new(), checked: false },
            MenuAction::Separator,
            command("workbench.extensions.action.installVSIX", crate::nls::tr("Install from VSIX...")),
            command(super::manage_stores::MANAGE_STORES, crate::nls::tr("Manage Stores...")),
        ]
        .into_iter()
        .filter(|action| !matches!(action, MenuAction::Submenu { actions, .. } if actions.is_empty()))
        .collect()
    }

    /// The viewlet's body: the search header, then the views as the panes of its `ViewPaneContainer`. A single view
    /// merges with the container (`mergeViewWithContainerWhenSingleView`): no header, always expanded.
    pub(super) fn extensions_view(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let panes = &self.extensions_viewlet.panes;
        let list_focused = self.extensions_viewlet.list_focus.is_focused(window);
        let body = div().id("extensions-panes").debug_selector(|| "extensions-panes".into()).track_focus(&self.extensions_viewlet.list_focus).flex_1().min_h_0().flex().flex_col();
        let body = match panes.as_slice() {
            [] => body,
            [pane] => body.children(self.extensions_pane_body(0, pane, list_focused, cx)),
            _ => {
                let view_panes = panes.iter().enumerate().map(|(index, pane)| ViewPane {
                    id: pane.descriptor.id,
                    title: crate::nls::tr(pane.descriptor.title).to_owned(),
                    description: None,
                    actions: self.extensions_pane_actions(pane, cx),
                    draws_more: false,
                    // extensionsViews.ts: `showActions: ViewPaneShowActions.Always`.
                    show_actions: true,
                    body: self.extensions_pane_body(index, pane, list_focused, cx).unwrap_or_else(|| div().into_any_element()),
                });
                let ids = self.panes(PaneContainer::Extensions).view.as_ref().expect("panes are laid out before they draw").ids().to_vec();
                let ordered = self.ordered_panes(&ids, view_panes.collect(), window, cx);
                body.child(self.pane_view_element(PaneContainer::Extensions, ordered, window, cx))
            }
        };
        let content = div().flex_1().min_h_0().flex().flex_col().child(self.extensions_search_header(window, cx)).child(body);
        content.when(cfg!(feature = "jde-ui"), |view| view.child(self.extensions_catalog_footer(cx)))
    }

    /// The view's `view/title` navigation actions (extensions.contribution.ts): Update All Extensions while there are
    /// updates (the `.disabled` item is `display: none`), Install and Configure for the workspace recommendations.
    fn extensions_pane_actions(&self, pane: &Pane, cx: &mut Context<Self>) -> Option<AnyElement> {
        match pane.descriptor.id {
            "workbench.views.extensions.searchOutdated" if !pane.extensions.is_empty() => {
                let command = "workbench.extensions.action.updateAllExtensions";
                // actionbar.css `.action-label` of an action without an icon: its title, 11px, 3px padding.
                let label = div().id(command).px(px(3.)).rounded(px(4.)).text_size(px(11.)).cursor_pointer().hover(|label| label.bg(self.color("toolbar.hoverBackground"))).child(crate::nls::tr("Update All Extensions")).on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    drop(workbench.execute_command(command, Vec::new(), window, cx));
                }));
                Some(div().flex().child(label).into_any_element())
            }
            "workbench.views.extensions.workspaceRecommendations" => {
                let install = self.search_action("cloud-download", "workbench.extensions.action.installWorkspaceRecommendedExtensions", true, cx);
                let configure = self.search_action("edit", "workbench.extensions.action.configureWorkspaceFolderRecommendedExtensions", true, cx);
                Some(div().flex().child(install).child(configure).into_any_element())
            }
            _ => None,
        }
    }

    /// The count badge after a view's header title, except Popular's (`hideBadge`).
    pub(super) fn extensions_view_badge(&self, id: &str) -> Option<Div> {
        let pane = self.extensions_viewlet.panes.iter().find(|pane| pane.descriptor.id == id)?;
        (id != "workbench.views.extensions.popular").then(|| self.count_badge(pane.extensions.len()))
    }

    fn extensions_filter_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.icon("filter", 22., 16., self.foreground_or("icon.foreground")).id("extensions-filter").relative().child(self.hover_target("catalog-filter-hover", HoverContent::Text(if crate::nls::is_russian() { "Фильтры" } else { "Filters" }.into()), HoverOptions::action_item())).rounded(px(6.)).cursor_pointer().hover(|action| action.bg(self.color("toolbar.hoverBackground"))).on_mouse_down(
            MouseButton::Left,
            cx.listener(|workbench, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let anchor = gpui::Bounds::new(event.position, gpui::size(px(0.), px(0.)));
                let actions = extensions_filter_actions(&workbench.stores);
                workbench.show_context_menu_actions(actions, &Default::default(), anchor, Vec::new(), window, cx);
            }),
        )
    }

    fn extensions_catalog_width(&self) -> f32 {
        let part = self.container_location(super::extensions_view::VIEWLET_ID);
        self.part_grid.grid.as_ref().and_then(|grid| grid.part_bounds(part)).map_or(250., |bounds| bounds[2])
    }

    /// Keep a typed filter, the command palette and a click on the segments in sync through the actual panes.
    fn extensions_catalog_segments(&self, cx: &mut Context<Self>) -> Div {
        let width = self.extensions_catalog_width();
        let ru = crate::nls::is_russian();
        let icons_only = width < if ru { 224. } else { 185. };
        let active = match self.extensions_viewlet.panes.first().map(|pane| pane.descriptor.id) {
            Some("workbench.views.extensions.searchInstalled") => 1,
            Some("workbench.views.extensions.searchOutdated" | "workbench.views.extensions.searchRecentlyUpdated") => 2,
            _ => 0,
        };
        let foreground = self.foreground_or("sideBar.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let hover = self.color("toolbar.hoverBackground");
        let sections = [
            ("workbench.extensions.action.clearExtensionsSearchResults", "All", "Все", "extensions"),
            ("workbench.extensions.action.installedExtensions", "Installed", "Установленные", "package"),
            ("workbench.extensions.action.extensionUpdates", "Updates", "Обновления", "sync"),
        ];
        let buttons = sections.into_iter().enumerate().map(|(index, (command, en, localized, icon))| {
            let selected = active == index;
            let title = if ru { localized } else { en };
            let color = if selected { foreground } else { muted };
            div()
                .id(("catalog-section", index))
                .debug_selector(move || command.into())
                .relative().h_full().flex().flex_grow(1.).min_w_0().items_center().justify_center()
                .rounded(px(8.)).text_color(color).font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .cursor_pointer()
                .when(selected, |button| button.bg(foreground.opacity(0.13)).when_some(self.theme.color("contrastBorder"), |button, border| button.border_1().border_color(border)))
                .when(!selected, |button| button.hover(|button| button.bg(hover).text_color(foreground)))
                .when(icons_only, |button| button.child(self.icon(icon, 22., 16., color)))
                .when(!icons_only, |button| button.child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title)))
                .child(self.hover_target(("catalog-section-label", index), HoverContent::Text(title.into()), HoverOptions::action_item()))
                .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    drop(workbench.execute_command(command, Vec::new(), window, cx));
                }))
        });
        div().w_full().h(px(32.)).flex_none().flex().items_center().p(px(3.)).gap(px(2.)).rounded(px(11.))
            .bg(self.color("input.background")).text_size(px(if ru && width < 257. { 11. } else if width < 285. { 12. } else { 13. })).children(buttons)
    }

    fn extensions_catalog_footer(&self, cx: &mut Context<Self>) -> Div {
        let width = self.extensions_catalog_width();
        let ru = crate::nls::is_russian();
        let remaining = if cfg!(all(feature = "jde-ui", target_os = "macos")) { width - 90. } else { width };
        let actions = [
            #[cfg(all(feature = "jde-ui", target_os = "macos"))]
            ("jde.modules.manage", "package", if ru { "Модули" } else { "Modules" }, width >= 190.),
            ("jde.extensions.collections", "extensions", if ru { "Наборы" } else { "Collections" }, remaining >= 206.),
            ("jde.extensions.quickSearch", "search", if ru { "Быстрый поиск" } else { "Quick Search" }, remaining >= 245.),
            ("workbench.extensions.action.installVSIX", "archive", "VSIX", remaining >= 236.),
        ];
        let color = self.foreground_or("textLink.foreground");
        let hover = self.color("toolbar.hoverBackground");
        let buttons = actions.into_iter().map(|(command, icon, label, show_label)| {
            let title = if label == "VSIX" { crate::nls::tr("Install from VSIX...") } else { label };
            let label = if command == "jde.extensions.collections" && !ru && remaining < 345. {
                "Sets"
            } else if command == "jde.extensions.quickSearch" && remaining < 335. {
                if ru { "Поиск" } else { "Search" }
            } else {
                label
            };
            div().id(command).debug_selector(move || command.into()).relative().flex().items_center().justify_center().gap(px(5.))
                .h(px(30.)).min_w_0().px(px(6.)).text_color(color).rounded(px(9.)).cursor_pointer().hover(|button| button.bg(hover))
                .child(self.icon(icon, 16., 15., color).flex_none())
                .when(show_label, |button| button.child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label)))
                .child(self.action_hover(title, command, HoverOptions::action_item()))
                .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    drop(workbench.execute_command(command, Vec::new(), window, cx));
                }))
        });
        div().w_full().h(px(CATALOG_FOOTER_HEIGHT)).flex_none().flex().justify_between().items_center()
            .px(px(8.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).children(buttons)
    }

    fn extensions_search_header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let catalog = cfg!(feature = "jde-ui");
        let viewlet = &self.extensions_viewlet;
        let focused = viewlet.search_focus.is_focused(window);
        let border = if focused { self.color("focusBorder") } else { self.theme.color("input.border").unwrap_or(self.color("input.background")) };
        let prompt = match (catalog, crate::nls::is_russian()) {
            (false, _) => crate::nls::tr("Search Extensions in Marketplace"),
            (true, true) => "Найти расширение",
            (true, false) => "Find an extension",
        };
        let placeholder = Some(prompt.to_owned());
        let has_value = !viewlet.search.value.is_empty();
        let input = div()
            .relative().w_full().h(px(if catalog { 36. } else { 28. })).flex_none()
            .flex().items_center().pl(px(if catalog { 10. } else { 6. })).pr(px(if catalog { 6. } else { 2. }))
            .border_1().rounded(px(if catalog { 11. } else { 4. })).bg(self.color("input.background"))
            .border_color(border).text_color(self.foreground_or("input.foreground"))
            .when(catalog, |input| input.child(self.icon("search", 17., 15., self.foreground_or("descriptionForeground")).mr(px(8.)).flex_none()))
            .child(div().flex_1().min_w_0().h_full().flex().items_center().child(self.input_text(InputId::ExtensionsSearch, InputLook { password: false, placeholder, focused }, cx)))
            .when(has_value || !catalog, |input| input.child(self.search_action("clear-all", "workbench.extensions.action.clearExtensionsSearchResults", has_value, cx)))
            .when(!catalog, |input| input.child(self.extensions_filter_button(cx)));
        let height = if catalog { SEARCH_HEADER_HEIGHT - CATALOG_FOOTER_HEIGHT } else { SEARCH_HEADER_HEIGHT };
        div().h(px(height)).flex_none().flex().flex_col().py(px(4.)).px(px(8.)).gap(px(8.)).child(input)
            .when(catalog, |header| header.child(self.extensions_catalog_segments(cx)))
    }

    /// A view's body: a row per store that failed, then its list, its message or nothing while it loads.
    fn extensions_pane_body(&self, index: usize, pane: &Pane, list_focused: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content = match () {
            _ if !pane.extensions.is_empty() => Some(self.extensions_list(index, pane, list_focused, cx)),
            _ if pane.loading => None,
            _ => pane.message.as_ref().map(|(_, message)| {
                let manage = pane.no_stores.then(|| self.text_link("manage-stores", crate::nls::tr("Manage Stores"), cx.listener(|workbench, _: &ClickEvent, window, cx| drop(workbench.execute_command(super::manage_stores::MANAGE_STORES, Vec::new(), window, cx)))));
                div().flex_1().child(self.pane_message_line().child(message.clone()).children(manage.map(|link| link.ml(px(4.))))).into_any_element()
            }),
        };
        if !pane.stores.iter().any(|paging| paging.error.is_some()) {
            return content;
        }
        let mut body = div().flex_1().min_h_0().flex().flex_col();
        for paging in pane.stores.iter().filter(|paging| paging.error.is_some()) {
            let store = &paging.store;
            let retry = {
                let store = store.clone();
                self.text_link(gpui::SharedString::from(format!("retry-store-{store}")), crate::nls::tr("Retry"), cx.listener(move |workbench, _: &ClickEvent, _, cx| workbench.retry_store(index, &store, cx)))
            };
            let name = self.stores.get(store).map_or(store.as_str(), |store| store.name.as_str());
            body = body.child(self.pane_message_line().flex_none().child(crate::nls::tr("{0}: couldn't connect.").replace("{0}", name)).child(retry.ml(px(4.))));
        }
        Some(body.children(content).into_any_element())
    }

    /// A line of a view's message (extensionsViews.ts `.message`).
    fn pane_message_line(&self) -> Div {
        div().pt(px(5.)).pr(px(9.)).pb(px(5.)).pl(px(20.)).flex().cursor_default().text_color(self.foreground_or("sideBar.foreground"))
    }

    /// A link of a view's message, in `textLink.foreground`.
    fn text_link(&self, id: impl Into<gpui::ElementId>, label: &str, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static) -> Stateful<Div> {
        let hover = self.color("textLink.activeForeground");
        div().id(id).cursor_pointer().text_color(self.color("textLink.foreground")).hover(move |link| link.text_color(hover)).child(label.to_owned()).on_click(on_click)
    }

    /// countBadge.ts under Modern UI (padding.css, roundedCorners.css, fontRamp.css): 19px circle, 10px text.
    fn count_badge(&self, count: usize) -> Div {
        div()
            .ml(px(4.))
            .mr(px(6.))
            .min_w(px(19.))
            .h(px(19.))
            .px(px(6.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.))
            .bg(self.color("badge.background"))
            .text_color(self.color("badge.foreground"))
            .when_some(self.theme.color("contrastBorder"), |badge, border| badge.border_1().border_color(border))
            .child(count.to_string())
    }

    fn extensions_list(&self, index: usize, pane: &Pane, list_focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let count = pane.extensions.len();
        let list = uniform_list(
            ("extensions-list", index),
            count,
            cx.processor(move |workbench, range: std::ops::Range<usize>, window, cx| {
                let end = range.end;
                let view = window.current_view();
                let rows: Vec<AnyElement> = range.map(|row| workbench.extension_row(index, row, list_focused, view, cx)).collect();
                if end + 5 >= workbench.extensions_viewlet.panes[index].extensions.len() {
                    workbench.load_next_extensions_page(index, cx);
                }
                rows
            }),
        )
        .track_scroll(&pane.scroll)
        .size_full();
        let handle = pane.scroll.0.borrow().base_handle.clone();
        div().relative().flex_1().min_h_0().child(list).child(self.scrollable_layer(pane.descriptor.id, &handle, cx)).into_any_element()
    }

    /// extensionsList.ts `Renderer`: the row of one extension.
    fn extension_row(&mut self, pane_index: usize, row: usize, list_focused: bool, view: gpui::EntityId, cx: &mut Context<Self>) -> AnyElement {
        let extension = self.extensions_viewlet.panes[pane_index].extensions[row].clone();
        let icon_url = extension.gallery.as_ref().and_then(|gallery| gallery.icon.as_ref()).map(|icon| icon.uri.clone());
        if let (None, Some(url)) = (extension_local_icon(&extension), &icon_url) {
            self.request_extension_icon(url, view, cx);
        }
        let key = (pane_index, row);
        let viewlet = &self.extensions_viewlet;
        let is_focused = viewlet.focused == Some(key);
        let is_selected = viewlet.selected == Some(key);
        let (selection, selection_foreground) = match list_focused {
            true => (self.color("list.activeSelectionBackground"), self.theme.color("list.activeSelectionForeground")),
            false => (self.color("list.inactiveSelectionBackground"), self.theme.color("list.inactiveSelectionForeground")),
        };
        // `.context-menu-visible .monaco-list.last-focused`: the list's context menu keeps the focused row outlined.
        let outlined = list_focused || self.context_menu.as_ref().is_some_and(|menu| menu.focus_to_return.as_ref() == Some(&self.extensions_viewlet.list_focus));
        let focus_outline = self.theme.color("list.focusOutline").or(self.theme.color("focusBorder")).filter(|_| outlined && is_focused);
        let disabled = extension.state == ExtensionState::Installed && !extension.enablement.is_enabled();
        let catalog = cfg!(feature = "jde-ui");
        let (selection, selection_foreground) = if catalog && !self.theme.kind.is_high_contrast() {
            let accent = self.foreground_or("textLink.foreground");
            (accent.opacity(0.13), Some(accent))
        } else {
            (selection, selection_foreground)
        };
        let radius = if catalog { 14. } else { 4. };
        let bookmark = self.pre_release_bookmark(&extension);
        let row_element = div()
            .id(("extension-row", pane_index * 100_000 + row))
            .debug_selector(move || format!("catalog-row-{pane_index}-{row}"))
            .cursor_pointer()
            .relative()
            .size_full()
            .pl(px(if catalog { 9. } else { 16. }))
            .flex()
            .rounded(px(radius))
            .when(disabled && !is_selected, |row| row.text_color(self.color("disabledForeground")))
            .when(!is_focused && !is_selected, |row| row.hover(|row| row.bg(self.color("list.hoverBackground"))))
            .when(is_focused && !is_selected && list_focused, |row| row.when_some(self.theme.color("list.focusBackground"), |row, color| row.bg(color)))
            .when(is_selected, |row| row.bg(selection).when_some(selection_foreground, |row, color| row.text_color(color)))
            .when_some(focus_outline, |row, color| row.child(div().absolute().inset_0().rounded(px(radius)).border_1().border_color(color)))
            .child(self.extension_row_content(&extension, disabled, is_selected, cx))
            .children(bookmark.map(|bookmark| bookmark.absolute().top_0().left_0()))
            .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                workbench.extensions_viewlet.focused = Some(key);
                workbench.extensions_viewlet.selected = Some(key);
                window.focus(&workbench.extensions_viewlet.list_focus.clone(), cx);
                if let Some(extension) = workbench.extensions_viewlet.panes.get(key.0).and_then(|pane| pane.extensions.get(key.1)).cloned() {
                    workbench.open_extension_editor(extension, true, window, cx);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |workbench, event: &MouseDownEvent, window, cx| {
                    workbench.extensions_viewlet.focused = Some(key);
                    window.focus(&workbench.extensions_viewlet.list_focus.clone(), cx);
                    let Some(extension) = workbench.extensions_viewlet.panes.get(key.0).and_then(|pane| pane.extensions.get(key.1)).cloned() else { return };
                    workbench.show_manage_extension_menu(extension, false, event.position, window, cx);
                }),
            );
        div().w_full().h(px(ROW_HEIGHT)).px(px(if catalog { 8. } else { self.pane_row_inset() })).when(catalog, |row| row.py(px(2.))).flex().child(row_element).into_any_element()
    }

    fn extension_row_content(&self, extension: &Extension, disabled: bool, is_selected: bool, cx: &mut Context<Self>) -> Div {
        #[cfg(feature = "jde-ui")]
        {
            let muted = self.foreground_or(if disabled { "disabledForeground" } else { "descriptionForeground" });
            let title = extension.display_name();
            let summary = extension.description();
            let tooltip = if summary.is_empty() { title.to_owned() } else { format!("{title}\n{summary}") };
            let name = div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).line_height(px(21.))
                .overflow_hidden().whitespace_nowrap().text_ellipsis().child(title.to_owned());
            let publisher = div().min_w_0().text_size(px(12.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(row_publisher(&self.stores, extension));
            let stats = self.activation_time(extension).or_else(|| self.rating_small(extension)).or_else(|| self.install_count_small(extension));
            let metadata = div().flex().items_center().overflow_hidden().gap(px(7.)).h(px(19.)).text_color(muted)
                .child(publisher).children(stats.map(|stat| stat.flex_none().text_size(px(12.))));
            let labels = div().relative().flex_1().min_w_0().flex().flex_col().justify_center().gap(px(3.))
                .child(name).child(metadata)
                .child(self.hover_target("catalog-summary", HoverContent::Text(tooltip), HoverOptions::action_item()));
            div().size_full().min_w_0().flex().items_center().pr(px(10.))
                .child(div().flex_none().mr(px(10.)).when(disabled, |icon| icon.opacity(0.5)).child(self.jde_extension_icon(extension, 42.)))
                .child(labels)
                .child(self.extension_actions(extension, is_selected, cx))
        }
        #[cfg(not(feature = "jde-ui"))]
        {
            let description_color = if is_selected || self.theme.kind.is_high_contrast() { None } else { Some(self.color("descriptionForeground")) };
            let mut header = div().h(px(20.)).flex().items_center().pr(px(10.)).overflow_hidden().child(
                div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(extension.display_name().to_owned()),
            );
            if extension.state == ExtensionState::Uninstalled {
                header = header.children(self.install_count_small(extension)).children(self.rating_small(extension));
            }
            header = header.children(self.activation_time(extension));
            let description = match extension.gallery.as_ref().filter(|gallery| !gallery.localized_languages.is_empty()) {
                Some(gallery) => gallery.localized_languages.iter().map(|name| capitalize(name)).collect::<Vec<_>>().join(", "),
                None => extension.description().to_owned(),
            };
            // extension.css: the description's `line-height: normal` is 15px at 13px, and the footer's 24px height leaves out its 2px padding (content-box).
            let description = div().pr(px(8.)).line_height(px(15.)).overflow_hidden().whitespace_nowrap().text_ellipsis().when_some(description_color, |text, color| text.text_color(color)).child(description);
            let publisher = div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(!is_selected, |text| text.text_color(if disabled { self.color("disabledForeground") } else { self.color("descriptionForeground") }))
                .child(row_publisher(&self.stores, extension));
            let footer = div().h(px(26.)).pt(px(2.)).pr(px(2.)).flex().items_center().justify_end().overflow_hidden().child(publisher).child(self.extension_actions(extension, is_selected, cx));
            let icon = self.extension_icon(extension, 36.).mr(px(16.));
            div().size_full().flex()
                .child(div().flex().items_center().child(icon.when(disabled, |icon| icon.opacity(0.5))))
                .child(div().flex_1().min_w_0().flex().flex_col().justify_center().overflow_hidden().child(header).child(description).child(footer))
        }
    }

    /// `ExtensionIconWidget`: the installed icon, else the gallery's, else the default codicon.
    pub(super) fn extension_icon(&self, extension: &Extension, size: f32) -> Div {
        let frame = div().size(px(size)).flex_none().flex().items_center().justify_center();
        if let Some(path) = extension_local_icon(extension) {
            return frame.child(img(path).size(px(size)).rounded(px(2.)));
        }
        let url = extension.gallery.as_ref().and_then(|gallery| gallery.icon.as_ref()).map(|icon| icon.uri.as_str());
        if let Some(Some(image)) = url.and_then(|url| self.extensions_viewlet.icons.get(url)) {
            return frame.child(img(image.clone()).size(px(size)).rounded(px(2.)));
        }
        // extensionsWorkbenchService.ts `defaultIconUrl` for themes and languages, else the extensions codicon.
        let manifest = extension.local.as_ref().map(|local| &local.description);
        let default = manifest.and_then(|manifest| {
            let media = self.app_root.join("src/vs/workbench/contrib/extensions/browser/media");
            let contributes = &manifest["contributes"];
            match () {
                _ if !extension.is_builtin() => None,
                _ if contributes["themes"].as_array().is_some_and(|themes| !themes.is_empty()) => Some(media.join("theme-icon.png")),
                _ if contributes["grammars"].as_array().is_some_and(|grammars| !grammars.is_empty()) => Some(media.join("language-icon.svg")),
                _ => None,
            }
        });
        match default {
            Some(path) => frame.child(img(path).size(px(size))),
            None => frame.child(self.icon("extensions", size, size, self.foreground_or("icon.foreground"))),
        }
    }

    /// `PreReleaseBookmarkWidget`: a 16px corner mark with the versions codicon.
    fn pre_release_bookmark(&self, extension: &Extension) -> Option<Div> {
        let shown = match extension.state {
            ExtensionState::Installed => extension.pre_release(),
            _ => extension.gallery.as_ref().is_some_and(|gallery| gallery.has_pre_release_version),
        };
        if !shown {
            return None;
        }
        let high_contrast = self.theme.kind.is_high_contrast();
        let (background, foreground) = match high_contrast {
            true => (self.color("editor.background"), self.color("contrastBorder")),
            false => (self.color("extensionIcon.preReleaseForeground"), gpui::rgb(0xffffff)),
        };
        Some(
            div()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_tl(px(4.))
                .rounded_br(px(4.))
                .bg(background)
                .when(high_contrast, |mark| mark.border_1().border_color(foreground))
                .child(self.icon("versions", 12., 12., foreground)),
        )
    }

    /// `InstallCountWidget` small: the cloud-download codicon and 9.4M, 36K or the count.
    pub(super) fn install_count_small(&self, extension: &Extension) -> Option<Div> {
        let count = extension.install_count().filter(|count| *count > 0.)?;
        let label = match count {
            count if count > 1_000_000. && crate::nls::is_russian() => format!("{} млн", (count / 100_000.).floor() / 10.).replace('.', ","),
            count if count > 1000. && crate::nls::is_russian() => format!("{} тыс.", (count / 1000.).floor()),
            count if count > 1_000_000. => format!("{}M", (count / 100_000.).floor() / 10.),
            count if count > 1000. => format!("{}K", (count / 1000.).floor()),
            count => format!("{count}"),
        };
        let foreground = self.foreground_or("sideBar.foreground");
        Some(div().ml_auto().mr(px(6.)).flex().items_center().text_size(px(11.)).child(self.icon("cloud-download", 16., 16., foreground).mr(px(2.))).child(label))
    }

    /// `ExtensionRuntimeStatusWidget`: the history codicon and the activation time of an activated extension.
    fn activation_time(&self, extension: &Extension) -> Option<Div> {
        let activation = crate::perf::activation(&extension.identifier().id)?;
        let foreground = self.foreground_or("sideBar.foreground");
        let unit = if crate::nls::is_russian() { " мс" } else { "ms" };
        let time = format!("{}{unit}", activation.code_loading + activation.activate_call);
        let selector = format!("activation-time {} {time}", extension.identifier().id);
        Some(div().debug_selector(move || selector).ml(px(2.)).flex().items_center().text_size(px(11.)).child(self.icon("history", 16., 16., foreground).mr(px(2.))).child(time))
    }

    /// A compact star rating with one decimal place in the catalog and half stars in the legacy list.
    fn rating_small(&self, extension: &Extension) -> Option<Div> {
        let rating = extension.rating()?;
        if extension.rating_count().unwrap_or(0.) == 0. {
            return None;
        }
        let rating = if cfg!(feature = "jde-ui") { format!("{rating:.1}") } else { ((rating * 2.).round() / 2.).to_string() };
        let rating = if crate::nls::is_russian() { rating.replace('.', ",") } else { rating };
        let star = self.color("extensionIcon.starForeground");
        Some(div().flex().items_center().text_size(px(10.4)).child(self.icon("star-full", 16., 16., star).mr(px(2.))).child(rating))
    }

    /// The row's action bar: status labels, Update, the install dropdown, Installing, and the
    /// Manage gear (extensionsList.ts `actions`).
    fn extension_actions(&self, extension: &Extension, selected: bool, cx: &mut Context<Self>) -> Div {
        let mut bar = div().flex().items_center().flex_none();
        for button in self.extension_buttons(extension, false) {
            bar = bar.child(self.extension_action_button(button, 16., cfg!(feature = "jde-ui").then_some(selected), cx).ml(px(6.)));
        }
        if extension.state == ExtensionState::Installed {
            let id = extension.identifier().id;
            let catalog = cfg!(feature = "jde-ui");
            let gear = self
                .icon("gear", if catalog { 28. } else { 20. }, 16., self.foreground_or("icon.foreground"))
                .id(gpui::SharedString::from(format!("manage-{id}")))
                .ml(px(6.))
                .rounded(px(if catalog { 9. } else { 4. }))
                .when(catalog, |gear| gear.relative().child(self.hover_target("manage-extension", HoverContent::Text(crate::nls::tr("Manage").into()), HoverOptions::action_item())))
                .cursor_pointer()
                .hover(|gear| gear.bg(self.color("toolbar.hoverBackground")))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |workbench, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let Some(extension) = workbench.find_extension(&id) else { return };
                        workbench.show_manage_extension_menu(extension, false, event.position, window, cx);
                    }),
                );
            bar = bar.child(gear);
        }
        bar
    }

    /// The label buttons an extension shows in its current state, primary first.
    pub(super) fn extension_buttons(&self, extension: &Extension, in_editor: bool) -> Vec<ButtonSpec> {
        let id = extension.identifier().id;
        let button = |label: &str, prominent: bool, command: &'static str, args: Vec<Value>| ButtonSpec { label: label.into(), prominent, command, args, dropdown: Vec::new() };
        let mut buttons = Vec::new();
        match extension.state {
            ExtensionState::Uninstalled => {
                let has_pre_release = extension.gallery.as_ref().is_some_and(|gallery| gallery.has_pre_release_version);
                buttons.push(install_dropdown(id, has_pre_release, extension.store()));
            }
            ExtensionState::Installing => buttons.push(button(crate::nls::tr("Installing"), false, "", Vec::new())),
            ExtensionState::Uninstalling => buttons.push(button(crate::nls::tr("Uninstalling"), false, "", Vec::new())),
            ExtensionState::Installed => {
                if extension.restart_required && !extension.is_builtin() {
                    buttons.push(button(crate::nls::tr("Restart Extensions"), true, "workbench.action.restartExtensionHost", Vec::new()));
                }
                if extension.outdated() && extension.enablement.is_enabled() {
                    let label = if in_editor { crate::nls::tr("Update to v{0}").replace("{0}", extension.latest_version()) } else { crate::nls::tr("Update").into() };
                    buttons.push(ButtonSpec { label, prominent: true, command: "extensions.update", args: vec![json!(id)], dropdown: Vec::new() });
                }
                if in_editor {
                    buttons.extend(self.enablement_buttons(extension));
                    if !extension.is_builtin() {
                        buttons.push(button(crate::nls::tr("Uninstall"), false, "extensions.uninstall", vec![json!(id)]));
                    }
                }
            }
        }
        buttons
    }

    /// The editor's Enable and Disable dropdown buttons (`EnableDropDownAction`, `DisableDropDownAction`).
    fn enablement_buttons(&self, extension: &Extension) -> Vec<ButtonSpec> {
        let id = json!(extension.identifier().id);
        let has_workspace = self.folder.is_some();
        let command = |command: &str, title: &str| MenuAction::Command { id: command.into(), title: title.into(), enabled: true, checked: false, alt: None };
        match extension.enablement {
            EnablementState::DisabledGlobally | EnablementState::DisabledWorkspace => {
                let mut dropdown = Vec::new();
                if has_workspace {
                    dropdown.push(command("extensions.enableForWorkspace", crate::nls::tr("Enable (Workspace)")));
                }
                vec![ButtonSpec { label: crate::nls::tr("Enable").into(), prominent: false, command: "extensions.enableGlobally", args: vec![id], dropdown }]
            }
            EnablementState::EnabledGlobally | EnablementState::EnabledWorkspace if !extension.is_language_pack() => {
                let mut dropdown = Vec::new();
                if has_workspace {
                    dropdown.push(command("extensions.disableForWorkspace", crate::nls::tr("Disable (Workspace)")));
                }
                vec![ButtonSpec { label: crate::nls::tr("Disable").into(), prominent: false, command: "extensions.disableGlobally", args: vec![id], dropdown }]
            }
            _ => Vec::new(),
        }
    }

    /// actionbar.css `.action-label` 11px text; extensionActions.css `.extension-action.label` 5px padding, 14px line
    /// (16px in list rows, extension.css), extensionButton colors; a dropdown half after a separator.
    pub(super) fn extension_button(&self, button: ButtonSpec, line_height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        self.extension_action_button(button, line_height, None, cx)
    }

    /// Narrow rows keep the primary action. Pre-release choices remain in the inspector and context menu.
    fn extension_action_button(&self, button: ButtonSpec, line_height: f32, row: Option<bool>, cx: &mut Context<Self>) -> Stateful<Div> {
        let page = cfg!(feature = "jde-ui") && line_height >= 34.;
        let accent = self.foreground_or("textLink.foreground");
        let (background, foreground, hover) = match button.prominent {
            _ if row == Some(true) => (self.theme.color("button.background"), self.foreground_or("button.foreground"), self.theme.color("button.hoverBackground")),
            _ if row.is_some() => (Some(accent.opacity(0.09)), accent, Some(accent.opacity(0.2))),
            _ if page && button.command == "extensions.uninstall" => (self.theme.color("button.secondaryBackground"), self.foreground_or("button.secondaryForeground"), self.theme.color("button.secondaryHoverBackground")),
            _ if page => (self.theme.color("button.background"), self.foreground_or("button.foreground"), self.theme.color("button.hoverBackground")),
            true => (self.theme.color("extensionButton.prominentBackground"), self.foreground_or("extensionButton.prominentForeground"), self.theme.color("extensionButton.prominentHoverBackground")),
            false => (self.theme.color("extensionButton.background"), self.foreground_or("extensionButton.foreground"), self.theme.color("extensionButton.hoverBackground")),
        };
        let border = self.theme.color("extensionButton.border");
        let enabled = !button.command.is_empty();
        let has_dropdown = !button.dropdown.is_empty() && (row.is_none() || self.extensions_catalog_width() >= 320.);
        let command = button.command;
        let args = button.args.clone();
        let label = div()
            .id(gpui::SharedString::from(format!("extension-button-{}-{}", button.label, args.first().and_then(Value::as_str).unwrap_or_default())))
            .px(px(5.))
            .text_size(px(11.))
            .line_height(px(line_height))
            .whitespace_nowrap()
            .max_w(px(150.))
            .when(page, |label| label.text_size(px(14.)).px(px(13.)).max_w(px(250.)))
            .overflow_hidden()
            .text_ellipsis()
            .when(enabled, |label| label.cursor_pointer().when_some(hover, |label, hover| label.hover(move |label| label.bg(hover))))
            .when(row.is_none(), |label| label.child(button.label.clone()))
            .when(row.is_some(), |label| {
                let icon = match command {
                    "extensions.install" | "extensions.installPreRelease" => "add",
                    "workbench.action.restartExtensionHost" => "refresh",
                    "extensions.update" => "sync",
                    _ => "loading",
                };
                label.relative().size(px(28.)).px(px(0.)).flex().items_center().justify_center()
                    .child(self.icon(icon, 18., 16., foreground))
                    .child(self.hover_target("catalog-action", HoverContent::Text(button.label.clone()), HoverOptions::action_item()))
            })
            .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if !command.is_empty() {
                    drop(workbench.execute_command(command, args.clone(), window, cx));
                }
            }));
        let mut container = div()
            .id(gpui::SharedString::from(format!("extension-action-{}-{}", button.label, button.args.first().and_then(Value::as_str).unwrap_or_default())))
            .flex()
            .items_center()
            .rounded(px(if page || row.is_some() { 10. } else { 4. }))
            .overflow_hidden()
            .text_color(foreground)
            .when_some(background, |button, background| button.bg(background))
            .border_1()
            .border_color(border.unwrap_or(gpui::transparent_black().into()))
            .when(page || row.is_some(), |button| button.border_color(gpui::transparent_black()))
            .child(label);
        if has_dropdown {
            let separator = self.theme.color("extensionButton.separator").unwrap_or(foreground);
            let dropdown = button.dropdown;
            let args = button.args;
            container = container.child(div().w(px(1.)).h(px(10.)).bg(separator)).child(
                self.icon("chevron-down", if page { 30. } else { 18. }, 16., foreground).id("extension-dropdown").cursor_pointer().when_some(hover, |icon, hover| icon.hover(move |icon| icon.bg(hover))).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |workbench, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let anchor = gpui::Bounds::new(event.position, gpui::size(px(0.), px(0.)));
                        workbench.show_context_menu_actions(dropdown.clone(), &Default::default(), anchor, args.clone(), window, cx);
                    }),
                ),
            );
        }
        container
    }

    /// `ManageExtensionAction`: enablement, auto update, install and uninstall, then the extension context menu; its
    /// Install asks the store of the extension it was opened on.
    pub(super) fn show_manage_extension_menu(&mut self, extension: Extension, in_editor: bool, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.extensions_viewlet.menu_store = extension.store().map(|store| (extension.identifier().id, store.to_owned()));
        let actions = self.manage_extension_actions(&extension, in_editor, window);
        let anchor = gpui::Bounds::new(position, gpui::size(px(0.), px(0.)));
        self.show_context_menu_actions(actions, &Default::default(), anchor, vec![json!(extension.identifier().id)], window, cx);
    }

    /// extensionsActions.ts `getContextMenuActionsGroups`: the keys `MenuId.ExtensionContext` is read with, those the
    /// port can tell.
    fn extension_context(&self, extension: &Extension, in_editor: bool, window: &Window) -> std::collections::HashMap<String, Value> {
        let manifest = extension.local.as_ref().map(|local| &local.description["contributes"]);
        let contributes = |key: &str| manifest.is_some_and(|contributes| !contributes[key].is_null());
        let status = match extension.state {
            ExtensionState::Installing => "installing",
            ExtensionState::Installed => "installed",
            ExtensionState::Uninstalling => "uninstalling",
            ExtensionState::Uninstalled => "uninstalled",
        };
        let mut context = self.key_context(window);
        let id = extension.identifier().id;
        let has_themes = |theme_type| !self.extension_themes(theme_type, &id).is_empty();
        context.insert("inExtensionEditor".into(), json!(in_editor));
        context.insert("extensionHasColorThemes".into(), json!(has_themes(ThemeType::Color)));
        context.insert("extensionHasFileIconThemes".into(), json!(has_themes(ThemeType::FileIcon)));
        context.insert("extensionHasProductIconThemes".into(), json!(has_themes(ThemeType::ProductIcon)));
        context.insert("extension".into(), json!(id));
        context.insert("isBuiltinExtension".into(), json!(extension.is_builtin()));
        context.insert("isGalleryExtension".into(), json!(extension.identifier().uuid.is_some()));
        // The port has no `extensions.allowed` policy nor a malicious or deprecated list, so every extension is allowed.
        context.insert("isExtensionAllowed".into(), json!(true));
        context.insert("isPreReleaseExtensionAllowed".into(), json!(true));
        context.insert("extensionDisallowInstall".into(), json!(false));
        context.insert("isWorkspaceScopedExtension".into(), json!(false));
        if let Some(local) = &extension.local {
            context.insert("extensionSource".into(), local.description["__metadata"]["source"].clone());
            context.insert("isDefaultApplicationScopedExtension".into(), json!(extension.is_language_pack()));
            context.insert("isApplicationScopedExtension".into(), json!(local.description["isApplicationScoped"] == true));
        }
        // extensionGalleryManifestService.ts: the signing capability of the extension's store.
        let signing = extension.store().and_then(|store| self.stores.get(store)).and_then(exthost::stores::Store::signing);
        context.insert("galleryAllPublicRepositorySigned".into(), json!(signing.is_some_and(|signing| signing.all_public_repository_signed)));
        context.insert("galleryAllPrivateRepositorySigned".into(), json!(signing.is_some_and(|signing| signing.all_private_repository_signed)));
        context.insert("extensionIsUnsigned".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| !gallery.is_signed)));
        context.insert("extensionIsPrivate".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| gallery.private)));
        let local_has_pre_release = extension.local.as_ref().is_some_and(|local| local.description["__metadata"]["hasPreReleaseVersion"] == true);
        context.insert("extensionHasPreReleaseVersion".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| gallery.has_pre_release_version) || local_has_pre_release));
        // Workspace recommendations are the only recommendations the port has (`getAllRecommendationsWithReason`).
        let lower = id.to_lowercase();
        let workspace_recommended = self.workspace_recommendations().contains(&lower);
        context.insert("isExtensionRecommended".into(), json!(workspace_recommended));
        context.insert("isExtensionWorkspaceRecommended".into(), json!(workspace_recommended));
        let ignored = crate::extension_recommendations::parse_ignored(self.profile_storage.lock().unwrap().get(crate::extension_recommendations::IGNORED_RECOMMENDATIONS_KEY));
        context.insert("isUserIgnoredRecommendation".into(), json!(ignored.contains(&lower)));
        context.insert("installedExtensionIsOptedToPreRelease".into(), json!(extension.local.is_some() && extension.pre_release()));
        context.insert("galleryExtensionIsPreReleaseVersion".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| gallery.is_pre_release_version)));
        context.insert("galleryExtensionHasPreReleaseVersion".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| gallery.has_pre_release_version)));
        // extensionsActions.ts `getContextMenuActionsGroups`: `extension.url`, the gallery's `detailsLink`.
        context.insert("extensionHasGalleryLink".into(), json!(extension.gallery.as_ref().is_some_and(|gallery| !gallery.detail_link.is_empty())));
        context.insert("extensionHasConfiguration".into(), json!(contributes("configuration")));
        context.insert("extensionHasKeybindings".into(), json!(contributes("keybindings")));
        context.insert("extensionHasCommands".into(), json!(contributes("commands")));
        context.insert("isExtensionEnabled".into(), json!(extension.enablement.is_enabled()));
        context.insert("extensionStatus".into(), json!(status));
        context
    }

    pub(super) fn manage_extension_actions(&self, extension: &Extension, in_editor: bool, window: &Window) -> Vec<MenuAction> {
        let command = |id: &str, title: &str| MenuAction::Command { id: id.into(), title: title.into(), enabled: true, checked: false, alt: None };
        let context = self.extension_context(extension, in_editor, window);
        let menu = |keep: &dyn Fn(&str) -> bool| crate::menus::menu_group_actions(&self.menus, MenuId::ExtensionContext, &context, keep);
        let installed = extension.state == ExtensionState::Installed;
        let gallery = extension.gallery.is_some();
        let has_workspace = self.folder.is_some();
        let mut groups: Vec<Vec<MenuAction>> = vec![menu(&|group| group == THEME_ACTIONS_GROUP)];
        let mut update = Vec::new();
        let mut install = menu(&|group| group == INSTALL_ACTIONS_GROUP);
        if installed {
            // extensionsActions.ts `ManageExtensionAction.getActionGroups`: the enablement, Install Specific Version and
            // Uninstall actions always show, disabled where their `update()` disables them.
            let identifier = extension.identifier();
            let can_change = self.can_change_enablement(&identifier.id);
            let can_change_workspace = can_change && has_workspace;
            let user_enabled = matches!(extension.enablement, EnablementState::EnabledGlobally | EnablementState::EnabledWorkspace);
            let action = |id: &str, title: &str, enabled: bool| MenuAction::Command { id: id.into(), title: title.into(), enabled, checked: false, alt: None };
            groups.push(vec![
                action("extensions.enableGlobally", crate::nls::tr("Enable"), self.is_disabled_globally(&identifier) && can_change),
                action("extensions.enableForWorkspace", crate::nls::tr("Enable (Workspace)"), !extension.enablement.is_enabled() && can_change_workspace),
            ]);
            groups.push(vec![
                action("extensions.disableGlobally", crate::nls::tr("Disable"), extension.running && user_enabled && can_change),
                action("extensions.disableForWorkspace", crate::nls::tr("Disable (Workspace)"), extension.running && has_workspace && user_enabled && can_change_workspace),
            ]);
            if !extension.is_builtin() {
                let checked = self.is_auto_update_enabled_for(extension);
                update.push(MenuAction::Command { id: "workbench.extensions.action.toggleAutoUpdateForExtension".into(), title: crate::nls::tr("Auto Update").into(), enabled: true, checked, alt: None });
            }
            let another_version = !extension.is_builtin() && identifier.uuid.is_some();
            install.push(action("workbench.extensions.action.install.anotherVersion", crate::nls::tr("Install Specific Version..."), another_version));
            install.push(action("extensions.uninstall", crate::nls::tr("Uninstall"), !extension.is_builtin()));
        } else if extension.state == ExtensionState::Uninstalled && gallery && !extension.gallery.as_ref().is_some_and(|gallery| needs_install_anyway(&self.stores, gallery)) {
            install.insert(0, command("extensions.install", crate::nls::tr("Install")));
        }
        update.extend(menu(&|group| group == UPDATE_ACTIONS_GROUP));
        groups.push(update);
        groups.push(install);
        groups.push(menu(&|group| ![THEME_ACTIONS_GROUP, UPDATE_ACTIONS_GROUP, INSTALL_ACTIONS_GROUP].contains(&group)));
        let mut actions = Vec::new();
        for group in groups.into_iter().filter(|group| !group.is_empty()) {
            if !actions.is_empty() {
                actions.push(MenuAction::Separator);
            }
            actions.extend(group);
        }
        actions
    }

    /// Up, Down, Home, End and Enter in the focused list (listWidget.ts), across the views.
    pub(super) fn move_extensions_focus(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let rows: Vec<(usize, usize)> = self.extensions_viewlet.panes.iter().enumerate().filter(|(_, pane)| self.view_pane_expanded(PaneContainer::Extensions, pane.descriptor.id)).flat_map(|(index, pane)| (0..pane.extensions.len()).map(move |row| (index, row))).collect();
        if rows.is_empty() {
            return;
        }
        let current = self.extensions_viewlet.focused.and_then(|focused| rows.iter().position(|row| *row == focused));
        let next = match (current, delta) {
            (None, _) => 0,
            (Some(_), isize::MIN) => 0,
            (Some(_), isize::MAX) => rows.len() - 1,
            (Some(current), delta) => (current as isize + delta).clamp(0, rows.len() as isize - 1) as usize,
        };
        let key = rows[next];
        self.extensions_viewlet.focused = Some(key);
        self.extensions_viewlet.selected = Some(key);
        self.extensions_viewlet.panes[key.0].scroll.scroll_to_item(key.1, ScrollStrategy::Top);
        if let Some(extension) = self.extensions_viewlet.panes[key.0].extensions.get(key.1).cloned() {
            self.open_extension_editor(extension, true, window, cx);
        }
        cx.notify();
    }
}

/// InstallDropdownAction: with `preferPreReleases` (a quality other than `stable`) the pre-release install comes first.
/// The button and its dropdown install from `store`, the store of the row.
fn install_dropdown(id: String, has_pre_release: bool, store: Option<&str>) -> ButtonSpec {
    let prefer_pre_release = !crate::product::is_stable();
    let (label, command) = if has_pre_release && prefer_pre_release { (crate::nls::tr("Install Pre-Release"), "extensions.installPreRelease") } else { (crate::nls::tr("Install"), "extensions.install") };
    let mut dropdown = Vec::new();
    if has_pre_release {
        let (command, title) = if prefer_pre_release { ("extensions.install", crate::nls::tr("Install Release Version")) } else { ("extensions.installPreRelease", crate::nls::tr("Install Pre-Release Version")) };
        dropdown.push(MenuAction::Command { id: command.into(), title: title.into(), enabled: true, checked: false, alt: None });
    }
    ButtonSpec { label: label.into(), prominent: true, command, args: vec![json!(id), json!(false), json!(store)], dropdown }
}

/// An unsigned extension of a store that signs its repository: it installs only through Install Anyway
/// (`installUnsigned`).
fn needs_install_anyway(stores: &exthost::stores::Stores, gallery: &exthost::stores::GalleryExtension) -> bool {
    !gallery.is_signed && stores.requires_signature(gallery)
}

/// The row's footer: the publisher, and with more than one store the name of the extension's store
/// (`publisher · Store`); with one store the footer is upstream's.
pub(super) fn row_publisher(stores: &exthost::stores::Stores, extension: &Extension) -> String {
    let store = extension.store().and_then(|id| stores.get(id)).filter(|_| stores.all().len() > 1);
    match store {
        Some(store) => format!("{} · {}", extension.publisher_display_name(), store.name),
        None => extension.publisher_display_name().to_owned(),
    }
}

/// extensionsViewlet.ts `FilterExtensionsAction` submenu: the queries it types into the search box, with the port's
/// Store submenu of the enabled stores when there is more than one.
pub(super) fn extensions_filter_actions(stores: &exthost::stores::Stores) -> Vec<MenuAction> {
    let command = |id: String, title: &str| MenuAction::Command { id, title: title.into(), enabled: true, checked: false, alt: None };
    let categories = crate::extensions_model::CATEGORIES.iter().map(|category| command(format!("extensions.actions.searchByCategory.{category}"), crate::nls::tr(category))).collect();
    let sorts = SORTS.iter().map(|(id, title)| command(format!("extensions.sort.{id}"), crate::nls::tr(title))).collect();
    let store_searches: Vec<MenuAction> = stores.enabled().map(|store| command(format!("{}{}", super::manage_stores::SEARCH_BY_STORE, store.id), &store.name)).collect();
    let mut actions = vec![
        command("extensions.filter.featured".into(), crate::nls::tr("Featured")),
        command("workbench.extensions.action.showPopularExtensions".into(), crate::nls::tr("Most Popular")),
        command("workbench.extensions.action.showRecommendedExtensions".into(), crate::nls::tr("Recommended")),
        command("workbench.extensions.action.recentlyPublishedExtensions".into(), crate::nls::tr("Recently Published")),
        MenuAction::Separator,
        MenuAction::Submenu { title: crate::nls::tr("Category").into(), actions: categories, checked: false },
        MenuAction::Separator,
        command("workbench.extensions.action.listBuiltInExtensions".into(), crate::nls::tr("Built-in")),
        command("workbench.extensions.action.extensionUpdates".into(), crate::nls::tr("Updates")),
        command("workbench.extensions.action.listWorkspaceUnsupportedExtensions".into(), crate::nls::tr("Workspace Unsupported")),
        command("workbench.extensions.action.showEnabledExtensions".into(), crate::nls::tr("Enabled")),
        command("workbench.extensions.action.showDisabledExtensions".into(), crate::nls::tr("Disabled")),
        command("workbench.extensions.action.installedExtensions".into(), crate::nls::tr("Installed")),
        MenuAction::Separator,
        MenuAction::Submenu { title: crate::nls::tr("Sort By").into(), actions: sorts, checked: false },
    ];
    if store_searches.len() > 1 {
        actions.insert(6, MenuAction::Submenu { title: crate::nls::tr("Store").into(), actions: store_searches, checked: false });
    }
    actions
}

/// The Sort By submenu: `extensions.sort.<id>` and its title.
pub(super) const SORTS: [(&str, &str); 5] = [("installs", "Install Count"), ("rating", "Rating"), ("name", "Name"), ("publishedDate", "Published Date"), ("updateDate", "Updated Date")];

fn extension_local_icon(extension: &Extension) -> Option<std::path::PathBuf> {
    let local = extension.local.as_ref()?;
    let icon = local.description["icon"].as_str()?;
    Some(local.location.join(icon))
}

#[cfg(not(feature = "jde-ui"))]
fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
