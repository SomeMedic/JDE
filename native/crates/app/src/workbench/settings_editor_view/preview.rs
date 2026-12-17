//! The native three-column navigator. The selection is a key, not an index into a
//! registry that extensions, the active profile and workspace trust can rebuild.
mod basics;
mod ui_fonts;

use std::path::Path;
use std::sync::{Arc, LazyLock};

use super::*;
use crate::default_settings::Setting;
use crate::workbench::{art, quick_input_view::motion::{Cue, Story}};
use gpui::{Image, ImageFormat, Role, SharedString, Toggled, img};

const SNOW: &str = "jde.winter.snow";
const UI_FAMILY: &str = "jde.ui.fontFamily";
const UI_SIZE: &str = "jde.ui.fontSize";

const FONT_KEYS: [&str; 10] = [
    "editor.fontFamily",
    "editor.fontSize",
    "editor.lineHeight",
    "editor.fontWeight",
    "editor.letterSpacing",
    "editor.fontLigatures",
    "editor.wordWrap",
    "editor.fontVariations",
    "editor.renderWhitespace",
    "editor.cursorStyle",
];

const TOPICS: [(&str, &str, &str, &str); 13] = [
    ("font", "Font and Text", "Шрифт и текст", "text-size"),
    ("editor", "Editor", "Редактор", "code"),
    ("look", "Appearance", "Внешний вид", "color-mode"),
    ("files", "Files and Search", "Файлы и поиск", "files"),
    ("terminal", "Terminal", "Терминал", "terminal"),
    ("git", "Git", "Git", "git-branch"),
    ("debug", "Run and Debug", "Запуск и отладка", "debug"),
    ("ext", "Extensions", "Расширения", "extensions"),
    ("app", "Application", "Приложение", "window"),
    ("other", "Other Settings", "Другие разделы", "settings"),
    ("all", "All Settings", "Все настройки", "list-tree"),
    ("mod", "Modified", "Изменённые", "edit"),
    ("about", "About JDE", "About JDE", "info"),
];

fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

fn section(setting: &Setting) -> &'static str {
    if FONT_KEYS.contains(&setting.key.as_str()) {
        return "font";
    }
    match setting.key.split('.').next().unwrap_or_default() {
        "git" | "scm" | "github" | "git-base" => "git",
        _ if matches!(setting.key.as_str(), SNOW | UI_FAMILY | UI_SIZE) => "look",
        _ if setting.extension_id.is_some() => "ext",
        "editor" | "diffEditor" | "multiDiffEditor" | "mergeEditor" => "editor",
        "workbench" | "breadcrumbs" | "zenMode" | "outline" => "look",
        _ if setting.key == "window.zoomLevel" => "look",
        "files" | "explorer" | "search" => "files",
        "debug" | "testing" | "launch" | "task" => "debug",
        "application" | "update" | "window" | "security" | "accessibility" | "telemetry" | "network" | "http" | "keyboard" | "remote" => "app",
        "terminal" => "terminal",
        "extensions" => "ext",
        _ => "other",
    }
}

// Keep the full registry available to search, links and the advanced dialog.
// New extension contributions must not silently expand the everyday lists.
fn essential(key: &str) -> bool {
    matches!(key,
        "editor.fontFamily" | "editor.fontSize" | "editor.lineHeight" | "editor.fontWeight"
        | "editor.fontLigatures" | "editor.wordWrap" | "editor.renderWhitespace" | "editor.cursorStyle"
        | "editor.tabSize" | "editor.insertSpaces" | "editor.detectIndentation" | "editor.formatOnSave"
        | "editor.formatOnPaste" | "editor.minimap.enabled" | "editor.lineNumbers" | "editor.defaultFormatter"
        | "editor.bracketPairColorization.enabled" | "editor.quickSuggestions" | "editor.smoothScrolling"
        | "workbench.colorTheme" | SNOW | UI_FAMILY | UI_SIZE | "workbench.iconTheme" | "workbench.sideBar.location"
        | "workbench.editor.showTabs" | "workbench.editor.enablePreview" | "workbench.startupEditor"
        | "breadcrumbs.enabled" | "window.zoomLevel"
        | "files.autoSave" | "files.autoSaveDelay" | "files.encoding" | "files.eol"
        | "files.trimTrailingWhitespace" | "files.insertFinalNewline" | "files.exclude" | "search.exclude"
        | "explorer.confirmDelete" | "explorer.compactFolders"
        | "terminal.integrated.fontSize" | "terminal.integrated.fontFamily" | "terminal.integrated.scrollback"
        | "terminal.integrated.cursorStyle" | "terminal.integrated.copyOnSelection"
        | "git.enabled" | "git.autofetch" | "git.confirmSync" | "git.enableSmartCommit"
        | "git.autorefresh" | "scm.diffDecorations"
        | "debug.openDebug" | "debug.toolBarLocation" | "debug.console.fontSize" | "debug.saveBeforeStart"
        | "testing.automaticallyOpenTestResults" | "task.saveBeforeRun"
        | "extensions.autoUpdate" | "extensions.autoCheckUpdates" | "extensions.ignoreRecommendations"
        | "window.restoreWindows" | "window.openFoldersInNewWindow" | "window.openFilesInNewWindow"
        | "window.confirmBeforeClose" | "update.mode" | "telemetry.telemetryLevel"
    ) || key == if cfg!(target_os = "macos") { "terminal.integrated.defaultProfile.osx" }
        else if cfg!(windows) { "terminal.integrated.defaultProfile.windows" }
        else { "terminal.integrated.defaultProfile.linux" }
}

struct ReturnPoint {
    search: InputBox,
    category: Option<String>,
    selected: Option<String>,
    scroll: gpui::ListOffset,
    topics: gpui::ListOffset,
    maximized: bool,
    target: Target,
    folder: Option<PathBuf>,
    expanded_help: bool,
}

#[derive(Default)]
pub(super) struct Navigator {
    pub(super) basic_section: basics::BasicSection,
    ui_fonts: ui_fonts::FontMenu,
    essential_count: usize,
    previous: Option<Box<ReturnPoint>>,
    pub(super) theme_key: &'static str,
    pub(super) selected: Option<String>,
    pub(super) folder: Option<PathBuf>,
    profile: PathBuf,
    expanded_help: bool,
    version_copied: bool,
    empty: Option<Story>,
}

impl Navigator {
    pub(super) fn refresh(&mut self, current: Option<&Path>, settings: &config::service::Settings) {
        let folders = settings.workspace.as_ref().map_or(&[][..], |workspace| &workspace.folders[..]);
        let path = current.or(self.folder.as_deref());
        self.folder = folders.iter().find(|f| Some(f.fs_path()) == path).or_else(|| folders.first()).map(|f| f.fs_path().to_path_buf());
    }
}

