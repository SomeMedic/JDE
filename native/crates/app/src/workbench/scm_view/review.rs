//! Native review surfaces. The side bar and the wide footer share the provider's input
//! model and focus handle. History and wide review are temporary views, not layout settings.
use super::*;
use crate::workbench::layout::Part;
use crate::workbench::search_view::SideBarView;
use crate::workbench::view_panes::SCM_HISTORY_VIEW;

const CHANGES: &str = "jde.scm.changes";
const WIDE: &str = "jde.scm.wide";
const HISTORY: &str = "jde.scm.history";

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Changes,
    Wide,
    History,
}

#[derive(Default)]
pub(super) struct Review {
    mode: Mode,
    // Pin the footer to the original repository even when a diff changes the active editor.
    provider: Option<u64>,
    first_tab: usize,
}

pub(in crate::workbench) fn label(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

fn branch(provider: &Provider) -> Option<&str> {
    provider.history_item_ref.as_ref().and_then(|r| r["name"].as_str()).or_else(|| provider.status_bar_commands.iter().find_map(|c| c["title"].as_str()?.strip_prefix("$(git-branch) ")))
}

fn resource_at(provider: &Provider, mut position: usize) -> Option<(&Group, &Resource)> {
    for group in &provider.groups {
        if let Some(resource) = group.resources.get(position) {
            return Some((group, resource));
        }
        position -= group.resources.len();
    }
    None
}

impl Workbench {
    pub(super) fn register_scm_review_commands(&mut self) {
        for (command, mode) in [(CHANGES, Mode::Changes), (WIDE, Mode::Wide), (HISTORY, Mode::History)] {
            self.commands.register(command, move |wb, _, window, cx| {
                wb.set_scm_review(mode, window, cx);
                Outcome::done()
            });
        }
    }

    pub(in crate::workbench) fn scm_wide(&self) -> bool {
        self.scm.review.mode == Mode::Wide
    }

    pub(in crate::workbench) fn scm_full_history(&self) -> bool {
        self.scm.review.mode == Mode::History
    }

    pub(in crate::workbench) fn scm_main_sidebar(&self) -> bool {
        cfg!(feature = "jde-preview") && self.side_bar_view == SideBarView::Scm && self.is_part_visible(Part::SideBar)
    }

    fn set_scm_review(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.scm.review.mode == mode || !(self.scm_main_sidebar() || self.scm_wide()) {
            return;
        }
        let previous = self.scm.review.mode;
        let handle = self.scm.review.provider.or_else(|| self.active_scm_provider().map(|p| p.handle));
        let Some(provider) = handle.and_then(|h| self.scm.model.provider(h)) else {
            return;
        };
        if mode == Mode::History && !provider.has_history_provider {
            return;
        }
        let mut first_tab = 0;
        if mode == Mode::Wide {
            if !self.is_part_visible(Part::Editor) {
                return;
            }
            // Find the selected tab once on entry. A scroll frame only visits its visible neighbours.
            if let Some((repo, group, Some(file))) = self.scm.selected
                && repo == provider.handle
            {
                first_tab = provider.groups.iter().flat_map(|g| g.resources.iter().map(move |r| (g.handle, r.handle))).position(|key| key == (group, file)).unwrap_or_default();
            }
        }
        if previous == Mode::Wide || mode == Mode::Wide {
            let Some(grid) = self.part_grid.grid.as_mut() else {
                return;
            };
            grid.set_visible(Part::SideBar, mode != Mode::Wide);
        }
        self.scm.review = Review { mode, provider: handle.filter(|_| mode != Mode::Changes), first_tab };
        if mode == Mode::Wide && self.scm.focused != handle {
            self.focus_scm_repository(handle);
        }
        if mode == Mode::History {
            if self.scm.input_focus.is_focused(window) || self.scm.list_focus.is_focused(window) {
                window.focus(&self.editor_focus.clone(), cx);
            }
            self.scm_graph.scroll.set_offset(gpui::point(px(0.), px(0.)));
            if let Some(repo) = handle {
                self.open_scm_review_commit(repo, window, cx);
            }
        } else if previous == Mode::History {
            // Reopen only an actual editor command. Never replay arbitrary extension commands
            // when leaving the graph. The selected resource may have disappeared in a refresh.
            if self.editors.active_multi_diff().is_some()
                && let Some((repo, group, Some(file))) = self.scm.selected
                && let Some(p) = self.scm.model.provider(repo)
                && let Some(g) = p.groups.iter().find(|g| g.handle == group)
                && let Some(r) = g.resources.iter().find(|r| r.handle == file)
                && let Some(command) = r.command.clone().filter(|c| matches!(c["id"].as_str(), Some("_workbench.open" | "_workbench.diff")))
            {
                drop(self.run_dto_command(&command, window, cx));
            }
            self.scm.reveal_selected.set(true);
        }
        cx.notify();
    }

    // A user reopening the side bar, switching viewlets or unloading the provider always
    // wins over the temporary presentation. Do not write to the user's panel visibility.
    pub(super) fn sync_scm_review(&mut self) {
        let Some(handle) = self.scm.review.provider else {
            return;
        };
        let provider = self.scm.model.provider(handle);
        if self.scm_wide() {
            if self.is_part_visible(Part::SideBar) || self.side_bar_view != SideBarView::Scm {
                self.scm.review = Review::default();
            } else if provider.is_none() || self.scm.focused != Some(handle) {
                if let Some(grid) = self.part_grid.grid.as_mut() {
                    grid.set_visible(Part::SideBar, true);
                }
                self.scm.review = Review::default();
            }
        } else if !self.scm_main_sidebar() || self.active_scm_provider().is_none_or(|p| p.handle != handle || !p.has_history_provider) {
            self.scm.review = Review::default();
        }
    }

    pub(super) fn scm_group_label(&self, provider: &Provider, group: &Group) -> String {
        if cfg!(feature = "jde-preview") && provider.id == "git" {
            match group.id.as_str() {
                "index" => return label("Staged", "В индексе").into(),
                "workingTree" => return label("Changes", "Изменения").into(),
                "merge" => return label("Merge Changes", "Конфликты").into(),
                "untracked" => return label("Untracked", "Неотслеживаемые").into(),
                _ => {}
            }
        }
        group.label.clone()
    }

    pub(super) fn scm_branch_summary(&self, provider: &Provider) -> Div {
        let staged = provider.groups.iter().find(|g| g.id == "index").map_or(0, |g| g.resources.len());
        let foreground = self.foreground_or("descriptionForeground");
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.))
            .text_color(foreground)
            .child(self.icon("git-branch", 16., 13., foreground))
            .child(div().min_w_0().flex_1().truncate().child(branch(provider).map(str::to_owned).unwrap_or_else(|| self.scm_repository_name(provider))))
            .child(div().flex_none().child(format!("{} · {staged}", label("Staged", "В индексе"))))
    }

    pub(super) fn scm_clean_worktree(&self) -> Div {
        div()
            .debug_selector(|| "scm-clean".into())
            .h(px(92.))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(px(4.))
            .child(self.icon("git-branch", 26., 23., self.color("focusBorder")))
            .child(div().font_family("JDE Halo Display").text_size(px(16.)).child(label("No Changes", "Нет изменений")))
            .child(div().text_size(px(12.)).text_color(self.foreground_or("descriptionForeground")).child(label("Working tree clean", "Рабочее дерево чистое")))
    }

    fn review_button(&self, id: &'static str, icon: &'static str, title: &'static str, explicit: bool, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let fg = self.foreground_or("sideBar.foreground");
        div()
            .id(id)
            .debug_selector(move || id.into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(23.))
            .px(px(if explicit { 7. } else { 2. }))
            .rounded(px(7.))
            .text_color(fg)
            .text_size(px(12.))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|button| button.bg(self.color("toolbar.hoverBackground")))
            .on_mouse_down(MouseButton::Left, stop_action_mouse_down)
            .on_click(cx.listener(move |wb, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                drop(wb.execute_command(id, vec![], window, cx));
            }))
            .child(self.icon(icon, 16., 15., fg))
            .when(explicit, |button| button.child(title))
            .child(self.hover_target(gpui::SharedString::from(format!("scm-review-{id}")), HoverContent::Text(title.into()), HoverOptions::action_item()))
    }

    pub(super) fn scm_review_expand_button(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        (self.scm_main_sidebar() && self.active_scm_provider().is_some() && self.is_part_visible(Part::Editor)).then(|| self.review_button(WIDE, "screen-full", label("Full Width", "На всю ширину"), false, cx))
    }

    pub(in crate::workbench) fn scm_review_history_button(&self, explicit: bool, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        self.review_button(HISTORY, "history", label("History", "История"), explicit, cx)
    }

    pub(super) fn scm_history_frame(&self, pane: ViewPane, cx: &mut Context<Self>) -> Div {
        let title = self.side_bar_title_text(label("History", "История").into()).children(pane.actions);
        self.side_bar_frame()
            .text_color(self.foreground_or("sideBar.foreground"))
            .debug_selector(|| "scm-full-history".into())
            .child(title)
            .child(div().flex().pl(px(8.)).py(px(6.)).child(self.review_button(CHANGES, "arrow-left", label("Working Changes", "Рабочие изменения"), true, cx)))
            .child(div().id(SCM_HISTORY_VIEW).relative().flex_1().min_h_0().flex().flex_col().child(pane.body))
    }

    pub(in crate::workbench) fn scm_preview_editor(&self, editor: Div, window: &Window, cx: &mut Context<Self>) -> Div {
        if !cfg!(feature = "jde-preview") || self.scm.review.mode == Mode::Changes {
            return editor;
        }
        let background = self.color("sideBar.background");
        let body = |editor: Div| div().min_w_0().min_h_0().flex_1().flex().flex_col().bg(background).child(editor);
        if self.scm_full_history() {
            let subject = self.scm_graph.review_selection().map(|m| format!("{}  ·  {}", m.history_item.subject, m.history_item.display_id.as_deref().unwrap_or(&m.history_item.id)));
            let heading = div()
                .h(px(42.))
                .px(px(12.))
                .flex_none()
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().font_family("JDE Halo Display").text_size(px(16.)).child(subject.unwrap_or_else(|| label("History", "История").into())))
                .child(self.review_button(CHANGES, "arrow-left", label("Back to Changes", "К изменениям"), true, cx));
            return div().flex_1().min_w_0().min_h_0().flex().flex_col().bg(background).child(heading).child(body(editor));
        }
        if !self.scm_wide() {
            return editor;
        }
        let Some(provider) = self.scm.review.provider.and_then(|h| self.scm.model.provider(h)) else {
            return editor;
        };
        let width = self.part_grid.grid.as_ref().and_then(|g| g.part_bounds(Part::Editor)).map(|r| r[2]).unwrap_or_default();
        let top = self.review_tabs(provider, width, cx);
        let mut bottom = div().debug_selector(|| "scm-review-footer".into()).flex_none().flex().items_center().px(px(8.)).py(px(6.));
        if provider.id == "git" && width >= 780. {
            bottom = bottom.child(div().w(px(186.)).child(self.scm_branch_summary(provider)));
        }
        if provider.input.visible {
            bottom = bottom.child(div().flex_1().min_w_0().child(self.scm_input_row(provider, 0, window, cx)));
        }
        if let Some(button) = provider.action_button.as_ref().filter(|b| b["command"].is_object() && self.setting("scm.showActionButton") != false) {
            bottom = bottom.child(div().w(px((width * 0.32).clamp(110., 260.))).child(self.scm_action_button(provider.handle, button, 0, cx)));
        }
        div().debug_selector(|| "scm-review-wide".into()).flex_1().min_h_0().min_w_0().flex().flex_col().bg(background).child(top).child(body(editor)).child(bottom)
    }

    fn review_tabs(&self, provider: &Provider, width: f32, cx: &mut Context<Self>) -> Div {
        let total: usize = provider.groups.iter().map(|g| g.resources.len()).sum();
        let visible = (((width - if width >= 730. { 338. } else { 164. }) / 160.).floor() as usize).max(1);
        let first = self.scm.review.first_tab.min(total.saturating_sub(visible));
        let next = first.saturating_add(visible).min(total);
        let restore = self.review_button(CHANGES, "layout-sidebar-left", label("With Sidebar", "С панелью"), width >= 730., cx);
        let page = |forward: bool| {
            let start = if forward { next } else { first.saturating_sub(visible) };
            div()
                .id(if forward { "scm-review-next" } else { "scm-review-previous" })
                .cursor_pointer()
                .flex_none()
                .on_click(cx.listener(move |wb, _: &ClickEvent, _, cx| {
                    wb.scm.review.first_tab = start;
                    cx.notify()
                }))
                .child(self.icon(if forward { "chevron-right" } else { "chevron-left" }, 22., 16., self.foreground_or("sideBar.foreground")))
        };
        let tabs = (first..next).filter_map(|pos| {
            let (g, r) = resource_at(provider, pos)?;
            let (repo, group, file) = (provider.handle, g.handle, r.handle);
            let key = (repo, group, Some(file));
            let path = resource_path(r);
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let lang = self.languages.language_of(&path, "");
            let active = self.scm.selected == Some(key);
            let fg = self.foreground_or("sideBar.foreground");
            let id = gpui::SharedString::from(format!("scm-review-tab-{repo}-{group}-{file}"));
            let help = format!("{} · {}", self.scm_group_label(provider, g), path.display());
            Some(
                div()
                    .id(id.clone())
                    .debug_selector(move || id.to_string())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .h(px(30.))
                    .min_w_0()
                    .max_w(px(156.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(active, |tab| tab.bg(self.color("list.inactiveSelectionBackground")).text_color(self.color("focusBorder")))
                    .hover(|tab| tab.bg(self.color("list.hoverBackground")))
                    .on_click(cx.listener(move |wb, event: &ClickEvent, window, cx| {
                        let Some(resource) = wb.scm.model.provider(repo).and_then(|p| p.groups.iter().find(|g| g.handle == group)).and_then(|g| g.resources.iter().find(|r| r.handle == file)) else {
                            return;
                        };
                        let command = resource.command.clone().filter(|c| matches!(c["id"].as_str(), Some("_workbench.open" | "_workbench.diff")));
                        wb.open_review_resource((repo, group, file), command.as_ref(), event, window, cx)
                    }))
                    .children(self.file_icons.as_ref().and_then(|icons| icons.file_icon(&path, lang, self.theme.kind, 13., ROW_HEIGHT, fg)))
                    .child(div().truncate().min_w_0().text_size(px(13.)).child(name))
                    .when(g.id == "index", |tab| tab.child(self.icon("check", 16., 13., self.color("focusBorder"))))
                    .child(self.hover_target(gpui::SharedString::from(format!("scm-review-hover-{repo}-{group}-{file}")), HoverContent::Text(help), HoverOptions::mouse())),
            )
        });
        div()
            .h(px(42.))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(self.foreground_or("sideBar.foreground"))
            .child(restore)
            .children((first > 0).then(|| page(false)))
            .child(div().flex_1().min_w_0().overflow_hidden().flex().items_center().gap(px(4.)).children(tabs))
            .children((next < total).then(|| page(true)))
            .when(provider.has_history_provider, |bar| bar.child(self.scm_review_history_button(width >= 730., cx)))
    }

    pub(super) fn open_review_resource(&mut self, handles: (u64, u64, u64), command: Option<&Value>, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_scm_repository(Some(handles.0));
        self.scm.selected = Some((handles.0, handles.1, Some(handles.2)));
        if let Some(command) = command {
            drop(self.run_dto_command(command, window, cx));
        } else {
            let preserve_focus = event.click_count() < 2;
            drop(self.host.call("ExtHostSCM", "$executeResourceCommand", vec![json!(handles.0), json!(handles.1), json!(handles.2), json!(preserve_focus)]));
        }
        cx.notify();
    }
}
