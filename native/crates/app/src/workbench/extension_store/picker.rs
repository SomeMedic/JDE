//! The compact store is a QuickPick owner. Keyboard selection, IME, focus and
//! cancellation go through the same controller as the command palette.
use std::time::Duration;
use exthost::stores::{QueryOptions, StorePage};
use gpui::{ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, Role, Task, Window, div, prelude::*, px, rgba};
use super::{Workbench, aurora_key, label};
use crate::{
    commands::Outcome, extensions_model::{Extension, ExtensionState}, main_thread_quick_open::Owner,
    quick_input::{Entry, Event, Item, Kind, QuickInput}, workbench::input_box_view::{InputId, InputLook},
};

const LIMIT: usize = 5;

#[derive(Default)]
pub(in crate::workbench) struct Search {
    id: Option<i64>,
    generation: u64,
    task: Option<Task<()>>,
    results: Vec<Extension>,
    notice: Option<&'static str>,
}

fn selectable(extension: &Extension) -> bool {
    extension.state == ExtensionState::Uninstalled && extension.gallery.as_ref().is_some_and(|g| !g.blocked)
}

impl Workbench {
    pub(super) fn open_extension_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_search.id.is_some_and(|id| self.quick_inputs.current().map(|input| input.id) == Some(id)) {
            return;
        }
        let mut input = QuickInput::new(0, Kind::QuickPick);
        // Keep the search engine's order, including results matched on tags.
        input.match_on_label = false;
        input.sort_by_label = false;
        input.placeholder = Some(label("Search extensions", "Поиск расширений").into());
        let id = self.quick_inputs.add(input, Owner::ExtensionSearch);
        self.extension_search = Search { id: Some(id), ..Default::default() };
        self.show_quick_input(id, window, cx);
        self.flush_quick_input_events(window, cx);
        self.refresh_extension_search(cx);
    }

    pub(crate) fn extension_search_event(&mut self, id: i64, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, Event::Hide) {
            if self.extension_search.id == Some(id) {
                self.extension_search = Search::default();
            }
            self.quick_inputs.remove(id);
            return;
        }
        if self.extension_search.id != Some(id) || self.quick_inputs.current().map(|input| input.id) != Some(id) {
            return;
        }
        match event {
            Event::ChangeValue(_) => self.refresh_extension_search(cx),
            Event::Accept(_) => { let _ = self.choose_extension(None, false, window, cx); }
            _ => {}
        }
    }

    pub(super) fn refresh_extension_search(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.extension_search.id.filter(|id| self.quick_inputs.current().map(|input| input.id) == Some(*id)) else { return };
        let Some(input) = self.quick_inputs.get_mut(id) else { return };
        let text = input.input_box.value.trim().to_owned();
        let state = &mut self.extension_search;
        state.task = None;
        state.generation += 1;
        let generation = state.generation;
        state.results.clear();
        input.set_items(Vec::new());
        let stores = self.stores.clone();
        if stores.enabled().next().is_none() {
            self.receive_extension_results(id, generation, &text, Vec::new(), cx);
            return;
        }
        state.notice = Some(label("Searching…", "Ищем расширения…"));
        state.task = Some(cx.spawn(async move |workbench, cx| {
            cx.background_executor().timer(Duration::from_millis(190)).await;
            let options = QueryOptions { text: text.clone(), page_size: Some(10), ..Default::default() };
            let pages = cx.background_executor().spawn(async move { stores.search(&options) }).await;
            let _ = workbench.update(cx, |w, cx| w.receive_extension_results(id, generation, &text, pages, cx));
        }));
        cx.notify();
    }

    fn receive_extension_results(&mut self, id: i64, generation: u64, query: &str, pages: Vec<StorePage>, cx: &mut Context<Self>) {
        if self.quick_inputs.current().map(|input| input.id) != Some(id) || self.extension_search.id != Some(id) || self.extension_search.generation != generation {
            return;
        }
        let local = self.local_extensions();
        let mut results = Vec::<Extension>::new();
        let offline = pages.is_empty();
        let failed = pages.iter().any(|page| page.result.is_err());
        for page in pages {
            let Ok((entries, _)) = page.result else { continue };
            for gallery in entries {
                if results.len() == LIMIT { break; }
                if !results.iter().any(|e| e.identifier().id.eq_ignore_ascii_case(&gallery.id)) {
                    let extension = self.gallery_extension(&gallery, &local);
                    if aurora_key(&gallery.id).is_none() && let Some(icon) = &gallery.icon {
                        self.request_extension_icon(&icon.uri, cx.entity_id(), cx);
                    }
                    results.push(extension);
                }
            }
        }
        let needle = query.to_lowercase();
        for extension in local {
            if results.len() == LIMIT { break; }
            let key = extension.identifier().id.to_lowercase();
            if !extension.is_builtin() && (key.contains(&needle) || extension.display_name().to_lowercase().contains(&needle))
                && !results.iter().any(|e| e.identifier().id.eq_ignore_ascii_case(&key)) {
                results.push(extension);
            }
        }
        let notice = if offline {
            Some(label("No stores enabled · Installed only", "Нет активных магазинов · Только установленные"))
        } else if failed {
            Some(label("Some stores are unavailable", "Часть магазинов недоступна"))
        } else if results.is_empty() {
            Some(label("No extensions found", "Расширения не найдены"))
        } else {
            None
        };
        let Some(input) = self.quick_inputs.get_mut(id) else { return };
        input.set_items(results.iter().enumerate().map(|(index, e)| Entry::Item(Item {
            handle: index as i64, label: e.display_name().to_owned(), ..Item::default()
        })).collect());
        if !results.is_empty() { input.set_active_items(&[0]); }
        self.extension_search.results = results;
        self.extension_search.notice = notice;
        cx.notify();
    }

    pub(super) fn choose_extension(&mut self, row: Option<usize>, install: bool, window: &mut Window, cx: &mut Context<Self>) -> Outcome {
        let Some(input) = self.quick_inputs.current().filter(|input| self.extension_search.id == Some(input.id)) else { return Outcome::done() };
        let id = input.id;
        let Some(index) = row.or_else(|| input.active_handles().first().map(|i| *i as usize)) else { return Outcome::done() };
        let Some(extension) = self.extension_search.results.get(index).cloned() else { return Outcome::done() };
        if install && (!selectable(&extension) || self.extensions.iter().any(|e| e.id.eq_ignore_ascii_case(&extension.identifier().id))
            || self.extensions_viewlet.installing.contains(&extension.identifier().id.to_ascii_lowercase())) {
            return Outcome::done();
        }
        self.hide_quick_input_by_id(id, window, cx);
        self.flush_quick_input_events(window, cx);
        if install && let Some(gallery) = extension.gallery {
            return self.install_from_gallery(gallery.id, None, false, Some(gallery.store), cx);
        }
        self.open_extension_editor(extension, false, window, cx);
        Outcome::done()
    }


    pub(in crate::workbench) fn extension_search_widget(&self, input: &QuickInput, window: &Window, cx: &mut Context<Self>) -> Div {
        let bounds = window.viewport_size();
        let width = (f32::from(bounds.width) - 30.).clamp(0., 735.);
        let height = f32::from(bounds.height);
        let compact = height < 590.;
        let header = if compact { 36. } else { 52. };
        let field = if compact { 44. } else { 66. };
        let footer = if compact { 36. } else { 53. };
        let row_height = if compact { 56. } else { 73. };
        let count = (((height - header - field - footer - 56.) / row_height) as usize).clamp(1, LIMIT);
        let active = input.active_handles().first().copied().unwrap_or(0) as usize;
        let results = &self.extension_search.results;
        let start = (active + 1).saturating_sub(count);
        let accent = self.color("button.background");
        let text = self.foreground_or("quickInput.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let hover = self.color("toolbar.hoverBackground");
        let button_hover = self.color("button.hoverBackground");
        let key = |key| div().flex_none().min_w(px(22.)).px(px(5.)).rounded(px(5.)).bg(text.opacity(0.09)).text_color(muted).text_center().text_size(px(12.)).line_height(px(22.)).child(key);
        let stores = self.stores.enabled().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
        let id = input.id;
        let dismiss = move |w: &mut Workbench, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Workbench>| {
            w.hide_quick_input_by_id(id, window, cx);
            w.flush_quick_input_events(window, cx);
            cx.stop_propagation();
        };
        let title = div().flex().flex_none().items_center().gap(px(9.)).px(px(22.)).h(px(header)).text_size(px(14.))
            .child(self.icon("extensions", 21., 19., accent))
            .child(label("Extensions", "Расширения"))
            .when(!stores.is_empty() && width > 370., |d| d.child(self.icon("chevron-right", 14., 13., muted))
                .child(div().min_w_0().truncate().text_color(muted).child(stores)))
            .child(div().id("jde-extension-search-dismiss").ml_auto().cursor_pointer().hover(|d| d.bg(hover)).child(key("esc"))
                .on_mouse_down(MouseButton::Left, cx.listener(dismiss)));
        let look = InputLook { password: false, placeholder: input.placeholder.clone(), focused: self.quick_inputs.focus.is_focused(window) };
        let field = div().flex().flex_none().items_center().gap(px(14.)).px(px(22.)).h(px(field)).border_b_1().border_color(text.opacity(0.09))
            .child(self.icon("search", 25., 23., accent))
            .child(div().flex_1().min_w_0().h_full().text_size(px(22.)).child(self.input_text(InputId::QuickInput, look, cx)))
            .when(!input.input_box.value.is_empty(), |d| d.child(div().id("jde-extension-search-clear").cursor_pointer().p(px(4.)).rounded(px(7.)).hover(|s| s.bg(hover))
                .child(self.icon("close", 18., 16., muted)).on_click(cx.listener(|w, _: &ClickEvent, window, cx| {
                    w.with_current_quick_input(window, cx, |input| input.set_value(String::new()));
                }))));
        let mut list = div().flex().flex_col().p(px(12.)).overflow_hidden();
        if let Some(notice) = self.extension_search.notice {
            list = list.child(div().h(px(if results.is_empty() { row_height } else { 24. })).flex().items_center().justify_center().text_size(px(13.)).text_color(muted).child(notice));
        }
        let query = input.input_box.value.trim().to_ascii_lowercase();
        for (index, extension) in results.iter().enumerate().skip(start).take(count) {
            let selected = active == index;
            let name = extension.display_name();
            let mut title = gpui::StyledText::new(name.to_owned());
            if !query.is_empty() && let Some(offset) = name.to_ascii_lowercase().find(&query) {
                title = title.with_highlights([(offset..offset + query.len(), gpui::HighlightStyle { color: Some(accent.into()), ..Default::default() })]);
            }
            let mut row = div().id(("jde-extension-search-result", index)).debug_selector(move || format!("jde-extension-result-{index}"))
                .flex().items_center().gap(px(if width > 450. {16.} else {8.})).px(px(if width > 450. { 17. } else { 8. })).h(px(row_height))
                .rounded(px(14.)).cursor_pointer().when(selected, |d| d.bg(accent.opacity(0.13)))
                .when(!selected, |d| d.hover(|d| d.bg(hover)))
                .child(self.jde_extension_icon(extension, if compact { 34. } else { 43. }))
                .child(div().flex_1().min_w_0().overflow_hidden().text_size(px(16.)).line_height(px(22.))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().truncate().text_size(px(14.)).text_color(muted).child(extension.description().to_owned())))
                .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| { w.choose_extension(Some(index), false, window, cx); }));
            if selected && selectable(extension) {
                let action = label("Install", "Установить");
                row = row.child(div().id(("jde-extension-search-install", index)).debug_selector(|| "jde-extension-install".to_string())
                    .role(Role::Button).aria_label(action).flex_none().flex().items_center().justify_center()
                    .h(px(33.)).px(px(14.)).rounded(px(12.)).bg(accent).hover(move |s| s.bg(button_hover))
                    .text_color(self.color("button.foreground")).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD)
                    .when(width >= 390., |d| d.child(action)).when(width < 390., |d| d.child(self.icon("cloud-download", 17., 16., self.color("button.foreground"))))
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        w.choose_extension(Some(index), true, window, cx);
                    })));
            } else if selected && width > 390. {
                let state = match extension.state {
                    ExtensionState::Installed => label("Installed", "Установлено"),
                    ExtensionState::Installing => label("Installing…", "Установка…"),
                    ExtensionState::Uninstalling => label("Removing…", "Удаление…"),
                    ExtensionState::Uninstalled => label("Unavailable", "Недоступно"),
                };
                row = row.child(div().text_size(px(13.)).text_color(muted).child(state));
            } else if width > 470. {
                row = row.children(self.install_count_small(extension));
            }
            list = list.child(row);
        }
        let hints = div().h(px(footer)).flex().items_center().gap(px(6.)).px(px(22.)).bg(text.opacity(0.035)).text_color(muted).text_size(px(13.))
            .when(width > 515., |d| d.child(key("↑")).child(key("↓")).child(label("Navigate", "Выбрать")).child(div().w(px(10.))))
            .child(key("↵")).child(label("Details", "Подробнее"))
            .when(cfg!(target_os = "macos") && width > 355. && results.get(active).is_some_and(selectable), |d| {
                d.child(div().flex_1()).child(key("⌘")).child(key("↵")).child(label("Install", "Установить"))
            });
        let panel = div().id("jde-extension-search").debug_selector(|| "jde-extension-search".to_string())
            .w(px(width)).max_h(bounds.height).flex().flex_col().rounded(px(23.)).shadow_lg().overflow_hidden()
            .bg(self.color("quickInput.background")).text_color(text).border_1().border_color(text.opacity(0.13))
            .occlude()
            .child(title).child(field).child(list).child(hints);
        div().absolute().left_0().top_0().w(bounds.width).h(bounds.height).flex().items_center().justify_center().pb(px(if compact { 0. } else { 42. }))
            .bg(rgba(0x0d111d77)).occlude()
            .child(div().absolute().inset_0().size_full().on_mouse_down(MouseButton::Left, cx.listener(dismiss)))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exthost::stores::Stores;

    impl Workbench {
        pub(in crate::workbench) fn preview_extension_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            self.with_current_quick_input(window, cx, |input| input.set_value("rust".into()));
            let id = self.extension_search.id.unwrap();
            self.extension_search.task = None;
            let entries = Self::store_demo_entries();
            self.receive_extension_results(id, self.extension_search.generation, "rust", vec![
                StorePage { store: "fixture".into(), result: Ok((entries, 6)) },
            ], cx);
        }
    }

    #[gpui::test]
    fn quick_store_owns_selection_and_rejects_late_answers(cx: &mut gpui::TestAppContext) {
        let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
        let theme = crate::theme::load_theme(
            &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
            "Dark Modern",
        ).unwrap();
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            let mut w = Workbench::new(theme, root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(),
                crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx);
            w.stores = Stores::new(Vec::new(), "1.150.0");
            w.load_keybindings(crate::keybindings::default_keybindings(&[]), root.join("missing-keybindings.json"));
            w.editor_focus.focus(window, cx);
            w
        });
        cx.simulate_resize(gpui::size(px(1040.), px(720.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        #[cfg(target_os = "macos")]
        cx.simulate_keystrokes("alt-cmd-x");
        #[cfg(not(target_os = "macos"))]
        workbench.update_in(cx, |w, window, cx| w.open_extension_search(window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-extension-search").is_some());
        workbench.update_in(cx, |w, window, cx| {
            let id = w.extension_search.id.unwrap();
            let previous = w.extension_search.generation;
            w.preview_extension_results(window, cx);
            w.receive_extension_results(id, previous, "", vec![], cx);
            assert_eq!(w.extension_search.results.len(), LIMIT);
            assert_eq!(w.quick_inputs.current().unwrap().active_handles(), [0]);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        workbench.read_with(cx, |w, _| assert_eq!(w.quick_inputs.current().unwrap().active_handles(), [1]));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| {
            assert!(w.extension_search.id.is_none());
            assert_eq!(w.editors.active().unwrap().document().path.to_str(), Some("vadimcn.vscode-lldb"));
        });
        workbench.update_in(cx, |w, window, cx| {
            w.open_extension_search(window, cx);
            w.preview_extension_results(window, cx);
        });
        cx.simulate_resize(gpui::size(px(476.), px(375.)));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("jde-extension-result-1").unwrap();
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        workbench.update_in(cx, |w, window, cx| {
            assert!(w.quick_inputs.current().is_none());
            w.open_extension_search(window, cx);
            w.preview_extension_results(window, cx);
            w.extension_search.results[0].gallery.as_mut().unwrap().blocked = true;
        });
        #[cfg(target_os = "macos")]
        cx.simulate_keystrokes("cmd-enter");
        workbench.read_with(cx, |w, _| assert!(w.extension_search.id.is_some(), "blocked extensions must not install or open"));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| assert!(w.extension_search.id.is_none()));
        #[cfg(target_os = "macos")]
        {
            // The test store is absent. A genuine installation request must close the
            // picker and report the missing store, without opening the details tab.
            workbench.update_in(cx, |w, window, cx| {
                w.open_extension_search(window, cx);
                w.preview_extension_results(window, cx);
            });
            cx.simulate_keystrokes("cmd-enter");
            cx.run_until_parked();
            workbench.read_with(cx, |w, _| {
                assert!(w.quick_inputs.current().is_none());
                assert_eq!(w.editors.active().unwrap().document().path.to_str(), Some("vadimcn.vscode-lldb"));
                assert!(w.extensions_viewlet.installing.is_empty());
            });
        }
        workbench.update_in(cx, |w, window, cx| {
            w.open_extension_search(window, cx);
            w.preview_extension_results(window, cx);
        });
        cx.run_until_parked();
        cx.simulate_click(gpui::point(px(3.), px(4.)), gpui::Modifiers::none());
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| assert!(w.extension_search.id.is_none()));
    }
}