impl SettingsEditor {
    pub(super) fn rebuild_navigator(&mut self) {
        let advanced = self.preview.previous.is_some();
        let all_count = if advanced { self.model.settings.len() } else { self.preview.essential_count };
        self.toc = TOPICS
            .iter()
            .filter(|&&(id, _, _, _)| advanced || id != "other")
            .map(|&(id, en, ru, _)| TocRow {
                id: id.into(),
                label: if id == "all" && !advanced { local("Essentials", "Основные") } else { local(en, ru) }.into(),
                level: 1,
                count: if id == "all" { all_count } else { 0 },
                has_children: false,
            })
            .collect();
        // The selected full catalog should be visible even when the sidebar is short.
        if advanced && let Some(index) = self.toc.iter().position(|row| row.id == "all") {
            self.toc[..=index].rotate_right(1);
        }
        let topic = self.category.as_deref().unwrap_or("all");
        self.toc_focused = self.toc.iter().position(|row| row.id == topic);
        let mut rows = Vec::new();
        if let Some(results) = &self.results {
            rows.extend(results.iter().map(|&index| Row::Setting(index, "searchResultModel".into())));
        } else if self.show_basics() {
            rows.extend(self.basic_keys().into_iter().filter_map(|key| self.model.index_of(key)).map(|i| Row::Setting(i, "all".into())));
        } else if topic != "about" {
            for (index, setting) in self.model.settings.iter().enumerate() {
                if !advanced && !essential(&setting.key) {
                    continue;
                }
                let show = match topic {
                    "all" => true,
                    "mod" => self.inspections[index].is_configured,
                    "ext" if advanced => setting.extension_id.is_some() || section(setting) == "ext",
                    _ => section(setting) == topic,
                };
                if show {
                    rows.push(Row::Setting(index, topic.into()));
                }
            }
            if topic == "font" {
                rows.sort_by_key(|row| match row {
                    Row::Setting(id, _) => FONT_KEYS.iter().position(|key| *key == self.model.settings[*id].key),
                    _ => None,
                });
            } else if topic == "look" {
                rows.sort_by_key(|row| match row {
                    Row::Setting(id, _) if self.model.settings[*id].key == "workbench.colorTheme" => 0,
                    Row::Setting(id, _) if self.model.settings[*id].key == SNOW => 1,
                    _ => 2,
                });
            }
        }
        let selected = self.preview.selected.as_deref();
        self.focused = rows
            .iter()
            .position(|row| matches!(row, Row::Setting(index, _) if Some(self.model.settings[*index].key.as_str()) == selected));
        self.rows = rows;
        if self.focused.is_none() {
            self.focused = (!self.rows.is_empty()).then_some(0);
            self.preview.expanded_help = false;
            self.preview.selected = self.focused_setting().map(|index| self.model.settings[index].key.clone());
        }
        if self.value.as_ref().is_some_and(|(index, _)| Some(*index) != self.focused_setting()) {
            self.value = None;
            self.writing = None;
        }
    }

    pub(super) fn invalidate_changed_binding(&mut self, profile: PathBuf) {
        // Count only when replacing the registry. A tab change or a switch
        // should not need to walk every contributed setting.
        self.preview.essential_count = self.model.settings.iter().filter(|s| essential(&s.key)).count();
        // A delayed edit belongs to one profile and one concrete setting. A
        // new profile or a reindexed registry must not receive the old input.
        let changed = self.preview.profile != profile
            || self
                .focused_setting()
                .is_some_and(|index| self.model.settings.get(index).map(|s| s.key.as_str()) != self.preview.selected.as_deref());
        if changed {
            self.writing = None;
            self.value = None;
            self.list.reset();
            self.dropdown = None;
        }
        self.preview.profile = profile;
    }
}

/// editor.lineHeight uses zero for automatic spacing, multiples below eight, then logical pixels.
fn editor_line_height(n: &serde_json::Number) -> String {
    let value = n.as_f64().unwrap_or_default();
    if value == 0. {
        local("Auto", "Авто").into()
    } else if (0.0..8.0).contains(&value) {
        format!("{value}×")
    } else {
        format!("{n} px")
    }
}

pub(super) fn contextual_label(setting: &Setting, value: &Value) -> Option<&'static str> {
    if setting.key == UI_FAMILY {
        return ui_fonts::preset_label(value.as_str()?);
    }
    if config::registry::JDE_THEME_KEYS.contains(&setting.key.as_str()) {
        let id = value.as_str()?;
        return crate::theme::JDE_THEMES.iter().find(|(key, _)| id == *key).map(|(key, _)| crate::theme::jde_theme_label(key));
    }
    if setting.key == "files.autoSave" {
        return match value.as_str()? {
            "off" => Some(local("Off", "Выкл.")),
            "afterDelay" => Some(local("After Delay", "После задержки")),
            "onFocusChange" => Some(local("On Focus Change", "При смене фокуса")),
            "onWindowChange" => Some(local("On Window Change", "При смене окна")),
            _ => None,
        };
    }
    if let Some(label) = basics::option_label(&setting.key, value.as_str()?) {
        return Some(label);
    }
    if !crate::nls::is_russian() || setting.extension_id.is_some() {
        return None;
    }
    match (setting.key.as_str(), value.as_str()?) {
        ("editor.overtypeCursorStyle", cursor) => basics::option_label("editor.cursorStyle", cursor),
        ("editor.fontWeight", "normal") => Some("Обычное"),
        ("editor.fontWeight", "bold") => Some("Жирное"),
        _ => None,
    }
}

fn summary(value: &Value, setting: &Setting) -> String {
    let count = match value {
        Value::Array(values) => Some(values.len()),
        Value::Object(object) => Some(object.len()),
        _ => None,
    };
    if let Some(n) = count {
        return format!("{} · {n}", local("Items", "Элементов"));
    }
    match value {
        Value::Bool(true) => local("On", "Вкл.").into(),
        Value::Bool(false) => local("Off", "Выкл.").into(),
        Value::Null => local("Not set", "Не задано").into(),
        Value::Number(n) if setting.key == "editor.lineHeight" => editor_line_height(n),
        Value::Number(n) if setting.key == "terminal.integrated.lineHeight" => format!("{n}×"),
        Value::Number(n) if setting.key.ends_with("fontSize") || setting.key == "editor.letterSpacing" => {
            format!("{n} px")
        }
        Value::String(s) if s.is_empty() && setting.key != UI_FAMILY => "“”".into(),
        Value::String(s) if setting.enum_values.is_none() => contextual_label(setting, value).map_or_else(|| s.clone(), str::to_owned),
        _ => setting_enum_label(setting, value),
    }
}

