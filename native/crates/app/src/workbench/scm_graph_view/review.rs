//! The work pane shows six recent items. The history view uses the same page cache,
//! scroll handle, selection and provider, with space for two lines per commit.
use super::*;
use crate::workbench::scm_view::{review::label, stop_action_mouse_down};

pub(super) const HEIGHT: usize = 42;
const RECENT: usize = 6;

impl ScmGraph {
    pub(super) fn index_review(&mut self) {
        self.review_index.clear();
        self.review_index.extend(self.view_models.iter().enumerate().map(|(i, m)| (m.history_item.id.clone(), i)));
        self.offset_review();
    }

    pub(super) fn offset_review(&mut self) {
        self.review_offsets.clear();
        let mut y = 0;
        for m in &self.view_models {
            self.review_offsets.push(y);
            let children = self.changes.get(&m.history_item.id).and_then(Option::as_ref).map_or(0, Vec::len);
            y += HEIGHT + children * ROW_HEIGHT as usize;
        }
        self.review_offsets.push(y);
    }

    pub(in crate::workbench) fn select_review(&mut self, index: usize) {
        self.selected = Some(self.view_models[index].history_item.id.clone());
        if let Some(top) = self.review_offsets.get(index) {
            self.scroll.set_offset(point(px(0.), px(-(*top as f32))));
        }
    }

    pub(in crate::workbench) fn review_selection(&self) -> Option<&HistoryItemViewModel> {
        self.view_models.get(*self.review_index.get(self.selected.as_ref()?)?)
    }
}

impl Workbench {
    pub(in crate::workbench) fn open_scm_review_commit(&mut self, handle: u64, window: &mut Window, cx: &mut Context<Self>) {
        let graph = &self.scm_graph;
        if graph.loaded_for.as_ref().is_none_or(|(repo, _)| *repo != handle) {
            return;
        }
        let Some(model) = graph.review_selection().or_else(|| graph.view_models.first()) else { return };
        let id = model.history_item.id.clone();
        let compare = graph.refs[0].is_some() && (!model.history_item.parent_ids.is_empty() || matches!(model.kind, HistoryItemKind::IncomingChanges | HistoryItemKind::OutgoingChanges));
        let Some(index) = graph.review_index.get(&id).copied() else { return };
        self.scm_graph.selected = Some(id.clone());
        if compare {
            drop(self.execute_command("workbench.scm.action.graph.viewChanges", vec![json!({"$mid":5,"handle":handle}), json!({"id":id})], window, cx));
        } else if !self.scm_graph.changes.contains_key(&id) {
            self.toggle_scm_history_item(handle, index, cx);
        }
    }

    pub(super) fn scm_review_graph(&self, provider: &Provider, window: &Window, cx: &mut Context<Self>) -> ViewPane {
        let graph = &self.scm_graph;
        let full = self.scm_full_history();
        let count = if full { graph.view_models.len() } else { graph.view_models.len().min(RECENT) };
        let mut rows = Vec::new();
        // Keep the full scroll extent even when only a small portion of a change set is visible.
        let top = (-f32::from(graph.scroll.offset().y)) as usize;
        let bottom = top + f32::from(window.viewport_size().height) as usize + HEIGHT;
        let offsets = &graph.review_offsets;
        let start = offsets.partition_point(|offset| *offset <= top).saturating_sub(1).min(count);
        let end = offsets.partition_point(|offset| *offset < bottom).min(count);
        let space = |height: usize| div().h(px(height as f32)).flex_none().into_any_element();
        if start > 0 {
            rows.push(space(offsets[start]));
        }
        for index in start..end {
            let model = &graph.view_models[index];
            let children = graph.changes.get(&model.history_item.id);
            rows.push(self.scm_history_item_row(provider.handle, index, model, children.is_some(), cx).into_any_element());
            if let Some(Some(changes)) = children {
                let origin = offsets[index] + HEIGHT;
                let first = (top.saturating_sub(origin) / ROW_HEIGHT as usize).min(changes.len());
                let last = (bottom.saturating_sub(origin) / ROW_HEIGHT as usize + 1).min(changes.len());
                if first > 0 {
                    rows.push(space(first * ROW_HEIGHT as usize));
                }
                for (n, change) in changes.iter().enumerate().take(last).skip(first) {
                    rows.push(self.scm_history_change_row(provider, model, n, change, cx).into_any_element());
                }
                if last < changes.len() {
                    rows.push(space((changes.len() - last) * ROW_HEIGHT as usize));
                }
            }
        }
        if end < count
            && let Some(&height) = offsets.get(count)
        {
            rows.push(space(height - offsets[end]));
        }
        if full && let Some(last) = graph.view_models.last().filter(|_| has_more(&graph.view_models)) {
            rows.push(self.scm_graph_load_more_row(provider.handle, last, cx).into_any_element());
        }
        let body = self.scrollable("scm-graph-list", Some(&graph.scroll), div().id("scm-graph-list").children(rows), cx).flex_1().into_any_element();
        let actions = div().flex().items_center().when(!full, |bar| bar.child(self.scm_review_history_button(false, cx))).child(self.scm_graph_title_actions(provider, window, cx));
        ViewPane { id: SCM_HISTORY_VIEW, title: label("History", "История").into(), description: None, actions: Some(actions.into_any_element()), draws_more: true, show_actions: true, body }
    }

