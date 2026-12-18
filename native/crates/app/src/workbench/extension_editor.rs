//! The extension editor (extensionEditor.ts, media/extensionEditor.css): the header with icon, name, publisher,
//! install count, rating, description and actions; the Details, Features and Changelog tabs. Details and
//! Changelog render the extension's markdown in a webview with the upstream document styles; the Details tab
//! has the Installation, Marketplace, Categories and Resources side panel.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use exthost::stores::GalleryExtension;
use gpui::{Bounds, ClickEvent, Context, DispatchPhase, Div, FontWeight, MouseButton, Pixels, Role, ScrollDelta, ScrollEvent, ScrollHandle, Toggled, Window, canvas, div, point, prelude::*, px};
use super::markdown_document::{Sanitizer, highlight_markdown_code, render_markdown_document};
use serde_json::{Value, json};

use super::Workbench;
use super::extension_features::{self, ColumnWidths, FeatureData};
use super::hover::{HoverContent, HoverOptions};
use super::list_scroll::ListId;
use super::opener::{OpenOptions, Target};
use crate::editor::TextDocument;
use crate::extensions_model::Extension;
use crate::webview::{self, Webview};

/// The scheme of an extension editor's model: `extension:<id>` (ExtensionsInput `resource`).
pub const EXTENSION_EDITOR_SCHEME: &str = "extension";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Details,
    Features,
    Changelog,
}

impl Tab {
    fn label(self) -> &'static str {
        if cfg!(feature = "jde-ui") {
            match (self, crate::nls::is_russian()) {
                (Self::Details, true) => "Обзор",
                (Self::Details, false) => "Overview",
                (Self::Features, true) => "Возможности",
                (Self::Features, false) => "Features",
                (Self::Changelog, true) => "Изменения",
                (Self::Changelog, false) => "Changelog",
            }
        } else {
            crate::nls::tr(match self {
                Self::Details => "Details",
                Self::Features => "Features",
                Self::Changelog => "Changelog",
            })
        }
    }
}

/// A loaded markdown document: `None` while loading, `Err` with the "No README available." text.
type Markdown = Option<Result<String, ()>>;

/// Text-only hosts get an inert excerpt, never a link handler or raw HTML.
fn markdown_excerpt(source: &str) -> String {
    use crate::markdown::{Block, MarkdownString, parse, plain_text};
    let prefix = &source[..source.floor_char_boundary(source.len().min(2048))];
    let blocks = parse(&MarkdownString { value: prefix, is_trusted: &Value::Null, support_theme_icons: false });
    let mut lines = Vec::new();
    for block in &blocks {
        match block {
            Block::Heading(_, line) => lines.push(format!("# {}", line.text)),
            Block::List { start, items } => {
                for (i, item) in items.iter().enumerate() {
                    let marker = start.map_or_else(|| "•".to_owned(), |n| format!("{}.", n + i as u64));
                    lines.push(format!("{marker} {}", plain_text(item)));
                }
            }
            other => lines.push(plain_text(std::slice::from_ref(other))),
        }
    }
    lines.join("\n")
}

/// Only a visit to Features needs the gallery's package.json. An installed copy always wins.
enum GalleryManifest {
    Idle,
    Loading,
    Loaded(Option<Value>),
    Failed,
}

pub struct ExtensionEditor {
    pub id: String,
    pub path: PathBuf,
    /// The gallery entry the editor was opened with, kept for an extension that is not installed.
    pub gallery: Option<GalleryExtension>,
    pub tab: Tab,
    gallery_manifest: GalleryManifest,
    /// Wide editors start with the metadata visible, split editors show the README first.
    show_metadata: Option<bool>,
    readme: Markdown,
    changelog: Markdown,
    has_local_changelog: bool,
    /// The webview of the shown markdown tab and the tab it shows.
    webview: Option<(Tab, Webview)>,
    /// The selected feature of the Features tab.
    feature: usize,
    /// The feature table's row under the mouse (`tr:not(:first-child):hover`).
    pub(super) hovered_feature_row: Option<usize>,
    /// The box the selected feature's table fits to the width of (`table.parentElement`), as last drawn.
    feature_content: Rc<Cell<Bounds<Pixels>>>,
    /// The column widths of the feature table drawn last, by its feature's id: the manifest does not change.
    feature_columns: RefCell<Option<(&'static str, Vec<ColumnWidths>)>>,
    /// The page, which scrolls when its header takes more than half of it (`layoutPage`), and its header, as last drawn.
    page: ScrollHandle,
    page_bounds: Rc<Cell<Bounds<Pixels>>>,
    header_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Whether the webview of the markdown tab shows the start of its content (`isScrolledToStart`).
    webview_at_start: bool,
}

/// The page's `ListId::Page`: its scrollbar and its wheel.
const EXTENSION_PAGE: &str = "extension-page";
const BOOKMARK_PREFIX: &str = "jde.extensions.bookmark.";

impl ExtensionEditor {
    fn narrow_inspector(&self) -> bool {
        cfg!(feature = "jde-ui") && self.page_bounds.get().size.width < px(680.)
    }

    fn metadata_visible(&self) -> bool {
        self.show_metadata.unwrap_or_else(|| !self.narrow_inspector())
    }

    fn metadata_only(&self) -> bool {
        self.tab == Tab::Details && self.narrow_inspector() && self.metadata_visible()
    }
}

impl Workbench {
    pub(super) fn bookmarked_extension_ids(&self) -> Vec<String> {
        self.profile_storage.lock().unwrap().items_with_prefix(BOOKMARK_PREFIX)
            .filter_map(|(key, _)| key.strip_prefix(BOOKMARK_PREFIX).map(str::to_owned))
            .collect()
    }

    fn toggle_extension_bookmark(&mut self, id: &str, cx: &mut Context<Self>) {
        let key = format!("{BOOKMARK_PREFIX}{}", id.to_lowercase());
        let mut storage = self.profile_storage.lock().unwrap();
        let saved = storage.get(&key).is_some();
        if saved {
            storage.delete(&key);
        } else {
            storage.set(&key, "true".into());
        }
        drop(storage);
        self.aria_status(match (crate::nls::is_russian(), saved) {
            (true, false) => "Расширение сохранено",
            (true, true) => "Расширение удалено из сохранённых",
            (false, false) => "Extension bookmarked",
            (false, true) => "Extension bookmark removed",
        });
        cx.notify();
    }

    /// `openExtension`: the extension's editor, reused when it is open; a click in the list opens it as preview.
    pub(super) fn open_extension_editor(&mut self, extension: Extension, preview: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = extension.identifier().id;
        let path = PathBuf::from(id.to_lowercase());
        // editorGroupFinder.ts `handleModalEditorPart`: an editor opened without preserveFocus closes the modal.
        if !preview {
            self.close_modal_editor(window, cx);
        }
        self.leave_locked_group(EXTENSION_EDITOR_SCHEME, &path);
        if let Some(index) = self.editors.editors.iter().position(|editor| editor.document().is(EXTENSION_EDITOR_SCHEME, &path)) {
            self.editors.activate(index);
        } else {
            let document = TextDocument::from_text(EXTENSION_EDITOR_SCHEME, &path, "", "utf8".into(), None, &self.languages, &self.settings.lock().unwrap());
            self.extension_editors.retain(|editor| editor.path != path);
            self.extension_editors.push(ExtensionEditor { id: id.clone(), path: path.clone(), gallery: extension.gallery.clone(), tab: Tab::Details, gallery_manifest: GalleryManifest::Idle, show_metadata: None, readme: None, changelog: None, has_local_changelog: false, webview: None, feature: 0, hovered_feature_row: None, feature_content: Rc::default(), feature_columns: RefCell::default(), page: ScrollHandle::new(), page_bounds: Rc::default(), header_bounds: Rc::default(), webview_at_start: true });
            self.editors.open(document, preview);
        }
        self.editors_changed(cx);
        self.load_extension_markdown(&path, Tab::Details, window, cx);
        cx.notify();
    }

    /// `extension.open` for an id not installed and not in a view: the gallery entry first.
    pub(super) fn open_gallery_extension_editor(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let stores = self.stores.clone();
        let fetch = cx.background_executor().spawn(async move {
            let info = exthost::stores::ExtensionInfo { id, uuid: None, version: None, pre_release: false };
            stores.get_extensions(&[info], false)
        });
        cx.spawn_in(window, async move |workbench, cx| {
            let Ok(found) = fetch.await else { return };
            let _ = workbench.update_in(cx, |workbench, window, cx| {
                let Some(gallery) = found.into_iter().next() else { return };
                let local = workbench.local_extensions();
                let extension = Extension { local: None, gallery: Some(gallery.clone()), state: crate::extensions_model::ExtensionState::Uninstalled, enablement: crate::extension_enablement::EnablementState::EnabledGlobally, running: false, restart_required: false };
                let extension = local.into_iter().find(|local| local.identifier().id.eq_ignore_ascii_case(&gallery.id)).map(|local| Extension { gallery: Some(gallery), ..local }).unwrap_or(extension);
                workbench.open_extension_editor(extension, false, window, cx);
            });
        })
        .detach();
    }