pub(super) fn advanced_label() -> &'static str {
    local("Advanced Settings", "Расширенные настройки")
}

impl Workbench {
    pub(in crate::workbench) fn advanced_settings_open(&self) -> bool {
        self.settings_editor.preview.previous.is_some()
    }

    pub(in crate::workbench) fn open_advanced_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.advanced_settings_open() || !self.settings_editor.open {
            return;
        }
        self.settings_write_now(cx);
        self.flush_settings_search(cx);
        let editor = &mut self.settings_editor;
        editor.preview.previous = Some(Box::new(ReturnPoint {
            search: std::mem::take(&mut editor.search),
            category: editor.category.replace("all".into()),
            selected: editor.preview.selected.take(),
            scroll: editor.tree.logical_scroll_top(),
            topics: editor.toc_list.logical_scroll_top(),
            maximized: self.keybindings_editor.maximized,
            target: editor.target,
            folder: editor.folder.clone(),
            expanded_help: std::mem::take(&mut editor.preview.expanded_help),
        }));
        self.switch_settings_surface(window, cx);
        self.settings_editor.tree.scroll_to(gpui::ListOffset::default());
        self.settings_editor.toc_list.scroll_to(gpui::ListOffset::default());
    }

    pub(in crate::workbench) fn close_advanced_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_write_now(cx);
        let editor = &mut self.settings_editor;
        let Some(previous) = editor.preview.previous.take() else { return };
        editor.search = previous.search;
        editor.category = previous.category;
        editor.preview.selected = previous.selected;
        editor.preview.expanded_help = previous.expanded_help;
        editor.target = previous.target;
        editor.folder = previous.folder;
        self.keybindings_editor.maximized = previous.maximized;
        self.switch_settings_surface(window, cx);
        let editor = &self.settings_editor;
        if previous.scroll.item_ix < editor.rows.len() {
            editor.tree.scroll_to(previous.scroll);
        }
        editor.toc_list.scroll_to(previous.topics);
    }

    fn switch_settings_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = &mut self.settings_editor;
        editor.searching = None;
        editor.suggest = None;
        editor.dropdown = None;
        editor.focused = None;
        editor.hovered = None;
        editor.value = None;
        editor.list.reset();
        editor.search_view.reset();
        editor.value_view.reset();
        self.refresh_settings_model();
        self.render_settings(cx);
        self.focus_settings_search(false, window, cx);
    }

    pub(in crate::workbench) fn open_jde_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.advanced_settings_open() {
            self.close_advanced_settings(window, cx);
        }
        self.open_settings_editor(None, None, window, cx);
        if let Some(index) = self.settings_editor.toc.iter().position(|row| row.id == "about") {
            self.settings_editor.preview.version_copied = false;
            self.focus_toc_row(index, window, cx);
        }
    }

    fn preview_heading(&self, label: String) -> Div {
        div()
            .min_w_0()
            .truncate()
            .font_family("JDE Halo Display")
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(22.))
            .line_height(px(29.))
            .child(label)
    }

    pub(super) fn preview_settings_pane(&mut self, width: f32, height: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.settings_editor.show_basics() {
            self.settings_editor.preview.empty = None;
            let section = self.settings_editor.preview.basic_section as usize;
            let turn = self.service_passage("jde-settings-section", section, window);
            return self.preview_basics(width, height, turn, window, cx);
        }
        let w = width.min(1480.);
        let scale = f32::from(window.adjusted_text_font("JDE Halo Sans", px(14.)).1).max(14.) / 14.;
        let narrow = w < NARROW_TOTAL_WIDTH * scale;
        let nav_width = if narrow { 52. } else { self.layout_settings_split(w) };
        let category = self.settings_editor.category.as_deref().unwrap_or("all");
        let about = category == "about";
        let section = TOPICS.iter().position(|topic| topic.0 == category).unwrap_or(TOPICS.len());
        let turn = self.service_passage("jde-settings-section", basics::BasicSection::ALL.len() + section, window);
        let body_width = (w - nav_width).max(0.);
        let gap = if body_width >= 720. { 24. } else { 12. };
        let body_height = (height - if narrow { 134. } else { 93. }).max(0.);
        let mut body = div().relative().flex().flex_1().min_h_0().w_full().child(self.preview_navigation(nav_width, narrow, window, cx));
        if about || !self.settings_editor.rows.is_empty() || body_height < 280. || body_width < 220. {
            self.settings_editor.preview.empty = None;
        }
        if about {
            body = body.child(turn.fade(self.preview_about(body_width, body_height, cx), 0));
        } else if self.settings_editor.rows.is_empty() {
            let reduced = self.is_motion_reduced();
            let color = self.foreground_or("textLink.foreground");
            let illustration = if body_height >= 280. && body_width >= 220. {
                let story = self.settings_editor.preview.empty.get_or_insert_with(|| Story::new(Cue::Empty, cx.background_executor().now(), 174., color.into(), cx));
                Some(div().size(px(174.)).flex_none().children(story.draw(reduced, cx)))
            } else {
                None
            };
            let all = if self.advanced_settings_open() { local("All Settings", "Все настройки") } else { local("Essentials", "Основные") };
            let empty = div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(12.))
                .items_center()
                .justify_center()
                .children(illustration)
                .child(div().text_size(px(18.)).child(tr("No Settings Found")))
                .when(body_width >= 140. && body_height >= 90., |body| body.child(
                    div()
                        .id("jde-settings-show-all")
                        .role(Role::Button)
                        .aria_label(all)
                        .cursor_pointer()
                        .rounded(px(9.))
                        .px(px(15.))
                        .py(px(8.))
                        .text_size(px(13.))
                        .bg(self.color("button.background"))
                        .text_color(self.color("button.foreground"))
                        .hover(|button| button.bg(self.color("button.hoverBackground")))
                        .child(all)
                        .on_click(cx.listener(|w, _, window, cx| {
                            w.set_settings_search(String::new(), window, cx);
                            w.flush_settings_search(cx);
                            w.focus_settings_search(false, window, cx);
                        })),
                ));
            body = body.child(turn.fade(empty, 0));
        } else {
            let stacked = body_width < 475. * scale;
            let inspector_width = if stacked { body_width - 2. * gap } else { ((body_width - 3. * gap) * 0.53).max(260.) };
            let inspector = self.preview_inspector(inspector_width, window, cx);
            let columns = div()
                .flex_1()
                .min_w_0()
                .flex()
                .px(px(gap))
                .gap(px(gap))
                .when(stacked, |columns| columns.flex_col())
                .child(self.preview_setting_rows(stacked, window, cx))
                .child(div().w(px(inspector_width.max(0.))).when(stacked, |panel| panel.flex_1().min_h_0()).child(inspector));
            body = body.child(turn.fade(columns, 0));
        }
        if !narrow {
            body = body
                .child(self.settings_sash(nav_width, cx))
                .when(self.settings_editor.split.as_ref().is_some_and(|split| split.dragged_sash().is_some()), |body| {
                    body.child(self.settings_sash_drag(cx))
                });
        }
        div()
            .w(px(width))
            .h(px(height))
            .text_size(px(14.))
            .line_height(gpui::relative(1.43))
            .bg(self.color("editor.background"))
            .text_color(self.color("foreground"))
            .child(
                div()
                    .mx_auto()
                    .w(px(w))
                    .h_full()
                    .flex()
                    .flex_col()
                    .pt(px(19.))
                    .pb(px(16.))
                    .gap(px(18.))
                    .child(self.preview_toolbar(w, narrow, window, cx))
                    .child(body),
            )
            .into_any_element()
    }

    fn preview_toolbar(&self, width: f32, compact: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let fg = self.foreground_or("icon.foreground");
        let json = div()
            .id("jde-settings-json")
            .role(Role::Button)
            .aria_label(tr("Open Settings (JSON)"))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(8.))
            .p(px(7.))
            .cursor_pointer()
            .hover(|this| this.bg(self.color("toolbar.hoverBackground")))
            .child(self.icon("json", 16., 16., self.foreground_or("textLink.foreground")))
            .when(width > 760., |b| b.child(div().font_family("JDE Halo Mono").text_size(px(12.)).child("JSON")))
            .on_click(cx.listener(|w, _, window, cx| {
                w.settings_write_now(cx);
                w.open_jde_settings_json(None, window, cx);
            }));
        let profile = self
            .user_data_profiles
            .state
            .as_ref()
            .map(|state| state.current.name.clone())
            .unwrap_or_else(|| tr("Default").into());
        let profile = self
            .icon("account", 30., 17., fg)
            .id("jde-settings-profile")
            .role(Role::Button)
            .aria_label(profile.clone())
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|this| this.bg(self.color("toolbar.hoverBackground")))
            .child(self.hover_target("jde-profile-hint", HoverContent::Text(profile), HoverOptions::mouse()))
            .on_click(cx.listener(|w, _, window, cx| {
                w.settings_write_now(cx);
                drop(w.execute_command("workbench.profiles.actions.switchProfile", Vec::new(), window, cx));
            }));
        let controls = div()
            .id("jde-settings-targets")
            .flex()
            .flex_none()
            .max_w(if compact { gpui::relative(1.) } else { gpui::relative(0.65) })
            .items_center()
            .gap(px(6.))
            .overflow_x_scroll()
            .child(self.settings_tabs(cx))
            .child(profile)
            .child(json);
        div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(if compact { 10. } else { 22. }))
            .gap(px(if compact { 6. } else { 15. }))
            .when(compact, |bar| bar.flex_col())
            .child(
                div()
                    .min_w_0()
                    .when(compact, |search| search.w_full())
                    .when(!compact, |search| search.flex_1())
                    .child(self.settings_search(window, cx)),
            )
            .child(controls)
    }

    fn advanced_toggle(&self, compact: bool, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let advanced = self.advanced_settings_open();
        let label = if advanced { local("Back to Essentials", "К основным настройкам") } else { advanced_label() };
        let accent = self.foreground_or("textLink.foreground");
        div()
            .id("jde-advanced-settings")
            .debug_selector(|| "jde-advanced-settings".into())
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .border_1().border_color(gpui::transparent_black())
            .focus(|button| button.border_color(accent))
            .flex().flex_none().items_center().justify_center()
            .gap(px(7.)).px(px(8.)).py(px(8.))
            .rounded(px(10.)).cursor_pointer()
            .text_size(px(13.)).line_height(px(17.))
            .text_color(accent).bg(self.color("toolbar.hoverBackground"))
            .hover(|button| button.bg(self.color("list.hoverBackground")))
            .child(self.icon(if advanced { "arrow-left" } else { "settings-gear" }, 18., 16., accent).flex_none())
            .when(!compact, |button| button.child(div().min_w_0().child(label)))
            .when(compact, |button| button.child(self.hover_target("jde-advanced-hint", HoverContent::Text(label.into()), HoverOptions::mouse())))
            .on_click(cx.listener(move |w, _, window, cx| {
                if advanced {
                    w.close_advanced_settings(window, cx);
                } else {
                    w.open_advanced_settings(window, cx);
                }
            }))
    }

    fn preview_navigation(&self, width: f32, compact: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = self.settings_editor.toc_focus.is_focused(window);
        let rows = list(
            self.settings_editor.toc_list.clone(),
            cx.processor(move |w: &mut Workbench, index: usize, _, cx| {
                let item = &w.settings_editor.toc[index];
                let selected = w.settings_editor.category.as_deref().unwrap_or("all") == item.id;
                let color = w.foreground_or(if selected { "list.activeSelectionForeground" } else { "foreground" });
                let id = item.id.clone();
                let label = match (id.as_str(), width) {
                    ("all", width) if width < 246. && w.advanced_settings_open() => local("All", "Все"),
                    ("debug", w) if w < 222. => local("Debug", "Отладка"),
                    _ => item.label.as_str(),
                };
                div()
                    .h(px(42.))
                    .w_full()
                    .child(
                        div()
                            .id(SharedString::from(format!("jde-topic-{id}")))
                            .debug_selector(|| format!("jde-topic-{id}"))
                            .role(Role::ListItem)
                            .aria_label(item.label.clone())
                            .flex()
                            .items_center()
                            .w_full()
                            .gap(px(8.))
                            .h(px(39.))
                            .px(px(if compact { 8. } else { 11. }))
                            .rounded(px(12.))
                            .cursor_pointer()
                            .when(selected, |row| row.bg(w.color("list.activeSelectionBackground")))
                            .when(focus && selected, |row| row.aria_active_descendant().border_1().border_color(w.color("focusBorder")))
                            .when(!selected, |row| row.hover(|item| item.bg(w.color("list.hoverBackground"))))
                            .child(w.icon(TOPICS.iter().find(|topic| topic.0 == item.id).unwrap().3, 17., 16., if selected { color } else { w.foreground_or("icon.foreground") }))
                            .when(!compact, |row| row.child(div().flex_1().min_w_0().truncate().text_color(color).child(label.to_owned())))
                            .when(compact, |row| {
                                row.child(w.hover_target(("jde-topic-hint", index), HoverContent::Text(item.label.clone()), HoverOptions::mouse()))
                            })
                            .when(!compact && id == "all", |row| {
                                row.child(div().text_size(px(11.)).text_color(w.color("descriptionForeground")).child(item.count.to_string()))
                            })
                            .on_click(cx.listener(move |w, _, window, cx| w.focus_toc_row(index, window, cx))),
                    )
                    .into_any_element()
            }),
        )
        .size_full();
        let title = tr("Settings");
        let toggle = self.advanced_toggle(compact, cx).mb(px(10.));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .h_full()
            .pl(px(if compact { 8. } else { 16. }))
            .pr(px(6.))
            .when(!compact, |nav| nav.child(self.preview_heading(title.into()).ml(px(10.)).mb(px(15.))))
            .child(toggle)
            .child(
                div()
                    .id("settings-toc")
                    .role(Role::List)
                    .aria_label(title)
                    .track_focus(&self.settings_editor.toc_focus)
                    .flex_1()
                    .min_h_0()
                    .child(rows),
            )
    }

    fn preview_setting_rows(&self, stacked: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let focused = editor.tree_focus.is_focused(window);
        let title = if editor.results.is_some() {
            local("Results", "Результаты").to_owned()
        } else {
            editor
                .toc_focused
                .and_then(|i| editor.toc.get(i))
                .map(|row| row.label.clone())
                .unwrap_or_else(|| tr("Settings").into())
        };
        let rows = list(editor.tree.clone(), cx.processor(move |w: &mut Workbench, row, _, cx| w.preview_setting_row(row, focused, cx))).size_full();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(stacked, |column| column.min_h_0())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .mb(px(13.))
                    .child(self.preview_heading(title.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family("JDE Halo Mono")
                            .text_color(self.color("descriptionForeground"))
                            .child(editor.rows.len().to_string()),
                    ),
            )
            .child(
                div()
                    .id("settings-tree")
                    .debug_selector(|| "jde-setting-rows".to_owned())
                    .role(Role::List)
                    .aria_label(title)
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .track_focus(&editor.tree_focus)
                    .child(rows)
                    .child(self.list_scroll_layer(crate::workbench::list_scroll::ListId::SettingsTree, cx)),
            )
    }

    fn preview_setting_row(&self, row: usize, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let Some(Row::Setting(index, group)) = editor.rows.get(row) else {
            return div().into_any_element();
        };
        let index = *index;
        let setting = &editor.model.settings[index];
        let inspection = &editor.inspections[index];
        let selected = editor.focused == Some(row);
        let color = self.foreground_or(if selected { "list.activeSelectionForeground" } else { "foreground" });
        let secondary = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("list.activeSelectionForeground");
        let (_, label) = setting_key_to_display_format(&setting.key, group, !setting.overrides.is_empty());
        let value = summary(&inspection.effective_value, setting);
        let name = format!("{label} · {} · {value}", setting.key);
        div()
            .id(SharedString::from(format!("jde-row-{}", setting.key)))
            .debug_selector(|| format!("setting-item-{row}"))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .h(px(56.))
            .w_full()
            .flex()
            .items_center()
            .px(px(11.))
            .gap(px(9.))
            .rounded(px(13.))
            .cursor_pointer()
            .when(selected, |item| item.bg(self.color("list.activeSelectionBackground")))
            .when(focused && selected, |item| item.aria_active_descendant().border_1().border_color(self.color("focusBorder")))
            .when(!selected, |item| item.hover(|item| item.bg(self.color("list.hoverBackground"))))
            .child(art::setting_icon(&setting.key, 19., if selected { accent } else { secondary }.into()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_color(color)
                            .child(div().truncate().min_w_0().child(label))
                            .when(inspection.is_configured, |line| line.child(div().size(px(5.)).rounded_full().bg(accent).flex_none())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .line_height(px(17.))
                            .text_color(secondary)
                            .font_family("JDE Halo Mono")
                            .child(setting.key.clone()),
                    ),
            )
            .child(
                div()
                    .max_w(gpui::relative(0.31))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(if selected { color } else { secondary })
                    .child(value),
            )
            .child(self.hover_target(("jde-setting-hint", index), HoverContent::Text(name), HoverOptions::mouse()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, window, cx| {
                    w.settings_write_now(cx);
                    w.focus_settings_tree(Some(row), window, cx);
                    w.settings_editor.preview.expanded_help = false;
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    w.settings_write_now(cx);
                    w.focus_settings_tree(Some(row), window, cx);
                    if let Some(index) = w.settings_editor.focused_setting() {
                        w.show_setting_context_menu(
                            index,
                            gpui::Bounds {
                                origin: event.position,
                                size: gpui::Size::default(),
                            },
                            window,
                            cx,
                        );
                    }
                }),
            )
            .into_any_element()
    }

    /// Resolve by key after any pending write. An extension reload or another
    /// click can change the active registry or value between two paints.
    fn inspector_switch(&self, index: usize, title: String, window: &Window, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let setting = &editor.model.settings[index];
        let key = setting.key.clone();
        let inspection = &editor.inspections[index];
        let checked = inspection.value.as_bool().unwrap_or(key == SNOW);
        let disabled = inspection.has_policy_value || editor.searching.is_some();
        let direct = editor.focused_setting() == Some(index);
        let label = if direct { summary(&inspection.value, setting) } else { title.clone() };
        let accent = self.foreground_or("textLink.foreground");
        let track = if checked { self.color("button.background") } else { self.foreground_or("descriptionForeground") };
        let thumb = if checked { self.color("button.foreground") } else { self.color("editor.background") };
        let switch = div()
            .id(("jde-inspector-switch", index))
            .debug_selector(|| format!("setting-checkbox-{key}"))
            .role(Role::Switch)
            .aria_label(title)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_disabled(disabled)
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .p(px(8.))
            .rounded(px(11.))
            .bg(self.color("editor.background"))
            .border_1()
            .border_color(if direct && editor.control_focus.is_focused(window) { self.color("focusBorder") } else { transparent() })
            .when(!direct, |row| row.child(art::setting_icon(&key, 19., accent.into())))
            .child(div().min_w_0().flex_1().child(label))
            .child(
                div()
                    .w(px(39.))
                    .h(px(23.))
                    .flex_none()
                    .rounded_full()
                    .bg(track)
                    .p(px(3.))
                    .flex()
                    .when(checked, |bar| bar.justify_end())
                    .child(div().size(px(17.)).rounded_full().bg(thumb)),
            )
            .when(disabled, |row| row.opacity(0.5))
            .when(!disabled, |row| {
                row.cursor_pointer()
                    .hover(|row| row.bg(self.color("list.hoverBackground")))
                    .active(|row| row.border_color(self.color("focusBorder")))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.settings_write_now(cx);
                        let editor = &w.settings_editor;
                        let Some(index) = editor.model.index_of(&key) else { return };
                        let inspection = &editor.inspections[index];
                        if !editor.open || editor.searching.is_some() || inspection.has_policy_value {
                            return;
                        }
                        let checked = inspection.value.as_bool().unwrap_or(key == SNOW);
                        if editor.focused_setting() == Some(index) {
                            w.focus_setting_control(window, cx);
                        }
                        w.write_setting(index, Some(json!(!checked)), false, cx);
                    }))
            });
        div().w_full().child(switch)
    }

    /// Keep the stored switch state visible even when the current theme or
    /// Reduce Motion temporarily suppresses the snow.
    fn preview_snow_switch(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let inspection = &editor.inspections[index];
        let checked = inspection.value.as_bool().unwrap_or(true);
        let switch = self.inspector_switch(index, local("Falling Snow", "Падающий снег").into(), window, cx);
        let pause = if !checked {
            None
        } else if self.theme.settings_id != "JDE Evergreen" {
            Some(local("Only active in Evergreen.", "Работает только в теме «Хвоя»."))
        } else if self.is_motion_reduced() {
            Some(local("Paused while Reduce Motion is on.", "Снег на паузе, пока включено сокращение движения."))
        } else {
            None
        };
        switch
            .when_some(pause, |body, message| body.child(div().mt(px(6.)).text_size(px(12.)).text_color(self.foreground_or("descriptionForeground")).child(message)))
            .into_any_element()
    }

    fn preview_inspector(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(index) = self.settings_editor.focused_setting() else {
            return div().into_any_element();
        };
        let kind = value_type(&self.settings_editor.model.settings[index]);
        let control = if self.settings_editor.model.settings[index].key == SNOW {
            self.preview_snow_switch(index, window, cx)
        } else if kind == ValueType::Boolean {
            let setting = &self.settings_editor.model.settings[index];
            let (_, title) = setting_key_to_display_format(&setting.key, "", !setting.overrides.is_empty());
            self.inspector_switch(index, title, window, cx).into_any_element()
        } else {
            self.setting_control(index, kind, window, cx)
        };
        let editor = &self.settings_editor;
        let setting = &editor.model.settings[index];
        let inspection = &editor.inspections[index];
        let (_, label) = setting_key_to_display_format(&setting.key, "", !setting.overrides.is_empty());
        let secondary = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("textLink.foreground");
        let hover = self.color("toolbar.hoverBackground");
        let title = div()
            .flex()
            .gap(px(10.))
            .items_center()
            .child(art::setting_icon(&setting.key, 26., accent.into()))
            .child(
                div()
                    .debug_selector(|| format!("setting-title-{}", setting.key))
                    .flex_1()
                    .min_w_0()
                    .text_size(px(20.))
                    .line_height(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .child(
                self.icon("ellipsis", 26., 17., secondary)
                    .id(("setting-toolbar", index))
                    .role(Role::Button)
                    .aria_label(tr("More Actions..."))
                    .rounded(px(7.))
                    .flex_none()
                    .cursor_pointer()
                    .hover(move |button| button.bg(hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            w.show_setting_context_menu(
                                index,
                                gpui::Bounds {
                                    origin: event.position,
                                    size: gpui::Size::default(),
                                },
                                window,
                                cx,
                            );
                        }),
                    )
                    .child(self.action_hover(tr("More Actions..."), "settings.action.showContextMenu", HoverOptions::mouse())),
            );
        let key = div()
            .id(("jde-setting-details", index))
            .role(Role::Button)
            .aria_label(setting.key.clone())
            .cursor_pointer()
            .flex()
            .items_center()
            .mt(px(7.))
            .gap(px(3.))
            .text_size(px(12.))
            .text_color(accent)
            .hover(|line| line.underline())
            .child(div().min_w_0().truncate().font_family("JDE Halo Mono").child(setting.key.clone()))
            .child(self.icon(if editor.preview.expanded_help { "chevron-down" } else { "chevron-right" }, 14., 13., accent))
            .on_click(cx.listener(|w, _, _, cx| {
                w.settings_editor.preview.expanded_help = !w.settings_editor.preview.expanded_help;
                cx.notify();
            }));
        let help = match (editor.preview.expanded_help, model::setting_help(setting)) {
            (false, Some(help)) => div().child(help).into_any_element(),
            _ => self.setting_description(index, window, cx),
        };
        let mut detail = div()
            .w_full()
            .child(title)
            .child(key)
            .child(div().flex().flex_wrap().children(self.setting_indicators(setting, inspection)))
            .child(div().mt(px(12.)).text_color(secondary).child(help))
            .when_some(setting.deprecation_message.clone(), |detail, message| {
                detail.child(
                    div()
                        .mt(px(5.))
                        .text_color(if setting.deprecation_is_info { secondary } else { self.color("errorForeground") })
                        .child(message),
                )
            });
        if editor.preview.expanded_help {
            let scope = match editor.target {
                Target::Workspace => tr("Workspace").to_owned(),
                Target::WorkspaceFolder => editor.folder.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
                _ => self.user_data_profiles.state.as_ref().map_or_else(|| tr("User").into(), |state| state.current.name.clone()),
            };
            detail = detail
                .child(div().text_size(px(12.)).mt(px(6.)).text_color(secondary).child(scope))
                .when_some(setting.extension_id.clone(), |detail, id| detail.child(div().text_size(px(12.)).text_color(secondary).child(id)));
        }
        let number = matches!(kind, ValueType::Integer | ValueType::NullableInteger | ValueType::Number | ValueType::NullableNumber);
        let mut quick = div()
            .id(("jde-setting-control", index))
            .track_focus(&editor.control_focus)
            .w_full()
            .mt(px(16.))
            .flex()
            .items_center()
            .gap(px(7.))
            .on_key_down(cx.listener(|w, event: &KeyDownEvent, window, cx| w.setting_control_key(event, window, cx)))
            .child(div().min_w_0().flex_1().when(number, |input| input.max_w(px(138.))).child(control));
        if number && !inspection.has_policy_value && width > 205. {
            for (symbol, step, text) in [("remove", -1., local("Decrease", "Уменьшить")), ("add", 1., local("Increase", "Увеличить"))] {
                quick = quick.child(
                    self.icon(symbol, 27., 14., secondary)
                        .id((symbol, index))
                        .debug_selector(|| format!("jde-step-{symbol}"))
                        .role(Role::Button)
                        .aria_label(text)
                        .rounded(px(7.))
                        .bg(self.color("editor.background"))
                        .cursor_pointer()
                        .hover(move |b| b.bg(hover))
                        .on_click(cx.listener(move |w, _, _, cx| w.preview_step_value(index, step, cx))),
                );
            }
        }
        let reset = inspection.is_configured && !inspection.has_policy_value;
        let mut source = format!("{} · {}", local("Active", "Действует"), inspection.source);
        if inspection.source_language
            && let Some(language) = parse_query(&editor.search.value).language_filter
        {
            source.push_str(" · ");
            source.push_str(&language);
        }
        let line = |name: String, value: &Value| {
            div()
                .mt(px(7.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().truncate().min_w_0().text_color(secondary).child(name))
                .child(div().truncate().max_w(gpui::relative(0.52)).font_weight(FontWeight::MEDIUM).child(summary(value, setting)))
        };
        let theme_snow = if setting.key == "workbench.colorTheme" && self.theme.settings_id == "JDE Evergreen" {
            editor.model.index_of(SNOW)
        } else {
            None
        };
        let panel = detail
            .child(quick)
            .when_some(theme_snow, |panel, index| panel.child(div().mt(px(12.)).child(self.preview_snow_switch(index, window, cx))))
            .when(reset, |detail| {
                detail.child(
                    div()
                        .id(("jde-reset", index))
                        .debug_selector(|| "jde-reset".to_string())
                        .role(Role::Button)
                        .aria_label(tr("Reset Setting"))
                        .cursor_pointer()
                        .mt(px(9.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(accent)
                        .hover(|b| b.underline())
                        .child(self.icon("discard", 16., 15., accent))
                        .child(local("Reset", "Сбросить"))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.settings_editor.value = None;
                            w.settings_editor.writing = None;
                            w.write_setting(index, None, true, cx);
                        })),
                )
            })
            .child(
                div()
                    .mt(px(17.))
                    .child(line(source, &inspection.effective_value))
                    .child(line(local("Default Value", "Стандартное значение").into(), &inspection.default_value)),
            )
            .child(self.preview_sample(setting, inspection, cx));
        div()
            .id(("jde-setting-inspector", index))
            .rounded(px(18.))
            .size_full()
            .overflow_y_scroll()
            .bg(self.color("sideBar.background"))
            .p(px(if width > 320. { 21. } else { 13. }))
            .child(panel)
            .into_any_element()
    }

    fn preview_step_value(&mut self, index: usize, step: f64, cx: &mut Context<Self>) {
        let editor = &self.settings_editor;
        if editor.focused_setting() != Some(index) || editor.inspections[index].has_policy_value {
            return;
        }
        let setting = &editor.model.settings[index];
        let kind = value_type(setting);
        let current = match &editor.value {
            Some((edited, input)) if *edited == index => parse_typed_value(&setting.schema, kind, &input.value).ok().and_then(|v| v.as_f64()),
            _ => editor.inspections[index].value.as_f64(),
        };
        if let Some(value) = current
            && let Ok(next) = parse_typed_value(&setting.schema, kind, &(value + step).to_string())
        {
            self.settings_editor.writing = None;
            self.settings_editor.value = None;
            self.write_setting(index, Some(next), false, cx);
        }
    }

    fn preview_sample(&self, setting: &Setting, inspection: &Inspection, cx: &mut Context<Self>) -> Div {
        let terminal = matches!(setting.key.as_str(), "terminal.integrated.fontSize" | "terminal.integrated.fontFamily");
        let font = FONT_KEYS.contains(&setting.key.as_str());
        let secondary = self.foreground_or("descriptionForeground");
        let title = if font || terminal { local("Preview", "Предпросмотр") } else { "settings.json" };
        let sample = div().mt(px(23.)).text_size(px(13.)).text_color(secondary).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(div().text_size(px(16.)).text_color(self.color("foreground")).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    self.icon("edit", 24., 14., secondary)
                        .id("jde-preview-json")
                        .role(Role::Button)
                        .aria_label(tr("Edit in settings.json"))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                        .on_click(cx.listener(|w, _, window, cx| {
                            let key = w.settings_editor.preview.selected.clone();
                            w.settings_write_now(cx);
                            w.open_jde_settings_json(key, window, cx);
                        })),
                ),
        );
        let mut code = div()
            .id("jde-setting-sample")
            .mt(px(9.))
            .rounded(px(12.))
            .p(px(13.))
            .overflow_x_scroll()
            .max_h(px(260.))
            .overflow_y_scroll()
            .bg(self.color("editor.background"))
            .text_color(self.color("editor.foreground"))
            .font_family("JDE Halo Mono");
        if font || terminal {
            // The inspected resource can be a different folder or language from the active document.
            let effective = |key: &str| {
                let editor = &self.settings_editor;
                editor
                    .model
                    .index_of(key)
                    .map(|id| editor.inspections[id].effective_value.clone())
                    .unwrap_or_else(|| self.setting(key))
            };
            let family = effective(if terminal { "terminal.integrated.fontFamily" } else { "editor.fontFamily" });
            let family = family.as_str().unwrap_or("").split(',').next().unwrap_or_default().trim().trim_matches(['\'', '"']);
            let size = effective(if terminal { "terminal.integrated.fontSize" } else { "editor.fontSize" })
                .as_f64()
                .unwrap_or(14.)
                .clamp(6., 100.) as f32;
            let height = effective(if terminal { "terminal.integrated.lineHeight" } else { "editor.lineHeight" })
                .as_f64()
                .unwrap_or_default() as f32;
            let height = if terminal {
                size * height.max(1.)
            } else if height <= 0. {
                size * 1.5
            } else if height < 8. {
                height * size
            } else {
                height
            };
            let weight = effective("editor.fontWeight");
            let weight = match weight.as_str().unwrap_or_default() {
                "bold" => FontWeight::BOLD,
                value => FontWeight(value.parse::<f32>().unwrap_or(400.).clamp(100., 900.)),
            };
            let name = if terminal { "Terminal" } else { "flight.rs" };
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(13.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(secondary)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(self.icon(if terminal { "terminal" } else { "file-code" }, 16., 14., self.foreground_or("terminal.ansiYellow")))
                        .child(name),
                )
                .child(format!("{size:.0} / {height:.0} px"));
            let body = div()
                .whitespace_nowrap()
                .when(!family.is_empty(), |code| code.font_family(family.to_owned()))
                .text_size(px(size))
                .line_height(px(height.clamp(6., 180.)))
                .when(!terminal, |code| code.font_weight(weight));
            let token = |text: &'static str, color: &str| div().flex_none().text_color(self.foreground_or(color)).child(text);
            let body = if terminal {
                body.child(token("$ cargo check", "terminal.ansiGreen"))
                    .child(div().child("    Checking jde"))
                    .child(div().child("    Finished"))
            } else {
                body.child(
                    div()
                        .flex()
                        .child(token("fn ", "terminal.ansiMagenta"))
                        .child(token("next_burn", "terminal.ansiBlue"))
                        .child("(fuel: ")
                        .child(token("u32", "terminal.ansiYellow"))
                        .child(") -> ")
                        .child(token("bool", "terminal.ansiYellow"))
                        .child(" {"),
                )
                .child(token(local("    // Landing reserve", "    // Резерв для посадки"), "descriptionForeground"))
                .child(
                    div()
                        .flex()
                        .child(token("    let ", "terminal.ansiMagenta"))
                        .child("reserve = ")
                        .child(token("42", "terminal.ansiRed"))
                        .child(";"),
                )
                .child(div().child("    fuel >= reserve"))
                .child(div().child("}"))
            };
            code = code.child(header).child(body);
        } else {
            let text = setting_as_json(&setting.key, &inspection.value);
            let block = format!("{{\n  {}\n}}", text.replace('\n', "\n  "));
            code = code.child(block);
        }
        sample.child(code)
    }

    pub(super) fn copy_jde_version(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(crate::product::display_version()));
        self.settings_editor.preview.version_copied = true;
        cx.notify();
    }

    fn preview_about(&self, width: f32, height: f32, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        static ORBITS: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Svg, include_bytes!("about-orbits.svg").to_vec())));
        let width = (width - 22.).clamp(0., 536.);
        let small = height < 560. || width < 420.;
        let art_width = if small { width.min(353.) } else { width };
        let secondary = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("textLink.foreground");
        let copied = self.settings_editor.preview.version_copied;
        let version = crate::product::display_version();
        let author = crate::product::get("jdeCreator")
            .as_str()
            .and_then(|author| author.split(" (").next())
            .unwrap_or("Maxim Gurevich");
        let art = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(art_width))
            .h(px(art_width * 216. / 536.))
            .child(div().absolute().inset_0().child(img(ORBITS.clone()).size_full()))
            .child(art::logo(art_width * 0.25));
        let copy = div()
            .id("jde-about-copy")
            .debug_selector(|| "jde-about-copy".to_string())
            .role(Role::Button)
            .aria_label(local("Copy JDE Version", "Скопировать версию JDE"))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .rounded(px(9.))
            .px(px(11.))
            .py(px(6.))
            .mt(px(12.))
            .text_color(if copied { accent } else { secondary })
            .text_size(px(13.))
            .font_family("JDE Halo Mono")
            .hover(|button| button.bg(self.color("toolbar.hoverBackground")))
            .child(version)
            .child(self.icon(if copied { "check" } else { "copy" }, 16., 15., if copied { accent } else { secondary }))
            .when(copied, |copy| copy.child(local("Copied", "Скопировано")))
            .on_click(cx.listener(|w, _, _, cx| w.copy_jde_version(cx)));
        let credit = |text: &'static str, brand: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(14.))
                .text_color(secondary)
                .child(text)
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(self.color("foreground")).child(brand))
        };
        let contents = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .flex_1()
            .gap(px(6.))
            .py(px(10.))
            .child(art)
            .child(
                div()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if small { 38. } else { 52. }))
                    .line_height(px(if small { 44. } else { 59. }))
                    .child("JDE"),
            )
            .child(div().text_size(px(if small { 15. } else { 18. })).text_color(secondary).child("Just Development Environment"))
            .child(copy)
            .child(div().text_size(px(12.)).text_color(secondary).child(format!(
                "{} {} · {}",
                local("Build", "Сборка"), crate::product::get("release").as_u64().unwrap_or_default(),
                if crate::product::get("updateUrl").as_str().is_some_and(|url| !url.is_empty()) {
                    local("JDE Update Channel", "Канал обновлений JDE")
                } else {
                    local("Manual Updates", "Обновление вручную")
                }
            )))
            .child(
                div()
                    .mt(px(if small { 10. } else { 24. }))
                    .flex()
                    .items_center()
                    .flex_col()
                    .gap(px(5.))
                    .child(credit("Powered by", "Vesper"))
                    .child(credit("Designed by", "Halo Engine")),
            );
        let footer = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(12.))
            .text_color(secondary)
            .child(format!("© 2026 {author}"))
            .child(
                self.icon("info", 26., 15., secondary)
                    .id("jde-about-details")
                    .role(Role::Button)
                    .aria_label(local("System Information", "Сведения о системе"))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                    .child(self.hover_target(
                        "jde-details-hint",
                        HoverContent::Text(local("System Information", "Сведения о системе").into()),
                        HoverOptions::mouse(),
                    ))
                    .on_click(cx.listener(|w, _, window, cx| w.show_about_dialog(window, cx))),
            );
        div()
            .id("jde-about")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(div().min_h_full().flex().flex_col().items_center().child(contents).child(footer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_setting_units_and_cursor_labels_follow_their_context() {
        let _ru = crate::nls::test_pack::russian();
        let mut setting = Setting {
            key: "editor.lineHeight".into(),
            ..Setting::default()
        };
        for (value, label) in [(json!(0), "Авто"), (json!(1.5), "1.5×"), (json!(7.9), "7.9×"), (json!(8), "8 px"), (json!(21), "21 px")] {
            assert_eq!(summary(&value, &setting), label);
        }
        setting.key = "editor.cursorStyle".into();
        assert_eq!(setting_enum_label(&setting, &json!("line")), "Линия");
        setting.key = "editor.fontWeight".into();
        assert_eq!(summary(&json!("normal"), &setting), "Обычное");
        setting.extension_id = Some("example.provider".into());
        assert_eq!(summary(&json!("normal"), &setting), "normal");
        crate::nls::set_ui_russian(false);
        setting.key = "editor.lineHeight".into();
        assert_eq!(summary(&json!(0), &setting), "Auto");
    }
}
