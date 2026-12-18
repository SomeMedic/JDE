//! Optional, curated extension selections. Only ids and short localized hints
//! ship with JDE. Availability, versions and publishers come from the user's stores.

use std::{cell::Cell, collections::HashSet, rc::Rc};

use exthost::stores::{ExtensionInfo, GalleryExtension};
use gpui::{Bounds, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Pixels, Role, Stateful, Task, Toggled, Window, div, prelude::*, px, rgb};

use super::Workbench;
use crate::{commands::Outcome, extensions_model::Query};

type Label = (&'static str, &'static str);

fn text((en, ru): Label) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

struct Collection {
    group: Group,
    name: Label,
    summary: Label,
    icon: &'static str,
    entries: &'static [(&'static str, Label)],
}

mod catalog;
use catalog::COLLECTIONS;

const PAGE_SIZE: usize = 4;
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Group {
    #[default]
    Featured,
    Language,
    Web,
    Tools,
    Data,
    Infra,
}

impl Group {
    const ALL: [(Self, Label); 6] = [
        (Self::Featured, ("Featured", "Популярные")),
        (Self::Language, ("Languages", "Языки")),
        (Self::Web, ("Web", "Веб")),
        (Self::Tools, ("Tools", "Инструменты")),
        (Self::Data, ("Data", "Данные")),
        (Self::Infra, ("Infrastructure", "Инфраструктура")),
    ];

    fn indices(self) -> impl Iterator<Item = usize> {
        (0..COLLECTIONS.len()).filter(move |&i| match self {
            Self::Featured => i < PAGE_SIZE,
            _ => COLLECTIONS[i].group == self,
        })
    }
}

fn extension_count(count: usize) -> String {
    let noun = if crate::nls::is_russian() {
        match (count % 100, count % 10) {
            (11..=14, _) => "расширений",
            (_, 1) => "расширение",
            (_, 2..=4) => "расширения",
            _ => "расширений",
        }
    } else if count == 1 { "extension" } else { "extensions" };
    format!("{count} {noun}")
}

#[derive(Default)]
pub(super) struct Collections {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    group: Group,
    page: usize,
    active: usize,
    excluded: HashSet<&'static str>,
    catalog: Vec<GalleryExtension>,
    state: LoadState,
    batch: Batch,
    // Replacing a lookup, a profile or the stores drops this task. A running
    // installation still belongs to the manager, but no further job starts.
    task: Option<Task<()>>,
}

#[derive(Default, PartialEq, Eq)]
enum LoadState {
    #[default]
    Idle,
    Loading,
    Failed,
    NoStore,
    Ready,
}

#[derive(Default, PartialEq, Eq)]
enum Batch {
    #[default]
    Idle,
    Running,
    Stopping,
    Interrupted,
}

impl Collections {
    fn navigate(&mut self, group: Group, page: usize) -> bool {
        if self.busy() { return false; }
        let Some(index) = group.indices().nth(page.saturating_mul(PAGE_SIZE)) else { return false };
        self.group = group;
        self.page = page;
        self.active = index;
        true
    }