    /// The editor's extension as the workbench now knows it.
    fn editor_extension(&self, editor: &ExtensionEditor) -> Option<Extension> {
        let mut extension = self.find_extension(&editor.id)?;
        if extension.gallery.is_none() {
            extension.gallery = editor.gallery.clone();
        }
        Some(extension)
    }

    /// After a change: editors whose extension was uninstalled keep their gallery entry; the markdown stays.
    pub(super) fn refresh_extension_editors(&mut self) {
        let open: Vec<PathBuf> = self.editors.editors.iter().filter(|editor| editor.document().scheme == EXTENSION_EDITOR_SCHEME).map(|editor| editor.document().path.clone()).collect();
        self.extension_editors.retain(|editor| open.contains(&editor.path));
    }

    /// The README or CHANGELOG: the installed copy's file, else the gallery asset (`ExtensionEditor.extensionReadme`).
    fn load_extension_markdown(&mut self, path: &Path, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.extension_editors.iter().find(|editor| editor.path == path) else { return };
        let loaded = match tab {
            Tab::Details => editor.readme.is_some(),
            Tab::Changelog => editor.changelog.is_some(),
            Tab::Features => true,
        };
        if loaded {
            return;
        }
        let Some(extension) = self.editor_extension(editor) else { return };
        let local = extension.local.as_ref().map(|local| local.location.clone());
        let gallery = extension.gallery.clone();
        let name = if tab == Tab::Details { "readme" } else { "changelog" };
        let stores = self.stores.clone();
        let excerpt = cfg!(feature = "jde-ui") && !crate::webview::supported();
        let fetch = cx.background_executor().spawn(async move {
            // Probe the folder once alongside its README, never on a hover or a menu redraw.
            let has_changelog = local.as_deref().is_some_and(|folder| local_markdown_path(folder, "changelog").is_some());
            let text = local.as_deref().and_then(|folder| local_markdown(folder, name)).ok_or(()).or_else(|_| {
                let gallery_extension = gallery.ok_or(())?;
                let text = if name == "readme" { stores.get_readme(&gallery_extension) } else { stores.get_changelog(&gallery_extension) };
                text.map_err(|_| ())
            });
            let text = text.map(|s| if excerpt { markdown_excerpt(&s) } else { s });
            (text.and_then(|text| if text.trim().is_empty() { Err(()) } else { Ok(text) }), has_changelog)
        });
        let identity = editor.page_bounds.clone();
        cx.spawn_in(window, async move |workbench, cx| {
            let (text, has_changelog) = fetch.await;
            let _ = workbench.update(cx, |workbench, cx| {
                let Some(editor) = workbench.extension_editors.iter_mut().find(|editor| Rc::ptr_eq(&editor.page_bounds, &identity)) else { return };
                editor.has_local_changelog = has_changelog;
                match tab {
                    Tab::Details => editor.readme = Some(text),
                    _ => editor.changelog = Some(text),
                }
                if editor.tab == tab {
                    editor.webview = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_extension_tab(&mut self, path: &Path, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.extension_editors.iter_mut().find(|editor| editor.path == path) {
            editor.tab = tab;
            editor.webview = None;
        }
        if tab == Tab::Features {
            self.load_gallery_manifest(path, window, cx);
        } else {
            self.load_extension_markdown(path, tab, window, cx);
        }
        cx.notify();
    }

    fn load_gallery_manifest(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.extension_editors.iter_mut().find(|editor| editor.path == path) else { return };
        if !matches!(editor.gallery_manifest, GalleryManifest::Idle | GalleryManifest::Failed)
            || self.extensions_viewlet.installed.iter().any(|entry| entry.id.eq_ignore_ascii_case(&editor.id)) {
            return;
        }
        let Some(gallery) = editor.gallery.as_ref().filter(|gallery| gallery.manifest.is_some()).cloned() else { return };
        editor.gallery_manifest = GalleryManifest::Loading;
        // A preview can be closed and reopened at the same path before the reply.
        let identity = editor.page_bounds.clone();
        let stores = self.stores.clone();
        let fetch = cx.background_executor().spawn(async move { stores.get_manifest(&gallery) });
        cx.spawn_in(window, async move |workbench, cx| {
            let result = fetch.await;
            let _ = workbench.update(cx, |workbench, cx| {
                let Some(editor) = workbench.extension_editors.iter_mut().find(|editor| Rc::ptr_eq(&editor.page_bounds, &identity)) else { return };
                editor.gallery_manifest = match result {
                    Ok(value) => GalleryManifest::Loaded(value),
                    Err(_) => GalleryManifest::Failed,
                };
                if editor.tab == Tab::Features {
                    cx.notify();
                }
            });
        }).detach();
    }

    /// Runs each render: the active extension editor's markdown has its webview, the others none.
    pub(super) fn update_extension_editor_webviews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_editors.is_empty() || !crate::webview::supported() {
            return;
        }
        let active = self.editors.active().filter(|editor| editor.document().scheme == EXTENSION_EDITOR_SCHEME).map(|editor| editor.document().path.clone());
        let covered = self.webview_covered();
        let mut pending = None;
        for (index, editor) in self.extension_editors.iter_mut().enumerate() {
            if active.as_deref() != Some(editor.path.as_path()) || editor.tab == Tab::Features {
                editor.webview = None;
            } else if let Some((_, webview)) = &editor.webview {
                if covered || editor.metadata_only() {
                    webview.hide();
                }
            } else if !editor.metadata_only() {
                pending = Some(index);
            }
        }
        // Only a new document needs syntax colors, a webview bridge and a rendered README.
        let Some(index) = pending else { return };
        let editor = &self.extension_editors[index];
        let markdown = if editor.tab == Tab::Details { &editor.readme } else { &editor.changelog };
        let Some(Ok(text)) = markdown else { return };
        let styles = self.extension_markdown_styles();
        let tokens_css = self.tokens_css();
        let theme_styles = self.webview_theme_styles();
        let pre = self.app_root.join("src/vs/workbench/contrib/webview/browser/pre");
        let id = format!("extension-editor-{}", editor.id.to_lowercase());
        let sanitizer = if is_builtin(&self.extensions_viewlet.installed, &editor.id) { &BUILTIN_README_SANITIZER } else { &README_SANITIZER };
        let html = render_body(styles, &tokens_css, &render_markdown_document(text, sanitizer, |code, lang| highlight_markdown_code(&self.languages, &self.theme, code, lang)));
        let title = if editor.tab == Tab::Details { crate::nls::tr("Readme") } else { crate::nls::tr("Changelog") };
        let origin = webview_origin(&editor.id);
        let events = self.webview_events(window, cx);
        let mut webview = Webview::new(window, &id, &origin, "", pre, Vec::new(), events);
        webview.send("styles", theme_styles);
        // allowScripts: WebKit runs no listener in a frame sandboxed without scripts, so the host page's link clicks
        // (pre/index.html `handleInnerClick`) never fire; the CSP's `script-src 'none'` still blocks the readme's own.
        webview.send("content", json!({ "contents": html, "title": title, "options": { "allowMultipleAPIAcquire": false, "allowScripts": true, "allowForms": false }, "state": Value::Null, "cspSource": "'self' https://*.vscode-cdn.net", "confirmBeforeClose": "keyboardOnly" }));
        let editor = &mut self.extension_editors[index];
        editor.webview = Some((editor.tab, webview));
        editor.webview_at_start = true;
    }

    /// A webview event of an extension editor.
    pub(super) fn handle_extension_editor_event(&mut self, id: &str, channel: &str, data: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.extension_editors.iter_mut().find(|editor| format!("extension-editor-{}", editor.id.to_lowercase()) == id) else { return };
        if channel == "did-click-link" {
            let extension_id = editor.id.clone();
            return self.open_extension_readme_link(&extension_id, data["uri"].as_str().unwrap_or_default(), window, cx);
        }
        match channel {
            "did-scroll" => editor.webview_at_start = data["scrollYPercentage"].as_f64().is_some_and(|progress| progress <= 0.),
            // extensionEditor.ts `onDidWheel`: the webview takes its wheel, so only one it cannot scroll for, up from its
            // start, scrolls the page.
            "did-scroll-wheel" => {
                let delta = |key: &str| -data[key].as_f64().unwrap_or_default() as f32;
                let (x, y) = (delta("deltaX"), delta("deltaY"));
                if editor.webview_at_start && y > 0. && y.abs() >= x.abs() {
                    let delta = if data["deltaMode"] == 1 { ScrollDelta::Lines(point(x, y)) } else { ScrollDelta::Pixels(point(px(x), px(y))) };
                    self.list_wheel(ListId::Page(EXTENSION_PAGE), &ScrollEvent { delta, ..ScrollEvent::default() }, window, cx);
                }
                return;
            }
            _ => {}
        }
        let Some((_, webview)) = &mut editor.webview else { return };
        match channel {
            "webview-ready" => webview.did_become_ready(),
            "did-focus" => {
                webview.take_keyboard();
                window.blur(cx);
            }
            _ => {}
        }
    }

    /// extensionEditor.ts `onDidClickLink`: web and mail links open; a built-in extension's readme may also run
    /// Show Release Notes.
    fn open_extension_readme_link(&mut self, extension_id: &str, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let builtin = is_builtin(&self.extensions_viewlet.installed, extension_id);
        let (scheme, rest) = link.split_once(':').unwrap_or_default();
        let command = rest.split_once('?').map_or(rest, |(command, _)| command);
        let options = match scheme {
            "http" | "https" | "mailto" => OpenOptions::default(),
            "command" if builtin && command == "update.showCurrentReleaseNotes" => OpenOptions { allow_commands: true, ..OpenOptions::default() },
            _ => return,
        };
        drop(self.open_link(Target::Text(link.into()), options, window, cx));
    }

    /// `ExtensionsInput.getName`: "Extension: <display name>".
    pub(super) fn extension_editor_name(&self, path: &Path) -> String {
        let editor = self.extension_editors.iter().find(|editor| editor.path == path);
        let name = editor.and_then(|editor| self.editor_extension(editor)).map(|extension| extension.display_name().to_owned());
        let name = name.unwrap_or_else(|| path.to_string_lossy().into_owned());
        if cfg!(feature = "jde-ui") { name } else { crate::nls::tr("Extension: {0}").replace("{0}", &name) }
    }

    /// The body of an extension editor (extensionEditor.css `.extension-editor`).
    pub(super) fn extension_editor_body(&self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.extension_editors.iter().find(|editor| editor.path == path) else { return div().flex_1() };
        let Some(extension) = self.editor_extension(editor) else { return div().flex_1() };
        let manifest = extension.local.as_ref().map(|local| &*local.description).or_else(|| {
            if let GalleryManifest::Loaded(value) = &editor.gallery_manifest { value.as_ref() } else { None }
        });
        let has_changelog = editor.has_local_changelog || extension.gallery.as_ref().is_some_and(|gallery| gallery.changelog.is_some());
        let mut tabs = vec![(Tab::Details, Tab::Details.label())];
        if manifest.is_some() || extension.gallery.as_ref().is_some_and(|gallery| gallery.manifest.is_some()) {
            tabs.push((Tab::Features, Tab::Features.label()));
        }
        if has_changelog {
            tabs.push((Tab::Changelog, Tab::Changelog.label()));
        }
        let content = match editor.tab {
            Tab::Details => self.extension_details(editor, &extension, cx),
            Tab::Changelog => self.extension_markdown_area(editor.webview.as_ref().map(|(_, webview)| webview), &editor.changelog, crate::nls::tr("No Changelog available.")),
            Tab::Features => self.extension_features(editor, &extension, manifest, window, cx),
        };
        // extensionEditor.ts `layoutPage`: past half of the page, the header scrolls away and the tabs fill the page.
        let page_height = editor.page_bounds.get().size.height;
        let scrolls = editor.header_bounds.get().size.height > page_height / 2.;
        // The native README webview stays at its measured position as tabs change.
        let content = div().flex_1().min_h_0().flex().child(content);
        #[cfg(feature = "jde-ui")]
        let content = self.section_passage("jde-extension-tab", editor.tab as usize, window).fade(content, 0);
        let body = div()
            .debug_selector(|| "extension-editor-body".into())
            .min_h_0()
            .flex()
            .flex_col()
            .map(|body| if scrolls { body.flex_none().h(page_height) } else { body.flex_1() })
            .child(self.extension_navbar(path, editor.tab, &tabs, cx))
            .child(content);
        let compact = cfg!(feature = "jde-ui") && (window.viewport_size().height < px(700.) || editor.narrow_inspector());
        let header = self.extension_editor_header(editor, &extension, compact, cx).relative().child(super::panel::size_tracker(editor.header_bounds.clone()));
        #[cfg(feature = "jde-ui")]
        let (header, body) = {
            let model = self.editors.pane_editor().map_or(0, |e| e.model_id as usize);
            let turn = self.service_passage("jde-extension-page", model, window);
            // The wheel handler uses the measured header edge from the first draw.
            // Translating it would change how much scroll the active tab receives.
            (turn.fade(header, 0), turn.fade(body, 1))
        };
        let page = div().id(EXTENSION_PAGE).flex_1().min_h_0().flex().flex_col().overflow_hidden().track_scroll(&editor.page)
            .map(|page| if cfg!(feature = "jde-ui") { page.w(gpui::relative(0.9)).max_w(px(if compact { 1280. } else { 976. })).mx_auto() } else { page.mx(px(16.)) })
            .child(header)
            .child(body);
        div()
            .debug_selector(|| "extension-editor-page".into())
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .child(self.extension_page_wheel(cx))
            .child(super::panel::size_tracker(editor.page_bounds.clone()))
            .child(page)
            .child(self.page_scroll_layer(EXTENSION_PAGE, &editor.page, cx))
    }

    /// extensionEditor.ts `scrollsPageDown`: scrolling down scrolls the header out of view before what is under the
    /// pointer. Painted before the tabs, so its capture-phase wheel runs before theirs.
    fn extension_page_wheel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let workbench = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) || event.modifiers.control || event.modifiers.shift {
                        return;
                    }
                    workbench.update(cx, |workbench, cx| {
                        if scrolls_down(event) && workbench.list_takes_wheel(ListId::Page(EXTENSION_PAGE), event) {
                            cx.stop_propagation();
                            workbench.list_wheel(ListId::Page(EXTENSION_PAGE), event, window, cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn inspector_actions(&self, editor: &ExtensionEditor, size: f32, cx: &mut Context<Self>) -> Div {
        let id = editor.id.clone();
        let saved = self.profile_storage.lock().unwrap().get(&format!("{BOOKMARK_PREFIX}{}", id.to_lowercase())).is_some();
        let show_info = editor.tab == Tab::Details && editor.metadata_visible();
        let ru = crate::nls::is_russian();
        let save_title = match (ru, saved) {
            (true, false) => "Сохранить расширение",
            (true, true) => "Убрать из сохранённых",
            (false, false) => "Bookmark Extension",
            (false, true) => "Remove Bookmark",
        };
        let info_title = match (ru, show_info) {
            (true, false) => "Сведения о расширении",
            (true, true) => "Скрыть сведения",
            (false, false) => "Extension Information",
            (false, true) => "Hide Information",
        };
        let button = |icon: &'static str, title: &'static str, selected: bool| {
            let color = self.foreground_or(if selected { "textLink.foreground" } else { "icon.foreground" });
            self.icon(icon, size, 18., color)
                .id(icon)
                .role(Role::Button)
                .aria_label(title)
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .rounded(px(10.))
                .cursor_pointer()
                .bg(color.opacity(if selected { 0.12 } else { 0.07 }))
                .hover(|item| item.bg(self.color("toolbar.hoverBackground")))
                .child(self.hover_target(icon, HoverContent::Text(title.into()), HoverOptions::action_item()))
        };
        let bookmark = button("bookmark", save_title, saved)
            .debug_selector(|| "extension-bookmark".into())
            .on_click(cx.listener(move |workbench, _: &ClickEvent, _, cx| workbench.toggle_extension_bookmark(&id, cx)));
        let path = editor.path.clone();
        let info = button("info", info_title, show_info)
            .debug_selector(|| "extension-information".into())
            .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                if let Some(editor) = workbench.extension_editors.iter_mut().find(|editor| editor.path == path) {
                    editor.show_metadata = Some(!show_info);
                    if editor.tab != Tab::Details {
                        workbench.switch_extension_tab(&path, Tab::Details, window, cx);
                    }
                    cx.notify();
                }
            }));
        const BAR: &str = "jde-extension-inspector";
        self.action_bar(BAR, false, div().flex().gap(px(9.)), cx)
            .child(self.action_bar_item(BAR, "bookmark", bookmark, cx))
            .child(self.action_bar_item(BAR, "info", info, cx))
    }

    fn extension_editor_header(&self, editor: &ExtensionEditor, extension: &Extension, compact: bool, cx: &mut Context<Self>) -> Div {
        let preview = cfg!(feature = "jde-ui");
        let description_color = self.foreground_or("foreground");
        let muted = self.foreground_or("descriptionForeground");
        let narrow = editor.narrow_inspector();
        let action_size = if compact { 34. } else { 37. };
        let mut subtitle = div().pt(px(6.)).line_height(px(20.)).flex().flex_wrap().items_center();
        let entry = |content: Div, last: bool| {
            content.when(!last && !preview, |content| content.border_r_1().border_color(gpui::rgba(0x808080b3)).mr(px(14.)).pr(px(14.)))
        };
        let install_count = extension.install_count().filter(|count| *count > 0.);
        let rating = extension.rating().filter(|_| extension.gallery.is_some());
        subtitle = subtitle.child(entry(div().when(preview, |label| label.text_color(self.foreground_or("textLink.foreground")).min_w_0().truncate())
            .child(extension.publisher_display_name().to_owned()), install_count.is_none() && rating.is_none()));
        if preview {
            subtitle = subtitle.gap(px(10.)).text_color(muted);
            let dot = || div().size(px(3.)).rounded_full().bg(muted);
            if let Some(rating) = rating.filter(|rating| *rating > 0.) {
                let value = format!("{rating:.1}");
                let value = if crate::nls::is_russian() { value.replace('.', ",") } else { value };
                let mut score = div().flex().gap(px(5.)).items_center().child(self.icon("star-full", 14., 14., self.color("extensionIcon.starForeground"))).child(value);
                if let Some(count) = extension.rating_count().filter(|count| *count > 0.) {
                    score = score.relative().child(self.hover_target("extension-rating", HoverContent::Text(format!("{rating:.1} ★ ({})", group_thousands(count as u64))), HoverOptions::mouse()));
                }
                subtitle = subtitle.child(dot()).child(score);
            }
            if let Some(count) = install_count {
                subtitle = subtitle.child(dot()).child(div().flex().gap(px(5.)).items_center().child(self.icon("cloud-download", 16., 16., muted)).child(group_thousands(count as u64)));
            }
        }
        if let Some(count) = install_count.filter(|_| !preview) {
            subtitle = subtitle.child(entry(div().flex().items_center().child(self.icon("cloud-download", 16., 16., description_color)).child(div().ml(px(6.)).child(group_thousands(count as u64))), rating.is_none()));
        }
        if let Some(rating) = rating.filter(|_| !preview) {
            let rating = (rating * 2.).round() / 2.;
            let star = self.color("extensionIcon.starForeground");
            let mut stars = div().flex().items_center();
            for index in 1..=5 {
                let icon = match () {
                    _ if rating >= index as f64 => "star-full",
                    _ if rating >= index as f64 - 0.5 => "star-half",
                    _ => "star-empty",
                };
                stars = stars.child(self.icon(icon, 16., 16., star).when(icon == "star-empty", |star| star.opacity(0.75)));
            }
            if let Some(count) = extension.rating_count().filter(|count| *count > 0.) {
                stars = stars.child(div().pl(px(1.)).child(format!(" ({count})")));
            }
            subtitle = subtitle.child(stars);
        }
        let mut actions = div().mt(px(10.)).flex().flex_wrap().items_center().when(preview, |row| row.mt(px(if compact { 8. } else { 16. })).gap(px(9.)));
        for button in self.extension_buttons(extension, true) {
            actions = actions.child(self.extension_button(button, if preview { action_size } else { 22. }, cx).when(!preview, |button| button.mr(px(6.))));
        }
        if preview {
            actions = actions.child(self.inspector_actions(editor, action_size, cx));
        }
        // `ToggleAutoUpdateForExtensionAction.update`: not for built-ins, nor for a disabled one while auto update is on.
        if !extension.is_builtin() && !(self.auto_update_on() && !extension.enablement.is_enabled()) {
            let checked = self.is_auto_update_enabled_for(extension);
            let id = extension.identifier().id;
            actions = actions.child(
                div()
                    .id("extension-auto-update")
                    .role(Role::CheckBox)
                    .aria_label(crate::nls::tr("Auto Update"))
                    .aria_toggled(if checked { Toggled::True } else { Toggled::False })
                    .cursor_pointer()
                    .mr(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .size(px(18.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(self.color("checkbox.border"))
                            .bg(self.color("checkbox.background"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(preview, |checkbox| checkbox.rounded(px(5.)))
                            .when(preview && checked, |checkbox| checkbox.bg(self.color("button.background")).border_color(self.color("button.background")))
                            .when(checked, |checkbox| checkbox.child(self.icon("check", 16., 16., self.foreground_or(if preview { "button.foreground" } else { "checkbox.foreground" })))),
                    )
                    .child(crate::nls::tr("Auto Update"))
                    .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| {
                        drop(workbench.execute_command("workbench.extensions.action.toggleAutoUpdateForExtension", vec![json!(id)], window, cx));
                    })),
            );
        }
        // `ExtensionEditorManageExtensionAction` shows for every state.
        {
            let id = extension.identifier().id;
            actions = actions.child(self.icon("gear", 22., 16., self.foreground_or("icon.foreground")).id("extension-editor-manage").rounded(px(4.)).cursor_pointer()
                .when(preview, |gear| gear.size(px(action_size)).rounded(px(10.)).role(Role::Button).aria_label(crate::nls::tr("Manage"))
                    .hover(|g| g.bg(self.color("toolbar.hoverBackground"))))
                .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |workbench, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let Some(extension) = workbench.find_extension(&id) else { return };
                    workbench.show_manage_extension_menu(extension, true, event.position, window, cx);
                }),
            ));
        }
        let mut title = div().flex().items_center().when(preview, |title| title.flex_wrap()).child(div().text_size(px(26.)).line_height(px(30.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap()
            .when(preview, |heading| heading.min_w_0().truncate().font_family("JDE Halo Display").when(!compact, |title| title.text_size(px(32.)).line_height(px(37.))))
            .child(extension.display_name().to_owned()));
        if preview && !extension.version().is_empty() {
            title = title.child(div().debug_selector(|| "extension-version".into()).ml(px(10.)).text_color(muted).text_size(px(13.)).min_w_0().truncate().child(format!("v{}", extension.version())));
        }
        if extension.is_builtin() {
            title = title.child(div().ml(px(10.)).text_size(px(10.)).italic().child(crate::nls::tr("Built-In")));
        }
        // extensionEditor.ts `VersionWidget`: a `code.version` "pre-release" only for an installed pre-release.
        if extension.pre_release() {
            title = title.child(div().ml(px(10.)).whitespace_nowrap().font_family("Menlo").text_size(px(13.)).child(if preview && crate::nls::is_russian() { "предварительная версия" } else { "pre-release" }));
        }
        div()
            .flex_none()
            .flex()
            .pt(px(20.))
            .pb(px(12.))
            .pl(px(20.))
            .overflow_hidden()
            .text_size(px(14.))
            .when(preview, |header| header.pt(px(38.)).pb(px(23.)).pl(px(0.)).items_start())
            .when(compact, |header| header.pt(px(14.)).pb(px(9.)).line_height(px(18.)))
            .map(|header| if preview {
                let size = if narrow { 52. } else if compact { 76. } else { 112. };
                header.child(div().flex_none().mt(px(6.)).size(px(size)).rounded(px(15.)).overflow_hidden().child(self.jde_extension_icon(extension, size)))
            } else {
                header.child(self.extension_icon(extension, 128.))
            })
            .child(div().pl(px(if preview && !narrow { 28. } else { 12. })).min_w_0().overflow_hidden().child(title).child(subtitle)
                .child(div().mt(px(10.)).when(preview && !compact, |desc| desc.text_size(px(15.)).line_height(px(23.))).child(extension.description().to_owned())).child(actions))
    }

    /// Keep a full-size target for each tab as narrow groups wrap the labels.
    fn extension_navbar(&self, path: &Path, active: Tab, tabs: &[(Tab, &'static str)], cx: &mut Context<Self>) -> Div {
        let preview = cfg!(feature = "jde-ui");
        let accent = self.foreground_or("textLink.foreground");
        let mut navbar = div().h(px(37.)).flex_none().flex().pl(px(20.)).border_b_1().border_color(self.color("panelSection.border"))
            .when(preview, |nav| nav.pl(px(0.)).h_auto().flex_wrap().gap_x(px(23.)).border_color(self.foreground_or("foreground").opacity(0.13)));
        for (tab, label) in tabs.iter().copied() {
            let checked = tab == active;
            let path = path.to_owned();
            let foreground = if checked { self.foreground_or("panelTitle.activeForeground") } else { self.foreground_or("panelTitle.inactiveForeground") };
            let hover = self.foreground_or("panelTitle.activeForeground");
            navbar = navbar.child(
                div()
                    .id(label)
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(checked)
                    .cursor_pointer()
                    .h_full()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(foreground)
                    .hover(move |tab| tab.text_color(hover))
                    .when(checked, |tab| tab.border_b_1().border_color(self.color("panelTitle.activeBorder")))
                    .when(preview, |item| item.px(px(2.)).h(px(48.)).text_size(px(15.)).when(checked, |item| item.border_b_2().text_color(accent).border_color(accent)))
                    .child(if preview { label.to_owned() } else { label.to_uppercase() })
                    .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| workbench.switch_extension_tab(&path, tab, window, cx))),
            );
        }
        navbar
    }

    /// On narrow splits Information swaps with the README rather than squeezing it.
    fn extension_details(&self, editor: &ExtensionEditor, extension: &Extension, cx: &mut Context<Self>) -> Div {
        let preview = cfg!(feature = "jde-ui");
        if editor.metadata_only() {
            return self.additional_details(extension, cx).flex_1().min_w_0().mt(px(12.));
        }
        let webview = editor.webview.as_ref().filter(|(tab, _)| *tab == Tab::Details).map(|(_, webview)| webview);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .when(preview, |body| body.pt(px(19.)).gap(px(26.)))
            .child(div().flex_1().min_w_0().when(!preview, |main| main.max_w(gpui::relative(0.75))).mx_auto().h_full().flex().child(self.extension_markdown_area(webview, &editor.readme, crate::nls::tr("No README available."))))
            .when(editor.metadata_visible(), |body| body.child(div().w(gpui::relative(if preview { 0.235 } else { 0.25 })).min_w(px(if preview { 213. } else { 175. })).h_full().child(self.additional_details(extension, cx))))
    }

    /// A markdown tab: the webview placed over an empty box, or the no-content text.
    fn extension_markdown_area(&self, webview: Option<&Webview>, markdown: &Markdown, no_content: &str) -> Div {
        if let Some(Err(())) = markdown {
            return div().flex_1().child(div().ml(px(20.)).mt(px(13.)).child(no_content.to_owned()));
        }
        if cfg!(feature = "jde-ui") && webview.is_none() {
            let Some(Ok(text)) = markdown else {
                return div().flex_1().p(px(16.)).text_color(self.foreground_or("descriptionForeground")).child(if crate::nls::is_russian() { "Загрузка…" } else { "Loading…" });
            };
            // A host without embedded webviews can still show the start of the actual README.
            // Bound both bytes and lines so a huge, unbroken document cannot stall the workbench.
            let prefix = &text[..text.floor_char_boundary(text.len().min(2048))];
            let mut plain = div().id("extension-document-preview").flex_1().min_w_0().p(px(12.)).overflow_y_scroll();
            for line in prefix.lines().filter(|line| !line.trim().is_empty()).take(12) {
                let title = line.starts_with('#');
                let text = line.trim_start_matches('#').trim();
                plain = plain.child(div().mb(px(10.)).text_size(px(14.)).line_height(px(22.))
                    .when(title, |d| d.font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).line_height(px(29.)))
                    .child(text.to_owned()));
            }
            return div().flex().flex_1().min_w_0().min_h_0().child(plain);
        }
        // `place` unhides the view: a covered one stays hidden.
        let view = webview.filter(|_| !self.webview_covered()).map(Webview::view);
        div().flex_1().min_h_0().h_full().child(
            canvas(
                move |bounds, window, cx| {
                    if let Some(view) = &view {
                        // `createWebviewAnchor`: over the part the page shows, which a scrolled page cuts at its bottom.
                        webview::place(view, window, bounds.intersect(&window.content_mask().bounds), cx);
                    }
                },
                |_, _, _, _| {},
            )
            .size_full(),
        )
    }

    /// `AdditionalDetailsWidget`: Installation, Marketplace, Categories and Resources.
    fn additional_details(&self, extension: &Extension, cx: &mut Context<Self>) -> Div {
        let preview = cfg!(feature = "jde-ui");
        let muted = self.foreground_or("descriptionForeground");
        let heading = |title: &str| div().text_size(px(15.6)).pb(px(12.)).when(preview, |d| d.font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD).text_size(px(16.)).pb(px(7.))).child(title.to_owned());
        let profile = self.user_data_profiles.state.as_ref().filter(|_| preview).map(|state| {
            (if crate::nls::is_russian() { "Профиль" } else { "Profile" }, super::user_data_profile::profile_label(&state.current).to_owned(), false)
        });
        let mut sections: Vec<Div> = Vec::new();
        let rows = |title: &str, entries: Vec<(&str, String, bool)>| {
            let mut info = div().flex().flex_col();
            for (index, (name, value, code)) in entries.into_iter().enumerate() {
                if preview {
                    let value = gpui::SharedString::from(value);
                    let value = div().relative().min_w_0().truncate().when(code, |d| d.font_family("JDE Halo Mono"))
                        .child(self.cut_off_text_hover(gpui::SharedString::from(format!("extension-meta-{title}-{index}")), value.clone(), HoverOptions::mouse()))
                        .child(value);
                    info = info.child(div().py(px(4.)).flex().flex_col().gap(px(2.)).text_size(px(13.)).child(div().text_size(px(12.)).text_color(muted).child(name.to_owned())).child(value));
                    continue;
                }
                let value = div().when(code, |d| d.font_family("Menlo")).child(value);
                info = info.child(
                    div().text_size(px(11.7)).flex().gap(px(6.)).px(px(4.)).py(px(2.)).when(index % 2 == 0, |row| row.bg(gpui::rgba(0x8282820a))).child(div().w(gpui::relative(0.4)).overflow_hidden().text_ellipsis().child(name.to_owned())).child(div().flex_1().min_w_0().child(value)),
                );
            }
            div().child(heading(title)).child(info)
        };
        if let Some(local) = &extension.local {
            let mut entries = vec![(crate::nls::tr("Identifier"), local.id.clone(), true)];
            entries.extend(profile.clone());
            if !extension.is_builtin() {
                entries.push((crate::nls::tr("Version"), extension.version().to_owned(), true));
            }
            if let Some(installed) = extension.installed_timestamp() {
                entries.push((crate::nls::tr("Last Updated"), from_now(installed as f64), false));
            }
            let source = local.description["__metadata"]["source"].as_str().unwrap_or_default();
            if !extension.is_builtin() && source != "gallery" {
                entries.push((crate::nls::tr("Source"), if source == "vsix" { "VSIX".into() } else { crate::nls::tr("Local").into() }, false));
            }
            if let Some(size) = local.description["__metadata"]["size"].as_u64() {
                entries.push((crate::nls::tr("Size"), format_size(size), false));
            }
            match self.stores.installed_store(local) {
                exthost::stores::InstalledStore::None => {}
                exthost::stores::InstalledStore::Enabled(store) => entries.push((crate::nls::tr("Store"), store.name.clone(), false)),
                exthost::stores::InstalledStore::Disabled(store) => entries.push((crate::nls::tr("Store"), crate::nls::tr("{0} (disabled)").replace("{0}", &store.name), false)),
                exthost::stores::InstalledStore::Removed(_) => entries.push((crate::nls::tr("Store"), crate::nls::tr("removed").into(), false)),
            }
            sections.push(rows(crate::nls::tr("Installation"), entries));
        }
        if let Some(gallery) = &extension.gallery {
            let mut entries = Vec::new();
            if extension.local.is_none() {
                entries.push((crate::nls::tr("Identifier"), gallery.id.clone(), true));
                entries.push((crate::nls::tr("Version"), gallery.version.clone(), true));
                entries.extend(profile);
                if let Some(store) = self.stores.get(&gallery.store) {
                    entries.push((crate::nls::tr("Store"), store.name.clone(), false));
                }
            }
            if let Some(published) = super::extensions_view::iso_millis(&gallery.release_date) {
                entries.push((crate::nls::tr("Published"), from_now(published), false));
            }
            if let Some(updated) = super::extensions_view::iso_millis(&gallery.last_updated) {
                entries.push((crate::nls::tr("Last Released"), from_now(updated), false));
            }
            if !entries.is_empty() {
                sections.push(rows(crate::nls::tr("Marketplace"), entries));
            }
        }
        let categories = extension.categories();
        if !categories.is_empty() {
            let mut list = div().flex().flex_wrap();
            for category in categories {
                let category = if crate::nls::is_russian() && crate::extensions_model::CATEGORIES.contains(&category.as_str()) { crate::nls::text(&category).into_owned() } else { category };
                list = list.child(div().border_1().border_color(gpui::rgba(0x88888873)).px(px(4.)).py(px(2.)).rounded(px(2.)).text_size(px(11.7)).mr(px(6.)).mb(px(3.)).when(preview, |chip| chip.min_w_0().max_w(gpui::relative(1.)).px(px(5.)).py(px(4.)).rounded(px(8.)).border_color(gpui::transparent_black()).bg(self.color("sideBar.background"))).child(div().when(preview, |text| text.min_w_0().overflow_hidden().text_size(px(12.)).line_height(px(17.))).child(category)));
            }
            sections.push(div().child(heading(crate::nls::tr("Categories"))).child(list));
        }
        let resources = extension.gallery.as_ref().map(gallery_resources).unwrap_or_default();
        if !resources.is_empty() {
            let link = self.color("textLink.foreground");
            let mut list = div().flex().flex_col();
            for (label, uri) in resources {
                let icon = if label == "Repository" { "repo" } else { "link-external" };
                list = list.child(
                    div()
                        .id(gpui::SharedString::from(format!("resource-{label}")))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .px(px(4.))
                        .py(px(2.))
                        .child(self.icon(icon, 16., 16., self.foreground_or("foreground")))
                        .child(div().pl(px(4.)).text_color(link).overflow_hidden().whitespace_nowrap().text_ellipsis().child(crate::nls::tr(label)))
                        .on_click(move |_, _, cx| cx.open_url(&uri)),
                );
            }
            sections.push(div().child(heading(crate::nls::tr("Resources"))).child(list));
        }
        let count = sections.len();
        let mut content = div().id("additional-details").p(px(if preview { 17. } else { 12. })).flex().flex_col();
        for (index, section) in sections.into_iter().enumerate() {
            content = content.child(section.when(index > 0, |section| section.pt(px(16.))).pb(px(16.)).when(!preview && index + 1 < count, |section| section.border_b_1().border_color(gpui::rgba(0x80808038))));
        }
        // extensionEditor.ts `renderAdditionalDetails`: a DomScrollableElement with the default options.
        div().debug_selector(|| "extension-metadata".into()).h_full().flex().flex_col()
            .when(preview, |d| d.rounded(px(17.)).bg(self.color("sideBar.background").opacity(0.75)).overflow_hidden())
            .child(self.dom_scrollable("additional-details", None, content, cx).flex_1())
    }

    /// Features (extensionFeaturesTab.ts): the contributed features on the left, the selected one's table or markdown on the right.
    fn extension_features(&self, editor: &ExtensionEditor, extension: &Extension, manifest: Option<&Value>, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(manifest) = manifest else {
            let ru = crate::nls::is_russian();
            let mut view = div().flex_1().p(px(16.)).text_color(self.foreground_or("descriptionForeground"));
            match editor.gallery_manifest {
                GalleryManifest::Loading => return view.child(if ru { "Загрузка…" } else { "Loading…" }),
                GalleryManifest::Failed => {
                    let path = editor.path.clone();
                    let retry = if ru { "Повторить" } else { "Retry" };
                    view = view.child(if ru { "Не удалось загрузить список возможностей." } else { "Could not load extension features." });
                    return view.child(div().id("retry-feature-manifest").role(Role::Button).aria_label(retry).cursor_pointer().mt(px(8.))
                        .text_color(self.foreground_or("textLink.foreground")).child(retry)
                        .on_click(cx.listener(move |workbench, _: &ClickEvent, window, cx| workbench.switch_extension_tab(&path, Tab::Features, window, cx))));
                }
                _ => return view.child(crate::nls::tr("No features contributed.")),
            }
        };
        let features = extension_features::features(manifest, extension.running);
        if features.is_empty() {
            return div().flex_1().child(div().ml(px(20.)).mt(px(13.)).child(crate::nls::tr("No features contributed.")));
        }
        let selected = editor.feature.min(features.len() - 1);
        let list_width = extension_features::features_list_width(features.iter().map(|(_, label)| *label), window);
        let preview = cfg!(feature = "jde-ui");
        let mut list = div().w(px(list_width)).flex_none().flex().flex_col().pt(px(8.));
        for (index, (_, label)) in features.iter().enumerate() {
            let path = editor.path.clone();
            list = list.child(
                div()
                    .id(("feature", index))
                    .cursor_pointer()
                    .debug_selector(move || format!("feature-row-{index}"))
                    .h(px(22.))
                    .px(px(20.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .when(index == selected, |row| row.bg(self.color("list.inactiveSelectionBackground")))
                    .when(preview, |row| row.flex_none().h(px(30.)).rounded(px(9.)).when(index == selected, |row| {
                        let accent = self.foreground_or("textLink.foreground");
                        row.bg(accent.opacity(0.13)).text_color(accent)
                    }))
                    .hover(|row| row.bg(self.color("list.hoverBackground")))
                    .child(div().debug_selector(move || format!("feature-label-{index}")).flex_none().whitespace_nowrap().child(label.to_string()))
                    .on_click(cx.listener(move |workbench, _: &ClickEvent, _, cx| {
                        if let Some(editor) = workbench.extension_editors.iter_mut().find(|editor| editor.path == path) {
                            editor.feature = index;
                            editor.hovered_feature_row = None;
                        }
                        cx.notify();
                    })),
            );
        }
        let (id, label) = features[selected];
        let content = match id {
            "runtimeStatus" => {
                let id = &extension.identifier().id;
                let messages = extension_features::extension_messages(id, &self.settings.lock().unwrap().registry);
                let markdown = extension_features::runtime_status_markdown(crate::perf::activation(id), &crate::perf::runtime_errors(id), &messages);
                self.feature_markdown("runtime-status", &markdown, cx)
            }
            _ => match extension_features::feature_data(manifest, id) {
                FeatureData::Table { headers, rows } => {
                    let mut columns = editor.feature_columns.borrow_mut();
                    if columns.as_ref().is_none_or(|(feature, _)| *feature != id) {
                        *columns = Some((id, extension_features::feature_column_widths(&headers, &rows, window)));
                    }
                    let width = f32::from(editor.feature_content.get().size.width);
                    let widths = extension_features::table_column_widths(&columns.as_ref().expect("measured above").1, width);
                    self.feature_table(&editor.path, editor.hovered_feature_row, &headers, &rows, &widths, cx)
                }
                FeatureData::Markdown(markdown) => self.feature_markdown("feature-markdown", &markdown, cx),
            },
        };
        let content = div().relative().debug_selector(|| "feature-content".into()).child(super::panel::size_tracker(editor.feature_content.clone())).child(content);
        let detail = div().id("feature-detail").p(px(12.)).flex().flex_col().child(div().text_size(px(15.6)).pb(px(12.)).child(label.to_owned())).child(content);
        // extensionFeaturesTab.ts `ExtensionFeatureView`: the body in a DomScrollableElement with the default options.
        let detail = self.dom_scrollable("feature-detail", None, detail, cx).flex_1();
        div().flex_1().min_w_0().flex()
            .map(|body| if preview { body.child(list.id("inspector-feature-list").overflow_y_scroll()) } else { body.child(list) })
            .child(detail)
    }

    /// The `--vscode-*` theme data the webview host page applies, the panels' own.
    fn webview_theme_styles(&self) -> Value {
        let label = self.color_themes.iter().find(|entry| entry.settings_id == self.theme.settings_id).map_or(self.theme.settings_id.clone(), |entry| entry.label.clone());
        webview::theme_data(&self.theme, &label, &self.setting("editor"), self.setting("accessibility.underlineLinks") == true, self.is_motion_reduced())
    }

    /// Borrow the stylesheet bundled with the matching release, also used by release notes.
    fn extension_markdown_styles(&self) -> &'static str {
        static STYLES: LazyLock<&str> = LazyLock::new(|| {
            let source = include_str!(concat!(env!("VSCODE_SRC"), "/src/vs/workbench/contrib/markdown/browser/markdownDocumentRenderer.ts"));
            source.split_once("DEFAULT_MARKDOWN_STYLES = `").and_then(|(_, tail)| tail.split_once('`')).map_or("", |(styles, _)| styles)
        });
        *STYLES
    }
}

/// extensionEditor.ts `renderMarkdown`: links to the web and mail only, and command links in a built-in extension's.
const README_SANITIZER: Sanitizer = Sanitizer { link_protocols: Some(&["http", "https", "mailto"]), media_protocols: &["http", "https"], allow_relative_media: false };
const BUILTIN_README_SANITIZER: Sanitizer = Sanitizer { link_protocols: Some(&["http", "https", "mailto", "command"]), ..README_SANITIZER };

/// extensionEditor.ts `isVertical` and a positive `deltaY`: GPUI's deltas point the other way.
fn scrolls_down(event: &ScrollEvent) -> bool {
    let (x, y) = match event.delta {
        ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
        ScrollDelta::Lines(delta) | ScrollDelta::Pages(delta) => (delta.x, delta.y),
    };
    y < 0. && y.abs() >= x.abs()
}

/// `extension.type === ExtensionType.System`.
fn is_builtin(installed: &[exthost::scan::ScannedExtension], id: &str) -> bool {
    installed.iter().any(|extension| extension.id.eq_ignore_ascii_case(id) && extension.description["isBuiltin"] == true)
}


/// The extension's README or CHANGELOG file, matched case-insensitively as the scanner does (`readme.md`, `README`).
fn local_markdown_path(folder: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries.flatten().map(|entry| entry.path()).find(|path| path.file_stem().is_some_and(|stem| stem.to_string_lossy().eq_ignore_ascii_case(name)) && path.is_file())
}

fn local_markdown(folder: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(local_markdown_path(folder, name)?).ok()
}

/// extensionEditor.ts `renderBody`: the document styles and the token colors under a CSP without scripts.
fn render_body(styles: &str, tokens_css: &str, body: &str) -> String {
    static NONCE: LazyLock<String> = LazyLock::new(|| format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_nanos())));
    let nonce = &*NONCE;
    let presentation = if cfg!(feature = "jde-ui") {
        r#"
            body { font: 15px/1.55 "JDE Halo Sans", -apple-system, system-ui, sans-serif; padding: 4px 12px 75px 0; overflow-wrap: anywhere; }
            img { max-width: 100%; height: auto; }
            h1, h2, h3 { font-family: "JDE Halo Display", -apple-system, system-ui, sans-serif; font-weight: 600; border: 0; }
            h1 { font-size: 24px; } h2 { font-size: 19px; } h3 { font-size: 16px; }
            pre, code { font-family: "JDE Halo Mono", ui-monospace, monospace; }
            pre { border: 0; border-radius: 12px; padding: 16px; background: var(--vscode-sideBar-background); }
        "#
    } else { "" };
    format!(
        r#"<!DOCTYPE html>
<html>
	<head>
		<meta http-equiv="Content-type" content="text/html;charset=UTF-8">
		<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src https: data:; media-src https:; script-src 'none'; style-src 'nonce-{nonce}';">
		<style nonce="{nonce}">
			{styles}
			body {{
				padding-bottom: 75px;
			}}
			{tokens_css}
			{presentation}
		</style>
	</head>
	<body>
		{body}
	</body>
</html>"#
    )
}

/// A stable webview origin per extension editor.
fn webview_origin(id: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("extension-editor/{}", id.to_lowercase()).as_bytes());
    let hex: String = digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// `installCount.toLocaleString()` in en-US: 9,442,581.
fn group_thousands(value: u64) -> String {
    let digits = value.to_string();
    let separator = if crate::nls::is_russian() { '\u{a0}' } else { ',' };
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(separator);
        }
        out.push(digit);
    }
    out
}

/// `ByteSize.formatSize`.
fn format_size(size: u64) -> String {
    const KB: f64 = 1024.;
    let size = size as f64;
    if crate::nls::is_russian() {
        let (value, unit) = match () {
            _ if size < KB => return format!("{size} Б"),
            _ if size < KB * KB => (size / KB, "КБ"),
            _ if size < KB * KB * KB => (size / KB / KB, "МБ"),
            _ => (size / KB / KB / KB, "ГБ"),
        };
        return format!("{value:.2} {unit}").replace('.', ",");
    }
    match () {
        _ if size < KB => format!("{size}B"),
        _ if size < KB * KB => format!("{:.2}KB", size / KB),
        _ if size < KB * KB * KB => format!("{:.2}MB", size / KB / KB),
        _ => format!("{:.2}GB", size / KB / KB / KB),
    }
}

/// date.ts `fromNow(date, true, true, true)`.
pub fn from_now(date_millis: f64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |elapsed| elapsed.as_millis() as f64);
    from_now_at(date_millis, now)
}

fn from_now_at(date_millis: f64, now: f64) -> String {
    if crate::nls::is_russian() {
        return crate::timeline::from_now_ago(date_millis as i64, now as i64);
    }
    let seconds = ((now - date_millis) / 1000.).round();
    // A date in the future reads "in 5 days", without "ago".
    let future = seconds < -30.;
    let seconds = seconds.abs();
    let (minute, hour, day) = (60., 3600., 86400.);
    let (week, month, year) = (day * 7., day * 30., day * 365.);
    let (value, unit) = match () {
        _ if seconds < minute => (seconds, "second"),
        _ if seconds < hour => ((seconds / minute).round(), "minute"),
        _ if seconds < day => ((seconds / hour).round(), "hour"),
        _ if seconds < week => ((seconds / day).round(), "day"),
        _ if seconds < month => ((seconds / week).round(), "week"),
        _ if seconds < year => ((seconds / month).round(), "month"),
        _ => ((seconds / year).round(), "year"),
    };
    let plural = if value == 1. { "" } else { "s" };
    match future {
        true => format!("in {value} {unit}{plural}"),
        false => format!("{value} {unit}{plural} ago"),
    }
}

/// The Resources section of a gallery extension; Marketplace only when its store has a page for it.
fn gallery_resources(gallery: &exthost::stores::GalleryExtension) -> Vec<(&'static str, String)> {
    let mut resources = Vec::new();
    if let Some(repository) = &gallery.repository {
        resources.push(("Repository", repository.clone()));
    }
    if let Some(license) = &gallery.license {
        resources.push(("License", license.uri.clone()));
    }
    if !gallery.detail_link.is_empty() {
        resources.push(("Marketplace", gallery.detail_link.clone()));
    }
    resources
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marketplace_resource_needs_a_store_page() {
        let gallery = exthost::stores::GalleryExtension { repository: Some("https://github.com/pub/ext".into()), detail_link: "https://open-vsx.org/extension/pub/ext".into(), ..Default::default() };
        let labels = |gallery: &exthost::stores::GalleryExtension| gallery_resources(gallery).into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(&gallery), ["Repository", "Marketplace"]);
        assert_eq!(labels(&exthost::stores::GalleryExtension { detail_link: String::new(), ..gallery }), ["Repository"]);
    }