    pub(super) fn scm_review_item(&self, handle: u64, index: usize, graph: AnyElement, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let item = &self.scm_graph.view_models[index].history_item;
        let selected = self.scm_graph.selected.as_ref() == Some(&item.id);
        let expanded = self.scm_graph.changes.contains_key(&item.id);
        let generation = self.scm_graph.generation;
        let current = move |wb: &Workbench| wb.scm_graph.generation == generation && wb.active_scm_provider().is_some_and(|p| p.handle == handle);
        let foreground = self.foreground_or("sideBar.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let hash = item.display_id.clone().unwrap_or_else(|| item.id.chars().take(7).collect());
        let badges = badges(&item.references, self.setting("scm.graph.badges").as_str() == Some("all")).into_iter().filter_map(|(reference, count, show_name)| self.scm_history_badge(reference, count, show_name));
        let details = div().flex_1().min_w_0().flex().flex_col().justify_center().child(div().truncate().text_size(px(13.)).line_height(px(18.)).text_color(foreground).child(item.subject.clone())).child(
            div()
                .flex()
                .items_center()
                .overflow_hidden()
                .gap(px(7.))
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(muted)
                .child(div().flex_none().child(hash))
                .children(item.author.clone().map(|author| div().min_w_0().truncate().child(author)))
                .children(badges),
        );
        let toggle = div()
            .id(("scm-history-files", index))
            .flex_none()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, stop_action_mouse_down)
            .on_click(cx.listener(move |wb, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if current(wb) {
                    wb.toggle_scm_history_item(handle, index, cx);
                }
            }))
            .child(self.icon(if expanded { "chevron-down" } else { "chevron-right" }, 22., 14., muted));
        div()
            .id(("scm-history-item", index))
            .debug_selector(move || format!("scm-review-item-{index}"))
            .h(px(HEIGHT as f32))
            .flex_none()
            .pr(px(4.))
            .flex()
            .items_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|row| row.bg(self.color("list.hoverBackground")))
            .when(selected, |row| row.bg(self.color("list.inactiveSelectionBackground")))
            .on_click(cx.listener(move |wb, _: &ClickEvent, window, cx| {
                if !current(wb) {
                    return;
                }
                wb.scm_graph.selected = Some(wb.scm_graph.view_models[index].history_item.id.clone());
                if wb.scm_full_history() {
                    wb.open_scm_review_commit(handle, window, cx);
                } else {
                    drop(wb.execute_command("jde.scm.history", vec![], window, cx));
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |wb, event: &MouseDownEvent, window, cx| {
                    if current(wb) {
                        wb.show_scm_history_item_menu(handle, index, event.position, window, cx);
                    }
                }),
            )
            .child(graph)
            .child(details)
            .child(toggle)
            .child(self.hover_target(gpui::SharedString::from(format!("scm-history-item-hover-{handle}-{}", item.id)), history_item_hover(item), HoverOptions::history_item()))
    }
}