    fn active(&self) -> &'static Collection {
        &COLLECTIONS[self.active]
    }

    fn gallery(&self, id: &str) -> Option<&GalleryExtension> {
        self.catalog.iter().find(|item| item.id.eq_ignore_ascii_case(id))
    }

    fn busy(&self) -> bool {
        matches!(self.batch, Batch::Running | Batch::Stopping)
    }

    fn selected(&self, id: &str) -> bool {
        !self.excluded.contains(id)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Navigate(Group, usize),
    Open(usize),
    Toggle(&'static str),
    Details(&'static str),
    ToggleAll,
    Install,
    Stop,
    Reload,
}

impl Workbench {
    pub(super) fn prepare_extension_collections(&mut self, cx: &mut Context<Self>) {
        if self.extension_collections.busy() {
            return;
        }
        let filter = Query::parse(&self.extensions_viewlet.search.value).store;
        let stores = if filter.is_empty() { self.stores.clone() } else { self.stores.only(&filter) };
        let page = &mut self.extension_collections;
        page.catalog.clear();
        page.batch = Batch::Idle;
        page.task = None;
        if stores.enabled().next().is_none() {
            page.state = LoadState::NoStore;
            self.notify_editor_view(cx);
            return;
        }
        let entries = page.active().entries;
        let fetch = cx.background_executor().spawn(async move {
            let ids = entries.iter().map(|(id, _)| ExtensionInfo { id: (*id).into(), ..Default::default() }).collect::<Vec<_>>();
            stores.get_extensions(&ids, true)
        });
        page.state = LoadState::Loading;
        page.task = Some(cx.spawn(async move |workbench, cx| {
            let result = fetch.await;
            let _ = workbench.update(cx, |w, cx| {
                let page = &mut w.extension_collections;
                match result {
                    Ok(found) => {
                        page.catalog = found;
                        page.state = LoadState::Ready;
                    }
                    Err(_) => page.state = LoadState::Failed,
                }
                w.notify_editor_view(cx);
            });
        }));
        self.notify_editor_view(cx);
    }

    fn collection_installed(&self, id: &str) -> bool {
        self.extensions_viewlet.installed.iter().any(|extension| extension.id.eq_ignore_ascii_case(id))
    }

    fn collection_available(&self, id: &str) -> bool {
        let view = &self.extensions_viewlet;
        self.extension_collections.gallery(id).is_some_and(|ext| !ext.blocked)
            && !self.collection_installed(id)
            && !view.installing.iter().chain(&view.uninstalling).any(|busy| busy.eq_ignore_ascii_case(id))
    }

    fn collection_candidates(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.extension_collections.active().entries.iter().map(|(id, _)| *id).filter(|id| self.collection_available(id))
    }

    fn install_collection(&mut self, cx: &mut Context<Self>) {
        let page = &self.extension_collections;
        let ids = self.collection_candidates().filter(|id| page.selected(id)).collect::<Vec<_>>();
        if ids.is_empty() || page.busy() {
            return;
        }
        self.extension_collections.batch = Batch::Running;
        self.extension_collections.task = Some(cx.spawn(async move |workbench, cx| {
            let mut interrupted = false;
            for id in ids {
                let Ok(outcome) = workbench.update(cx, |w, cx| {
                    if w.extension_collections.batch != Batch::Running {
                        return None;
                    }
                    // A previous extension may have installed this entry as a dependency.
                    if !w.collection_available(id) {
                        return Some(Outcome::done());
                    }
                    let gallery = w.extension_collections.gallery(id)?;
                    let store = gallery.store.clone();
                    Some(w.install_from_gallery(gallery.id.clone(), None, false, Some(store), cx))
                }) else {
                    return;
                };
                let success = match outcome {
                    Some(Outcome::Ready(result)) => result.is_ok(),
                    Some(Outcome::Pending(reply)) => reply.await.is_ok_and(|result| result.is_ok()),
                    None => false,
                };
                if !success {
                    interrupted = true;
                    break;
                }
            }
            let _ = workbench.update(cx, |w, cx| {
                w.extension_collections.batch = if interrupted { Batch::Interrupted } else { Batch::Idle };
                w.notify_editor_view(cx);
            });
        }));
    }

    fn collection_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_collections.busy() && !matches!(action, Action::Stop | Action::Details(_)) {
            return;
        }
        match action {
            Action::Navigate(group, page) => {
                if self.extension_collections.navigate(group, page) {
                    self.prepare_extension_collections(cx);
                }
            }
            Action::Open(index) => {
                self.extension_collections.active = index;
                self.prepare_extension_collections(cx);
            }
            Action::Toggle(id) if self.collection_available(id) => {
                let excluded = &mut self.extension_collections.excluded;
                if !excluded.remove(id) {
                    excluded.insert(id);
                }
            }
            Action::Toggle(_) => return,
            Action::ToggleAll => {
                let eligible = self.collection_candidates().collect::<Vec<_>>();
                let clear = eligible.iter().any(|id| self.extension_collections.selected(id));
                for id in eligible {
                    if clear {
                        self.extension_collections.excluded.insert(id);
                    } else {
                        self.extension_collections.excluded.remove(id);
                    }
                }
            }
            Action::Install => self.install_collection(cx),
            Action::Stop if self.extension_collections.busy() => self.extension_collections.batch = Batch::Stopping,
            Action::Stop => return,
            Action::Reload => self.prepare_extension_collections(cx),
            Action::Details(id) => {
                let extension = if self.collection_installed(id) {
                    self.find_extension(id)
                } else {
                    self.extension_collections.gallery(id).map(|item| self.gallery_extension(item, &[]))
                };
                if let Some(extension) = extension {
                    self.open_extension_editor(extension, false, window, cx);
                }
            }
        }
        self.notify_editor_view(cx);
    }

    fn collection_button(
        &self, id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, action: Action, enabled: bool, cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .rounded(px(10.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(enabled, |button| {
                button
                    .tab_index(0)
                    .cursor_pointer()
                    .focus(|style| style.border_color(self.color("focusBorder")))
                    .hover(|style| match action {
                        Action::Open(_) => style.border_color(self.color("focusBorder")),
                        Action::Install | Action::Stop => style.bg(self.color("button.hoverBackground")),
                        _ => style.bg(self.color("toolbar.hoverBackground")),
                    })
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        w.collection_action(action, window, cx);
                    }))
                    .on_key_down(cx.listener(move |w, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                            cx.stop_propagation();
                            w.collection_action(action, window, cx);
                        }
                    }))
            })
    }

    fn collection_navigation(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.extension_collections;
        let pages = page.group.indices().count().div_ceil(PAGE_SIZE);
        let accent = self.foreground_or("textLink.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let mut row = div().flex().flex_none().items_center().flex_wrap().gap(px(4.)).mb(px(15.));
        for (i, (group, title)) in Group::ALL.into_iter().enumerate() {
            let selected = page.group == group;
            row = row.child(self.collection_button(("jde-category", i), text(title), Action::Navigate(group, 0), !page.busy(), cx)
                .debug_selector(move || format!("jde-category-{i}"))
                .aria_selected(selected).px(px(10.)).py(px(5.))
                .text_color(muted)
                .when(selected, |b| b.bg(accent.opacity(0.13)).text_color(accent).font_weight(FontWeight::SEMIBOLD))
                .child(text(title)));
        }
        if pages > 1 {
            let mut arrow = |id: &'static str, title: Label, icon: &'static str, next: usize| {
                let enabled = !page.busy() && next < pages && next != page.page;
                self.collection_button(id, text(title), Action::Navigate(page.group, next), enabled, cx)
                    .debug_selector(move || id.to_owned()).size(px(30.))
                    .child(self.icon(icon, 16., 14., if enabled { accent } else { muted.opacity(0.4) }))
            };
            row = row.child(div().flex().items_center().flex_none().ml_auto().text_color(muted)
                .child(arrow("jde-category-prev", ("Previous Page", "Предыдущая страница"), "chevron-left", page.page.saturating_sub(1)))
                .child(format!("{} / {pages}", page.page + 1))
                .child(arrow("jde-category-next", ("Next Page", "Следующая страница"), "chevron-right", page.page + 1)));
        }
        row
    }

    fn collection_covers(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let page = &self.extension_collections;
        let columns = if width >= 750. { 4 } else if width >= 390. { 2 } else { 1 };
        let compact = width < 1050.;
        let mut grid = div().flex_none().flex().flex_col().gap(px(12.));
        let visible = page.group.indices().skip(page.page * PAGE_SIZE).take(PAGE_SIZE).collect::<Vec<_>>();
        for (row, entries) in visible.chunks(columns).enumerate() {
            let cards = entries.iter().enumerate().map(|(col, &index)| {
                let group = &COLLECTIONS[index];
                let active = index == page.active;
                let name = text(group.name);
                let count = extension_count(group.entries.len());
                self.collection_button(("jde-collection", index), name, Action::Open(index), !page.busy(), cx)
                    .debug_selector(move || format!("jde-collection-{index}"))
                    .relative().flex_1().min_w_0().overflow_hidden()
                    .aria_selected(active)
                    .h(px(if columns < 4 { 99. } else if compact { 115. } else { 152. }))
                    .rounded(px(18.)).border_2()
                    .when(active, |card| card.border_color(self.foreground_or("textLink.foreground")))
                    .child(self.jde_collection_art(row * columns + col))
                    .child(div().relative().flex().flex_col().w_full().px(px(if compact { 14. } else { 21. }))
                        .gap(px(if columns == 4 { 6. } else { 2. }))
                        .text_color(rgb(0xf4f6ff))
                        .child(self.jde_aurora_icon(group.icon, if columns == 4 { 43. } else { 31. }))
                        .child(div().font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(if compact && name.chars().count() > 10 { 17. } else if compact { 20. } else { 23. })).line_height(px(26.)).truncate().child(name))
                        .child(div().text_size(px(13.)).line_height(px(18.)).child(count)))
            });
            let gaps = (entries.len()..columns).map(|_| div().flex_1().min_w_0());
            grid = grid.child(div().flex().flex_none().gap(px(13.)).children(cards).children(gaps));
        }
        grid
    }

    fn collection_toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let page = &self.extension_collections;
        let group = page.active();
        let available = self.collection_candidates().count();
        let count = self.collection_candidates().filter(|id| page.selected(id)).count();
        let heading = format!("{} · {}", text(group.name), text(group.summary));
        let clear = if count == 0 { text(("Select All", "Выбрать все")) } else { text(("Clear Selection", "Снять выбор")) };
        let all_installed = group.entries.iter().all(|(id, _)| self.collection_installed(id));
        let (label, action, icon, enabled) = match page.batch {
            Batch::Running => (text(("Stop After Current", "Остановить после текущего")).to_owned(), Action::Stop, "debug-stop", true),
            Batch::Stopping => (text(("Stopping…", "Остановка…")).to_owned(), Action::Stop, "debug-stop", false),
            _ if all_installed => (text(("Installed", "Установлено")).to_owned(), Action::Install, "check", false),
            _ => (format!("{} ({count})", text(("Install", "Установить"))), Action::Install, "download", count != 0),
        };
        let ink = self.foreground_or("button.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let reload = text(("Refresh", "Обновить"));
        let actions = div().flex().max_w(gpui::relative(1.)).items_center().gap(px(8.)).flex_wrap()
            .when(!page.busy() && page.state == LoadState::Ready, |buttons| buttons.child(
                self.collection_button("jde-collections-refresh", reload, Action::Reload, true, cx)
                    .size(px(32.)).child(self.icon("refresh", 17., 16., muted))))
            .when(!page.busy() && available != 0, |buttons| buttons.child(
                self.collection_button("jde-collections-select-all", clear, Action::ToggleAll, true, cx)
                    .debug_selector(|| "jde-collections-select-all".into())
                    .px(px(10.)).py(px(8.)).text_color(muted).child(clear)))
            .child(self.collection_button("jde-collections-install", label.clone(), action, enabled, cx)
                .debug_selector(|| "jde-collections-install".into())
                .px(px(14.)).py(px(8.)).text_center().font_weight(FontWeight::SEMIBOLD)
                .when(enabled, |b| b.bg(self.color("button.background")).text_color(ink))
                .when(!enabled, |b| b.bg(self.color("toolbar.hoverBackground")).text_color(muted))
                .child(self.icon(icon, 16., 16., if enabled { ink } else { muted }))
                .child(label));
        div().flex().flex_none().flex_wrap().items_center().justify_between().gap(px(10.)).mt(px(24.)).mb(px(12.))
            .child(div().font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if width > 800. { 22. } else { 18. })).line_height(px(26.)).child(heading))
            .child(actions)
    }

    fn collection_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let page = &self.extension_collections;
        let (label, retry) = match page.state {
            LoadState::Idle => (text(("Reload collections for this profile.", "Загрузите наборы для этого профиля.")), true),
            LoadState::Loading => (text(("Checking compatible extensions…", "Проверяем совместимость расширений…")), false),
            LoadState::Failed => (text(("Couldn't load this collection. Check your connection.", "Не удалось загрузить набор. Проверьте подключение.")), true),
            LoadState::NoStore => (text(("No enabled extension store.", "Нет подключённых магазинов расширений.")), true),
            LoadState::Ready if page.batch == Batch::Interrupted => (text(("Installation stopped. Installed extensions are kept.", "Установка остановлена. Установленные расширения сохранены.")), false),
            LoadState::Ready if page.catalog.is_empty() => (text(("No compatible releases in this store.", "В магазине нет совместимых версий.")), true),
            LoadState::Ready => return None,
        };
        let retry_label = text(("Retry", "Повторить"));
        Some(div().flex().flex_none().items_center().flex_wrap().gap(px(8.)).py(px(8.))
            .text_color(self.foreground_or("descriptionForeground"))
            .child(label)
            .when(retry, |row| row.child(
                self.collection_button("jde-collections-retry", retry_label, Action::Reload, true, cx)
                    .debug_selector(|| "jde-collections-retry".into()).px(px(8.)).py(px(4.))
                    .text_color(self.foreground_or("textLink.foreground")).child(retry_label))))
    }

    fn collection_row(&self, id: &'static str, hint: Label, width: f32, cx: &mut Context<Self>) -> Div {
        let page = &self.extension_collections;
        let installed = self.collection_installed(id);
        let available = self.collection_available(id);
        let checked = installed || (available && page.selected(id));
        let gallery = page.gallery(id);
        let compact = width < 740.;
        let narrow = width < 480.;
        let (publisher, slug) = id.split_once('.').unwrap_or_default();
        let title = gallery.filter(|e| !e.display_name.is_empty()).map_or(slug, |e| e.display_name.as_str());
        let publisher = gallery.filter(|e| !e.publisher_display_name.is_empty()).map_or(publisher, |e| e.publisher_display_name.as_str());
        let accent = self.foreground_or("textLink.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let selectable = available && !page.busy();
        let check = self.collection_button(format!("jde-collection-check-{id}"), title.to_owned(), Action::Toggle(id), selectable, cx)
            .debug_selector(move || format!("jde-collection-check-{id}"))
            .role(Role::CheckBox).aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .size(px(32.)).flex_none()
            .child(div().size(px(21.)).flex().items_center().justify_center().rounded(px(7.))
                .when(checked && !installed, |b| b.bg(self.color("button.background")))
                .when(!checked, |b| b.border_1().border_color(muted.opacity(if selectable { 0.9 } else { 0.3 })))
                .when(installed, |b| b.bg(self.color("toolbar.hoverBackground")))
                .when(checked, |b| b.child(self.icon("check", 16., 14., if installed { muted } else { self.foreground_or("button.foreground") }))));
        let state = if self.extensions_viewlet.installing.iter().any(|key| key.eq_ignore_ascii_case(id)) {
            text(("Installing…", "Установка…"))
        } else if self.extensions_viewlet.uninstalling.iter().any(|key| key.eq_ignore_ascii_case(id)) {
            text(("Uninstalling…", "Удаление…"))
        } else if installed {
            text(("Installed", "Установлено"))
        } else if gallery.is_some_and(|item| item.blocked) {
            text(("Blocked", "Заблокировано"))
        } else if available {
            gallery.map_or("", |e| e.version.as_str())
        } else if page.state == LoadState::Loading {
            "…"
        } else {
            text(("Unavailable", "Недоступно"))
        };
        let icon = if let Some(key) = super::extension_store::aurora_key(id) {
            self.jde_aurora_icon(key, 42.)
        } else {
            self.icon("extensions", 42., 26., muted)
        };
        let name = div().flex().flex_col().gap(px(2.)).min_w_0()
            .when(compact, |col| col.flex_1())
            .when(!compact, |col| col.w(px(if width > 1010. { 228. } else { 180. })).flex_none())
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).child(title.to_owned()))
            .child(div().truncate().text_size(px(13.)).text_color(muted).child(publisher.to_owned()))
            .when(narrow, |col| col.child(div().truncate().text_color(if installed { accent } else { muted }).child(state.to_owned())));
        let details = self.collection_button(format!("jde-collection-details-{id}"), format!("{} · {title}", text(("Details", "Подробнее"))),
                Action::Details(id), installed || gallery.is_some(), cx)
            .debug_selector(move || format!("jde-collection-details-{id}"))
            .flex_1().min_w_0().items_center().justify_start().gap(px(if narrow { 7. } else { 14. })).py(px(8.))
            .when(width >= 280., |b| b.child(icon))
            .child(name)
            .when(!compact, |b| b.child(div().flex_1().min_w_0().text_color(muted).child(text(hint))))
            .when(width >= 875., |b| {
                let mut star = div().w(px(60.)).flex().flex_none().items_center().gap(px(5.)).text_color(muted);
                if let Some(rating) = gallery.map(|g| g.rating).filter(|r| (0.01..=5.).contains(r)) {
                    let score = format!("{rating:.1}");
                    star = star.child(self.icon("star-full", 14., 13., self.foreground_or("extensionIcon.starForeground")))
                        .child(if crate::nls::is_russian() { score.replace('.', ",") } else { score });
                }
                b.child(star)
            })
            .when(!narrow, |b| b.child(div().w(px(124.)).flex_none().truncate()
                .text_color(if installed { accent } else { muted }).child(state.to_owned())))
            .when(installed || gallery.is_some(), |b| b.child(self.icon("chevron-right", 19., 15., muted).flex_none()));
        div().w_full().flex().items_center().flex_none().min_h(px(70.)).gap(px(if narrow { 4. } else { 12. }))
            .border_b_1().border_color(muted.opacity(0.13)).child(check).child(details)
    }

    pub(super) fn extension_collections_body(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = &self.extension_collections;
        let width = f32::from(page.bounds.get().size.width);
        let inset = if width >= 1150. { 44. } else if width >= 820. { 28. } else { 14. };
        let width = width - 2. * inset;
        let turn = self.service_passage("jde-extension-collections", 0, window);
        let content = div().id("jde-collections-page")
            .debug_selector(|| "jde-collections-page".into())
            .flex().flex_col().px(px(inset)).py(px(24.))
            .text_size(px(14.)).line_height(px(20.))
            .text_color(self.foreground_or("foreground"))
            .child(div().flex_none().font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if width < 500. { 22. } else { 28. })).line_height(px(34.)).mb(px(12.))
                .child(super::extension_store::collections_title()))
            .child(self.collection_navigation(cx))
            .child(turn.fade(self.collection_covers(width, cx), 0))
            .child(self.collection_toolbar(width, cx))
            .children(self.collection_notice(cx))
            .children(page.active().entries.iter().map(|&(id, hint)| self.collection_row(id, hint, width, cx)));
        div().relative().flex().flex_1().min_w_0().min_h_0()
            .bg(self.color("editor.background"))
            .child(super::panel::size_tracker(page.bounds.clone()))
            .child(self.dom_scrollable("jde-extension-collections", None, content, cx).flex_1().track_focus(&self.editor_focus))
    }
}

#[cfg(test)]
mod tests;