    #[test]
    fn formats_counts_sizes_and_dates() {
        assert_eq!(group_thousands(9442581), "9,442,581");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(format_size(512), "512B");
        assert_eq!(format_size(2048), "2.00KB");
        let day = 86_400_000.;
        let now = 1_000_000_000_000.;
        assert_eq!(from_now_at(now - 5. * day, now), "5 days ago");
        assert_eq!(from_now_at(now - 1. * day, now), "1 day ago");
        assert_eq!(from_now_at(now - 7. * 365. * day, now), "7 years ago");
        assert_eq!(from_now_at(now - 10_000., now), "10 seconds ago");
    }

    #[test]
    fn russian_extension_details_use_local_number_and_size_formats() {
        let _ru = crate::nls::test_pack::russian();
        assert_eq!(group_thousands(9442581), "9\u{a0}442\u{a0}581");
        assert_eq!(format_size(512), "512 Б");
        assert_eq!(format_size(1536), "1,50 КБ");
        assert!(from_now_at(0., 86_400_000.).ends_with("назад"));
    }

    #[test]
    fn preview_without_a_webview_keeps_labels_but_drops_markup_and_link_targets() {
        let doc = "# Intro\n\nSee [Rust](https://example.com)\n\n- **Start**\n- [Run](command:run)";
        assert_eq!(markdown_excerpt(doc), "# Intro\nSee Rust\n• Start\n• Run");
        assert!(markdown_excerpt(&"€".repeat(900)).len() <= 2048);
    }

    #[test]
    fn a_builtin_readme_keeps_its_command_links() {
        let readme = "[notes](command:update.showCurrentReleaseNotes)";
        let rendered = |sanitizer| render_markdown_document(readme, sanitizer, |code, _| code.to_owned());
        assert!(rendered(&BUILTIN_README_SANITIZER).contains("href=\"command:update.showCurrentReleaseNotes\""));
        assert!(!rendered(&README_SANITIZER).contains("href=\"command:"));
    }

    #[gpui::test]
    fn a_builtin_readme_link_runs_only_show_release_notes(cx: &mut gpui::TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;

        let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
        let theme = crate::theme::load_theme(&[exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
        let (workbench, cx) = cx.add_window_view(|_, cx| Workbench::new(theme, app_root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(), crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx));
        let ran = Rc::new(RefCell::new(Vec::new()));
        let click = |workbench: &gpui::Entity<Workbench>, builtin: bool, cx: &mut gpui::VisualTestContext| {
            let markdown = exthost::scan::scan_extension(&app_root.join("extensions/markdown-language-features"), builtin).unwrap();
            workbench.update_in(cx, |workbench, window, cx| {
                workbench.extensions_viewlet.installed = vec![markdown];
                let extension = workbench.find_extension("vscode.markdown-language-features").unwrap();
                workbench.open_extension_editor(extension, false, window, cx);
                for link in ["command:update.showCurrentReleaseNotes", "command:workbench.action.togglePanel"] {
                    workbench.handle_extension_editor_event("extension-editor-vscode.markdown-language-features", "did-click-link", &json!({ "uri": link }), window, cx);
                }
            });
            cx.run_until_parked();
        };
        workbench.update(cx, |workbench, _| {
            for command in ["update.showCurrentReleaseNotes", "workbench.action.togglePanel"] {
                let ran = ran.clone();
                workbench.commands.register(command, move |_, _, _, _| {
                    ran.borrow_mut().push(command);
                    crate::commands::Outcome::done()
                });
            }
        });
        click(&workbench, false, cx);
        assert!(ran.borrow().is_empty(), "an installed extension's readme runs no command");
        click(&workbench, true, cx);
        assert_eq!(*ran.borrow(), ["update.showCurrentReleaseNotes"]);
    }

    #[cfg(feature = "jde-ui")]
    #[test]
    fn preview_extension_tabs_follow_display_language_and_keep_markdown_sandbox() {
        assert_eq!(Tab::Details.label(), "Overview");
        let _language = crate::nls::test_pack::russian();
        assert_eq!([Tab::Details.label(), Tab::Features.label(), Tab::Changelog.label()], ["Обзор", "Возможности", "Изменения"]);
        let html = render_body("", "", "<p>Example</p>");
        assert!(html.contains("JDE Halo Display") && html.contains("<p>Example</p>"));
        assert!(html.contains("script-src 'none'"));
    }

    /// The Settings feature of Markdown Language Features in an editor 900px wide, the side bar hidden; with its count of features.
    fn show_markdown_settings_feature(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Workbench>, &mut gpui::VisualTestContext, usize) {
        let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
        let theme = crate::theme::load_theme(&[exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
        let (workbench, cx) = cx.add_window_view(|_, cx| Workbench::new(theme, app_root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(), crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx));
        cx.simulate_resize(gpui::size(px(900.), px(600.)));
        let markdown = exthost::scan::scan_extension(&app_root.join("extensions/markdown-language-features"), true).unwrap();
        let features = extension_features::features(&markdown.description, false);
        let settings = features.iter().position(|(id, _)| *id == "configuration").expect("the extension has settings");
        workbench.update_in(cx, |workbench, window, cx| {
            workbench.extensions_viewlet.installed = vec![markdown];
            let extension = workbench.find_extension("vscode.markdown-language-features").unwrap();
            workbench.open_extension_editor(extension, false, window, cx);
            let path = workbench.extension_editors[0].path.clone();
            workbench.switch_extension_tab(&path, Tab::Features, window, cx);
            workbench.extension_editors[0].feature = settings;
            workbench.set_part_hidden(super::super::layout::Part::SideBar, true, cx);
        });
        cx.run_until_parked();
        (workbench, cx, features.len())
    }

    /// extensionEditor.test.ts "wraps the long words of the tables of the Features tab when they would hide columns"
    /// (#351603): in a narrow editor, the Settings table of Markdown Language Features keeps every column in view.
    #[gpui::test]
    fn the_features_tab_fits_its_table_to_a_narrow_editor(cx: &mut gpui::TestAppContext) {
        let (_workbench, cx, _) = show_markdown_settings_feature(cx);
        let content = cx.debug_bounds("feature-content").expect("the Features tab draws the feature");
        for (column, selector) in ["feature-header-0", "feature-header-1", "feature-header-2"].into_iter().enumerate() {
            let header = cx.debug_bounds(selector).expect("the table draws its header");
            assert!(header.right() <= content.right(), "column {column} ends at {:?}, past the feature at {:?}", header.right(), content.right());
        }
    }

    #[cfg(feature = "jde-ui")]
    #[gpui::test]
    fn inspector_bookmarks_and_information_follow_the_selected_extension(cx: &mut gpui::TestAppContext) {
        let (workbench, cx, _) = show_markdown_settings_feature(cx);
        let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
            let button = cx.debug_bounds(selector).expect("the inspector action is visible");
            cx.simulate_click(button.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        };
        click(cx, "extension-bookmark");
        assert_eq!(workbench.read_with(cx, |workbench, _| workbench.bookmarked_extension_ids()), ["vscode.markdown-language-features"]);
        click(cx, "extension-information");
        assert!(cx.debug_bounds("extension-metadata").is_some());
        click(cx, "extension-information");
        assert!(cx.debug_bounds("extension-metadata").is_none());
        click(cx, "extension-bookmark");
        assert!(workbench.read_with(cx, |workbench, _| workbench.bookmarked_extension_ids()).is_empty());
    }

    /// extensionEditor.test.ts "shows the whole labels of the list of features of the Features tab next to the feature
    /// that it shows" (#351760): every row is as wide as `.features-list-measure` measures its label, 44px of padding with it.
    #[gpui::test]
    fn the_features_list_shows_its_whole_labels(cx: &mut gpui::TestAppContext) {
        let (_workbench, cx, count) = show_markdown_settings_feature(cx);
        for index in 0..count {
            let row = cx.debug_bounds(format!("feature-row-{index}").leak()).expect("the list draws every feature");
            let label = cx.debug_bounds(format!("feature-label-{index}").leak()).expect("the row draws its label");
            assert!(row.size.width >= label.size.width + px(44.), "feature {index}'s row is {:?} wide for a label {:?} wide", row.size.width, label.size.width);
        }
    }

    /// An extension with a long description in an editor `width` wide and 600px high, the side bar hidden.
    fn show_long_description(cx: &mut gpui::TestAppContext, width: f32) -> (gpui::Entity<Workbench>, &mut gpui::VisualTestContext) {
        let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
        let theme = crate::theme::load_theme(&[exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
        let (workbench, cx) = cx.add_window_view(|_, cx| Workbench::new(theme, app_root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(), crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx));
        cx.simulate_resize(gpui::size(px(width), px(600.)));
        let mut markdown = exthost::scan::scan_extension(&app_root.join("extensions/markdown-language-features"), true).unwrap();
        std::sync::Arc::make_mut(&mut markdown.description)["description"] = json!("Describes at length what the extension does and how it does it. ".repeat(10));
        workbench.update_in(cx, |workbench, window, cx| {
            workbench.extensions_viewlet.installed = vec![markdown];
            let extension = workbench.find_extension("vscode.markdown-language-features").unwrap();
            workbench.open_extension_editor(extension, false, window, cx);
            workbench.set_part_hidden(super::super::layout::Part::SideBar, true, cx);
        });
        cx.run_until_parked();
        (workbench, cx)
    }

    /// A wheel near the bottom right of the page: over the side panel of the Details tab, or the header that hides it.
    fn wheel_over_page(cx: &mut gpui::VisualTestContext, x: f32, y: f32) {
        let page = cx.debug_bounds("extension-editor-page").expect("the editor draws its page");
        let position = point(page.right() - px(40.), page.bottom() - px(40.));
        cx.simulate_event(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(x), px(y))), ..ScrollEvent::default() });
        cx.run_until_parked();
    }

    /// extensionEditor.test.ts "scrolls when its header takes more than half of it, such as when narrow editors wrap the
    /// description, and scrolling down, even over the content of a tab, scrolls the header out of view first to show the
    /// tabs in the whole editor, while leaving horizontal scrolling to the content".
    #[gpui::test]
    fn the_page_scrolls_its_header_away_when_it_takes_more_than_half_of_it(cx: &mut gpui::TestAppContext) {
        let mut shown = Vec::new();
        for width in [400., 1400.] {
            let (workbench, cx) = show_long_description(cx, width);
            let wheel = |cx: &mut gpui::VisualTestContext, x: f32, y: f32| {
                wheel_over_page(cx, x, y);
                workbench.read_with(cx, |workbench, _| workbench.extension_editors[0].page.offset().y)
            };
            // Like a horizontal swipe on a trackpad, which moves slightly down too.
            let leaves_horizontal_scrolling = wheel(cx, -10000., -1.) == px(0.);
            let scrolls = wheel(cx, 0., -10000.) < px(0.);
            let page = cx.debug_bounds("extension-editor-page").unwrap();
            let tabs = cx.debug_bounds("extension-editor-body").unwrap();
            shown.push((width, leaves_horizontal_scrolling, scrolls, tabs.top() == page.top() && tabs.size.height == page.size.height));
        }
        assert_eq!(shown, [(400., true, true, true), (1400., true, false, false)]);
    }

    /// The same test, over the content of a tab that can scroll: the Settings table of the Features tab, once the page
    /// scrolled it into view.
    #[gpui::test]
    fn scrolling_down_over_a_tab_scrolls_the_header_away_first(cx: &mut gpui::TestAppContext) {
        let (workbench, cx) = show_long_description(cx, 400.);
        workbench.update_in(cx, |workbench, window, cx| {
            let path = workbench.extension_editors[0].path.clone();
            workbench.switch_extension_tab(&path, Tab::Features, window, cx);
            let manifest = &workbench.extensions_viewlet.installed[0].description;
            workbench.extension_editors[0].feature = extension_features::features(manifest, false).iter().position(|(id, _)| *id == "configuration").unwrap();
        });
        cx.run_until_parked();
        let header = workbench.read_with(cx, |workbench, _| workbench.extension_editors[0].header_bounds.get().size.height);
        wheel_over_page(cx, 0., -(f32::from(header) - 40.) * 40. / 50.);
        let detail = cx.debug_bounds("feature-content").expect("the page shows the feature");
        assert!(detail.top() < cx.debug_bounds("extension-editor-page").unwrap().bottom() - px(60.), "the feature is under the pointer");
        wheel_over_page(cx, 0., -40.);
        let (page, feature) = workbench.read_with(cx, |workbench, _| (workbench.extension_editors[0].page.offset().y, workbench.scrollable_handle("feature-detail").offset().y));
        assert_eq!((page, feature), (-header, px(0.)), "the page scrolls before the feature's table");
    }

    /// extensionEditor.test.ts "leaves scrolling down over the webview of a README to the README, rather than also
    /// scrolling its header out of view": only a wheel up from the start of the README scrolls the page.
    #[gpui::test]
    fn a_wheel_over_the_readme_scrolls_the_page_only_up_from_its_start(cx: &mut gpui::TestAppContext) {
        let (workbench, cx) = show_long_description(cx, 400.);
        let readme_wheel = |cx: &mut gpui::VisualTestContext, channel: &str, data: Value| {
            workbench.update_in(cx, |workbench, window, cx| workbench.handle_extension_editor_event("extension-editor-vscode.markdown-language-features", channel, &data, window, cx));
            cx.run_until_parked();
            workbench.read_with(cx, |workbench, _| workbench.extension_editors[0].page.offset().y)
        };
        let down = readme_wheel(cx, "did-scroll-wheel", json!({ "deltaMode": 0, "deltaX": 0, "deltaY": 10000 }));
        wheel_over_page(cx, 0., -10000.);
        readme_wheel(cx, "did-scroll", json!({ "scrollYPercentage": 0.5 }));
        let up_inside = readme_wheel(cx, "did-scroll-wheel", json!({ "deltaMode": 0, "deltaX": 0, "deltaY": -10000 }));
        readme_wheel(cx, "did-scroll", json!({ "scrollYPercentage": 0 }));
        let up_from_start = readme_wheel(cx, "did-scroll-wheel", json!({ "deltaMode": 0, "deltaX": 0, "deltaY": -10000 }));
        assert_eq!(down, px(0.), "a wheel down over the README leaves the page");
        assert!(up_inside < px(0.), "a wheel up inside the README leaves the page");
        assert_eq!(up_from_start, px(0.), "a wheel up from the README's start scrolls the page up");
    }
}
