//! Compact settings share the same target, inspections and write path as the full catalogue.
use super::*;
use crate::theme::{JDE_THEMES, jde_theme_label};

fn version_caption() -> String {
    let version = crate::product::display_version();
    match crate::product::get("release").as_u64().filter(|n| *n > 0) {
        Some(build) => format!("JDE {version} · {} {build}", local("Build", "Сборка")),
        None => format!("JDE {version}"),
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(in crate::workbench::settings_editor_view) enum BasicSection {
    #[default]
    General,
    Editor,
    Files,
    Terminal,
    Window,
}

// Extra tabs use the registry's control type and the same list for drawing
// and key navigation. The General tab has compound controls (indentation,
// save delay), so it keeps its explicit order below.
type Field = (&'static str, &'static str, &'static str);

// Keep the delay and indent selectors usable at 18 px. Below this breakpoint
// the whole control moves under its label, while switches stay on the right.
fn basic_field_width(width: f32, scale: f32) -> f32 {
    if width < 400. * scale { width } else { (width - 150. * scale).min(260. * scale) }
}

impl BasicSection {
    pub(super) const ALL: [Self; 5] = [Self::General, Self::Editor, Self::Files, Self::Terminal, Self::Window];

    fn tab(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::General => ("general", "settings-gear", local("General", "Основные")),
            Self::Editor => ("editor", "code", local("Editor", "Редактор")),
            Self::Files => ("files", "files", local("Files", "Файлы")),
            Self::Terminal => ("terminal", "terminal", local("Terminal", "Терминал")),
            Self::Window => ("window", "window", local("Window", "Окно")),
        }
    }

    fn fields(self) -> &'static [Field] {
        match self {
            Self::General => &[],
            Self::Editor => &[
                ("editor.lineNumbers", "Line Numbers", "Номера строк"),
                ("editor.cursorStyle", "Cursor", "Курсор"),
                ("editor.renderWhitespace", "Whitespace", "Пробелы"),
                ("editor.minimap.enabled", "Minimap", "Мини-карта"),
                ("editor.detectIndentation", "Detect Indentation", "Определять отступы"),
                ("editor.formatOnPaste", "Format on Paste", "Форматировать при вставке"),
            ],
            Self::Files => &[
                ("files.eol", "Line Ending", "Конец строки"),
                ("files.trimTrailingWhitespace", "Trim Trailing Whitespace", "Убирать пробелы в конце строк"),
                ("files.insertFinalNewline", "Insert Final Newline", "Добавлять перевод строки в конце"),
                ("files.trimFinalNewlines", "Trim Final Newlines", "Убирать лишние пустые строки в конце"),
                ("explorer.compactFolders", "Compact Folders", "Объединять цепочки папок"),
                ("explorer.confirmDelete", "Confirm File Deletion", "Подтверждать удаление"),
            ],
            Self::Terminal => &[
                ("terminal.integrated.fontFamily", "Font", "Шрифт"),
                ("terminal.integrated.fontSize", "Font Size", "Размер шрифта"),
                ("terminal.integrated.cursorStyle", "Cursor", "Курсор"),
                ("terminal.integrated.cursorBlinking", "Blinking Cursor", "Мигание курсора"),
                ("terminal.integrated.copyOnSelection", "Copy on Selection", "Копировать при выделении"),
                ("terminal.integrated.scrollback", "Scrollback Lines", "Строк в истории"),
            ],
            Self::Window => &[
                (UI_FAMILY, "Family", "Гарнитура"),
                (UI_SIZE, "Font Size", "Размер шрифта"),
                ("workbench.sideBar.location", "Primary Sidebar", "Боковая панель"),
                ("workbench.editor.showTabs", "Tabs", "Вкладки"),
                ("workbench.editor.wrapTabs", "Wrap Tabs", "Вкладки в несколько рядов"),
                ("workbench.editor.enablePreview", "Preview Files on Single Click", "Предпросмотр по одному щелчку"),
                ("breadcrumbs.enabled", "Breadcrumbs", "Путь к файлу"),
                ("workbench.statusBar.visible", "Status Bar", "Строка состояния"),
            ],
        }
    }
}

pub(super) fn option_label(key: &str, value: &str) -> Option<&'static str> {
    Some(match (key, value) {
        ("editor.lineNumbers", "on") => local("On", "Вкл."),
        ("editor.lineNumbers", "off") => local("Off", "Выкл."),
        ("editor.lineNumbers", "relative") => local("Relative", "Относительные"),
        ("editor.lineNumbers", "interval") => local("Every 10 Lines", "Каждые 10 строк"),
        ("editor.renderWhitespace", "none") => local("Never", "Никогда"),
        ("editor.renderWhitespace", "all") => local("Always", "Всегда"),
        ("editor.renderWhitespace", "boundary") => local("Except Single Spaces", "Кроме одиночных"),
        ("editor.renderWhitespace", "selection") => local("In Selection", "В выделении"),
        ("editor.renderWhitespace", "trailing") => local("Trailing", "В конце строки"),
        ("editor.cursorStyle" | "terminal.integrated.cursorStyle", "block") => local("Block", "Блок"),
        ("editor.cursorStyle" | "terminal.integrated.cursorStyle", "line") => local("Line", "Линия"),
        ("editor.cursorStyle" | "terminal.integrated.cursorStyle", "underline") => local("Underline", "Подчёркивание"),
        ("editor.cursorStyle", "line-thin") => local("Thin Line", "Тонкая линия"),
        ("editor.cursorStyle", "block-outline") => local("Block Outline", "Контур блока"),
        ("editor.cursorStyle", "underline-thin") => local("Thin Underline", "Тонкое подчёркивание"),
        ("workbench.sideBar.location", "left") => local("Left", "Слева"),
        ("workbench.sideBar.location", "right") => local("Right", "Справа"),
        ("workbench.editor.showTabs", "multiple") => local("All Tabs", "Все вкладки"),
        ("workbench.editor.showTabs", "single") => local("Single Tab", "Одна вкладка"),
        ("workbench.editor.showTabs", "none") => local("Hidden", "Скрыты"),
        ("files.eol", "auto") => local("Automatic", "Автоматически"),
        ("files.eol", "\n") => "LF",
        ("files.eol", "\r\n") => "CRLF",
        _ => return None,
    })
}


impl SettingsEditor {
    pub(in crate::workbench) fn show_basics(&self) -> bool {
        self.preview.previous.is_none() && self.results.is_none() && matches!(self.category.as_deref(), None | Some("all"))
    }

    fn basic_value(&self, key: &str) -> &Value {
        self.model.index_of(key).map(|id| &self.inspections[id].value).unwrap_or(&Value::Null)
    }

    // Keyboard navigation follows the visible controls, never the registry order.
    pub(super) fn basic_keys(&self) -> Vec<&'static str> {
        let fields = self.preview.basic_section.fields();
        if !fields.is_empty() {
            return fields.iter().map(|field| field.0).filter(|key| self.basic_key_visible(key)).collect();
        }
        let mut keys = vec![
            self.preview.theme_key,
            "editor.fontFamily",
            "editor.fontSize",
            "editor.wordWrap",
            "editor.insertSpaces",
            "editor.tabSize",
        ];
        if self.basic_value(self.preview.theme_key) == "JDE Evergreen" {
            keys.push(SNOW);
        }
        keys.push("files.autoSave");
        if self.basic_value("files.autoSave") == "afterDelay" {
            keys.push("files.autoSaveDelay");
        }
        keys.push("editor.formatOnSave");
        keys
    }

    fn basic_key_visible(&self, key: &str) -> bool {
        !matches!(key, UI_FAMILY | UI_SIZE) || self.target == Target::UserLocal
    }
}

fn first_family(font: &Value) -> &str {
    font.as_str().unwrap_or_default().split(',').next().unwrap_or_default().trim().trim_matches(['\'', '"'])
}

fn delay_label(ms: u64) -> String {
    if ms >= 1000 && ms.is_multiple_of(1000) { format!("{} {}", ms / 1000, local("s", "с")) } else { format!("{ms} {}", local("ms", "мс")) }
}

impl Workbench {
    pub(super) fn basic_write(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.settings_write_now(cx);
        let editor = &mut self.settings_editor;
        // A menu can outlive a registry refresh. Resolve its key again and
        // discard actions from a dismissed dialog or previous search.
        if !editor.open || !editor.show_basics() || editor.searching.is_some() {
            return;
        }
        let Some(index) = editor.model.index_of(key) else { return };
        if editor.inspections[index].has_policy_value {
            return;
        }
        let Some(row) = editor.rows.iter().position(|row| matches!(row, Row::Setting(id, _) if *id == index)) else { return };
        editor.value = None;
        editor.dropdown = None;
        editor.focused = Some(row);
        editor.preview.selected = Some(key.to_owned());
        self.write_setting(index, Some(value), false, cx);
    }

    pub(in crate::workbench::settings_editor_view) fn toggle_basic_wrap(&mut self, index: usize, cx: &mut Context<Self>) {
        let value = &self.settings_editor.inspections[index].value;
        self.basic_write("editor.wordWrap", json!(if value == "off" { "on" } else { "off" }), cx);
    }

    fn basic_switch(&self, key: &'static str, title: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let Some(index) = editor.model.index_of(key) else { return div().into_any_element() };
        let inspection = &editor.inspections[index];
        let checked = if key == "editor.wordWrap" { inspection.value != "off" } else { inspection.value == true };
        let disabled = inspection.has_policy_value || editor.searching.is_some();
        let change = move |w: &mut Self, cx: &mut Context<Self>| {
            // Mouse and keyboard events may arrive between two paints.
            let current = w.settings_editor.basic_value(key);
            let next = if key == "editor.wordWrap" { json!(if current == "off" { "on" } else { "off" }) } else { json!(current != true) };
            w.basic_write(key, next, cx);
        };
        div()
            .id(("jde-basic-switch", index))
            .debug_selector(|| format!("setting-checkbox-{key}"))
            .role(Role::Switch)
            .aria_label(title)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_disabled(disabled)
            .w(px(39.))
            .h(px(23.))
            .rounded_full()
            .p(px(2.))
            .border_1()
            .border_color(gpui::transparent_black())
            .flex()
            .flex_none()
            .items_center()
            .bg(if checked { self.color("button.background") } else { self.foreground_or("descriptionForeground") })
            .when(checked, |bar| bar.justify_end())
            .child(div().size(px(17.)).rounded_full().bg(if checked { self.color("button.foreground") } else { self.color("editor.background") }))
            .when(disabled, |bar| bar.opacity(0.5))
            .when(!disabled, |bar| {
                bar.cursor_pointer()
                    .tab_index(0)
                    .hover(|bar| bar.border_color(self.color("focusBorder")))
                    .active(|bar| bar.opacity(0.78))
                    .focus(|bar| bar.border_color(self.color("focusBorder")))
                    .on_click(cx.listener(move |w, _, _, cx| change(w, cx)))
                    .on_key_down(cx.listener(move |w, e: &KeyDownEvent, _, cx| {
                        if matches!(e.keystroke.key.as_str(), "space" | "enter") {
                            cx.stop_propagation();
                            change(w, cx);
                        }
                    }))
            })
            .into_any_element()
    }

    fn basic_row(&self, key: &'static str, label: &'static str, control: AnyElement, window: &Window, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let Some(index) = editor.model.index_of(key) else { return div() };
        let focused = editor.focused_setting() == Some(index) && (editor.tree_focus.is_focused(window) || editor.control_focus.is_focused(window));
        let color = self.foreground_or(if focused { "textLink.foreground" } else { "descriptionForeground" });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .w_full()
            .min_h(px(45.))
            .py(px(5.))
            .gap(px(10.))
            .child(
                div().flex().flex_1().min_w(px(95.)).items_center().gap(px(10.))
                    .child(art::setting_icon(key, 17., color.into()))
                    .child(div().min_w_0().flex_1().when(focused, |title| title.text_color(color)).child(label)),
            )
            .child(control)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let anchor = gpui::Bounds { origin: event.position, size: gpui::Size::default() };
                    w.settings_write_now(cx);
                    w.show_setting_context_menu(index, anchor, window, cx);
                }),
            )
    }

    fn basic_size(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let disabled = editor.inspections[index].has_policy_value || editor.searching.is_some();
        let step = |icon: &'static str, label: &'static str, delta: f64, cx: &mut Context<Self>| {
            let setting = &editor.model.settings[index];
            let limit = if delta < 0. { "minimum" } else { "maximum" };
            let disabled = disabled || (setting.key == UI_SIZE && setting.schema[limit].as_f64().is_some_and(|bound| {
                editor.inspections[index].value.as_f64().is_some_and(|n| if delta < 0. { n <= bound } else { n >= bound })
            }));
            let change = move |w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                if w.settings_editor.focused_setting() != Some(index) {
                    w.settings_write_now(cx);
                    let row = w.settings_editor.rows.iter().position(|r| matches!(r,Row::Setting(i,_) if *i == index));
                    w.focus_settings_tree(row, window, cx);
                }
                w.preview_step_value(index, delta, cx);
            };
            self.icon(icon, 27., 14., self.foreground_or("icon.foreground"))
                .id(SharedString::from(format!("jde-basic-step-{icon}")))
                .debug_selector(|| format!("jde-step-{icon}"))
                .role(Role::Button)
                .aria_label(label)
                .aria_disabled(disabled)
                .rounded(px(7.))
                .bg(self.color("settings.numberInputBackground"))
                .border_1()
                .border_color(gpui::transparent_black())
                .when(disabled, |button| button.opacity(0.45))
                .when(!disabled, |button| {
                    button
                        .tab_index(0)
                        .cursor_pointer()
                        .focus(|b| b.border_color(self.color("focusBorder")))
                        .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                        .on_click(cx.listener(move |w, _, window, cx| change(w, window, cx)))
                        .on_key_down(cx.listener(move |w, event: &KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                change(w, window, cx);
                            }
                        }))
                })
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(step("remove", local("Decrease", "Уменьшить"), -1., cx))
            .child(div().w(px(68.)).child(self.text_control(index, value_type(&editor.model.settings[index]), window, cx)))
            .child(step("add", local("Increase", "Увеличить"), 1., cx))
            .into_any_element()
    }
}

// Short lists reuse the workbench's anchored context menu. Their final action
// opens the exact setting for a custom value, without losing the current scope.
const SCOPE: &str = "scope";

impl Workbench {
    fn basic_options(&mut self, key: &'static str, anchor: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_write_now(cx);
        let mut actions = Vec::new();
        let mut add = |value: Value, title: String, checked: bool| {
            let id = format!("_settingsEditor.basic.{key}.{}", actions.len());
            if self.commands.get(&id).is_none() {
                self.commands.register(id.clone(), move |w, _, window, cx| {
                    if !w.settings_editor.open || !w.settings_editor.show_basics() {
                        return Outcome::done();
                    }
                    if key == SCOPE {
                        match value.as_str() {
                            Some("workspace") => w.set_settings_target(Target::Workspace, None, cx),
                            Some("folder") => {
                                w.show_settings_folder_menu(gpui::Bounds { origin: window.mouse_position(), size: gpui::Size::default() }, window, cx)
                            }
                            _ => w.set_settings_target(Target::UserLocal, None, cx),
                        }
                    } else if value.is_null() {
                        w.reveal_setting_link(key, window, cx);
                        w.focus_setting_control(window, cx);
                    } else {
                        w.basic_write(key, value.clone(), cx);
                    }
                    Outcome::done()
                });
            }
            actions.push(MenuAction::Command { id, title, checked, enabled: true, alt: None });
        };
        let editor = &self.settings_editor;
        let current = editor.basic_value(key);
        match key {
            SCOPE => {
                let workspace = self.settings.lock().unwrap();
                add(json!("user"), local("For Me", "Для меня").into(), editor.target == Target::UserLocal);
                if let Some(workspace) = workspace.workspace.as_ref() {
                    add(json!("workspace"), local("Workspace", "Рабочая область").into(), editor.target == Target::Workspace);
                    if workspace.file.is_some() && !workspace.folders.is_empty() {
                        add(json!("folder"), local("Folder…", "Папка…").into(), editor.target == Target::WorkspaceFolder);
                    }
                }
            }
            "editor.insertSpaces" => {
                add(json!(true), local("Spaces", "Пробелы").into(), current == true);
                add(json!(false), local("Tabs", "Табуляция").into(), current == false);
            }
            "editor.fontFamily" | "terminal.integrated.fontFamily" => {
                if key == "terminal.integrated.fontFamily" {
                    add(json!(""), local("Editor Font", "Шрифт редактора").into(), first_family(current).is_empty());
                }
                for font in ["'JDE Halo Mono', Menlo, monospace", "Menlo, Monaco, monospace", "Monaco, monospace", "'Courier New', monospace"] {
                    let v = json!(font);
                    let family = first_family(&v);
                    add(v.clone(), family.to_string(), first_family(current) == family);
                }
                add(Value::Null, local("Custom Font…", "Свой шрифт…").into(), false);
            }
            "editor.tabSize" => {
                for spaces in [1, 2, 3, 4, 6, 8] {
                    add(json!(spaces), spaces.to_string(), current.as_f64() == Some(spaces as f64));
                }
                add(Value::Null, local("Custom…", "Другое…").into(), false);
            }
            "files.autoSaveDelay" => {
                for ms in [250, 500, 1000, 2000, 3000, 5000] {
                    add(json!(ms), delay_label(ms), current.as_f64() == Some(ms as f64));
                }
                add(Value::Null, local("Custom Delay…", "Другая задержка…").into(), false);
            }
            _ => return,
        }
        let context = self.key_context(window);
        self.show_context_menu_actions(actions, &context, anchor, Vec::new(), window, cx);
    }

    fn basic_select(&self, key: &'static str, title: String, width: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        if let Some((index, _)) = editor.value.as_ref()
            && editor.model.settings[*index].key == key
            && editor.value_focus.is_focused(window)
        {
            return div().w(px(width)).child(self.text_control(*index, value_type(&editor.model.settings[*index]), window, cx)).into_any_element();
        }
        let disabled = editor.searching.is_some() || editor.model.index_of(key).is_some_and(|id| editor.inspections[id].has_policy_value);
        let open = move |w: &mut Self, event: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
            let anchor = gpui::Bounds { origin: event.position(), size: gpui::Size::default() };
            w.basic_options(key, anchor, window, cx);
        };
        div()
            .id(SharedString::from(format!("jde-select-{key}")))
            .debug_selector(|| format!("jde-select-{key}"))
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_disabled(disabled)
            .w(px(width))
            .max_w_full()
            .min_h(px(if key == SCOPE { 40. } else { 28. }))
            .py(px(3.))
            .px(px(9.))
            .flex()
            .items_center()
            .justify_between()
            .bg(self.color("settings.dropdownBackground"))
            .text_color(self.color("settings.dropdownForeground"))
            .rounded(px(9.))
            .border_1()
            .border_color(self.color("settings.dropdownBorder"))
            .child(div().min_w_0().truncate().child(title))
            .child(self.icon("chevron-down", 15., 14., self.foreground_or("icon.foreground")).flex_none())
            .when(disabled, |b| b.opacity(0.55))
            .when(!disabled, |b| {
                b.cursor_pointer()
                    .tab_index(0)
                    .focus(|b| b.border_color(self.color("focusBorder")))
                    .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                    .active(|b| b.border_color(self.color("focusBorder")))
                    .on_click(cx.listener(open))
            })
            .into_any_element()
    }

    fn basic_toolbar(&self, width: f32, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let scope = match self.settings_editor.target {
            Target::Workspace => local("Workspace", "Рабочая область").to_owned(),
            Target::WorkspaceFolder => self
                .settings_editor
                .folder
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr("Folder").into()),
            _ => local("For Me", "Для меня").to_owned(),
        };
        let narrow = width < 670. * scale;
        let compact = width < 440. * scale;
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .max_w_full()
            .gap(px(12.))
            .child(self.basic_select(SCOPE, scope, (166. * scale).min((width - 52.).max(0.)), window, cx))
            .child(self.advanced_toggle(compact, cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .gap(px(14.))
            .when(narrow, |bar| bar.flex_col())
            .child(div().min_w_0().when(narrow, |field| field.w_full()).when(!narrow, |field| field.flex_1()).child(self.settings_search(window, cx)))
            .child(tools)
    }

    #[cfg(all(test, feature = "screenshot"))]
    pub(in crate::workbench) fn preview_open_basic_section(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_basic_section(BasicSection::ALL[n], window, cx);
    }

    fn select_basic_section(&mut self, section: BasicSection, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_editor.show_basics() || self.settings_editor.preview.basic_section == section || self.settings_editor.searching.is_some() {
            return;
        }
        self.settings_write_now(cx);
        let editor = &mut self.settings_editor;
        editor.value = None;
        editor.value_view.reset();
        editor.dropdown = None;
        editor.suggest = None;
        editor.preview.selected = (section == BasicSection::General).then(|| "editor.fontSize".into());
        editor.preview.basic_section = section;
        editor.rebuild_navigator();
        editor.tree.reset(editor.rows.len());
        window.focus(&editor.tree_focus, cx);
        if section == BasicSection::Window && editor.target == Target::UserLocal {
            self.load_interface_fonts(cx);
        }
        cx.notify();
    }

    fn basic_sections(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let selected = self.settings_editor.preview.basic_section;
        let compact = width < 600.;
        let buttons = BasicSection::ALL.into_iter().map(|section| {
            let (id, icon, label) = section.tab();
            let active = section == selected;
            let color = self.foreground_or(if active { "textLink.foreground" } else { "descriptionForeground" });
            div()
                .id(("jde-basic-section", section as usize))
                .debug_selector(|| format!("jde-basic-section-{id}"))
                .role(Role::Button)
                .aria_label(label)
                .aria_selected(active)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .flex_none()
                .min_h(px(32.))
                .py(px(4.))
                .px(px(if compact { 9. } else { 13. }))
                .gap(px(7.))
                .rounded(px(11.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .border_1()
                .border_color(gpui::transparent_black())
                .focus(|button| button.border_color(self.color("focusBorder")))
                .when(active, |button| button.bg(self.color("toolbar.hoverBackground")))
                .when(!active, |button| button.hover(|b| b.bg(self.color("list.hoverBackground"))))
                .active(|b| b.bg(self.color("toolbar.activeBackground")))
                .when(!compact, |button| button.child(self.icon(icon, 16., 16., color).flex_none()))
                .child(label)
                .on_click(cx.listener(move |w, _, window, cx| w.select_basic_section(section, window, cx)))
                .on_key_down(cx.listener(move |w, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        w.select_basic_section(section, window, cx);
                    }
                }))
        });
        div().flex().flex_none().flex_wrap().w_full().gap(px(5.)).children(buttons)
    }

    fn basic_section_form(&self, width: f32, field: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let section = editor.preview.basic_section;
        let groups = match section {
            BasicSection::Editor => (local("Code View", "Вид кода"), 4, local("Editing", "Правка")),
            BasicSection::Files => (local("On Save", "При сохранении"), 4, local("Explorer", "Проводник")),
            BasicSection::Terminal => (local("Text and Cursor", "Текст и курсор"), 4, local("Selection and History", "Выделение и история")),
            BasicSection::Window => (local("Interface Font", "Шрифт интерфейса"), 2, local("Layout and Tabs", "Панели и вкладки")),
            BasicSection::General => unreachable!("compound controls are drawn in basic_form"),
        };
        let mut form = div().w(px(width)).flex_none().flex().flex_col();
        let mut heading = Some(groups.0);
        for (i, &(key, en, ru)) in section.fields().iter().enumerate() {
            if i == groups.1 {
                heading = Some(groups.2);
            }
            if !editor.basic_key_visible(key) {
                continue;
            }
            let Some(index) = editor.model.index_of(key) else { continue };
            let label = local(en, ru);
            let control = match value_type(&editor.model.settings[index]) {
                ValueType::Boolean => self.basic_switch(key, label, cx),
                ValueType::Enum => self.enum_control_width(index, field, cx),
                ValueType::String if key == UI_FAMILY => self.interface_font_select(index, field, cx),
                ValueType::String => {
                    let name = first_family(editor.basic_value(key));
                    let font = if name.is_empty() { local("Editor Font", "Шрифт редактора") } else { name };
                    self.basic_select(key, font.into(), field, window, cx)
                }
                ValueType::Number | ValueType::Integer if matches!(key, "terminal.integrated.fontSize" | UI_SIZE) => {
                    div().w(px(field)).child(self.basic_size(index, window, cx)).into_any_element()
                }
                kind if is_text_control(kind) => div().w(px(field)).child(self.text_control(index, kind, window, cx)).into_any_element(),
                _ => continue,
            };
            if let Some(title) = heading.take() {
                let first = section == BasicSection::Window && i < groups.1;
                let above = i >= groups.1 && (section != BasicSection::Window || editor.basic_key_visible(UI_FAMILY));
                let heading = div().flex().flex_none().flex_wrap().items_center().justify_between().mb(px(6.)).when(above, |h| h.mt(px(18.)))
                    .child(self.preview_heading(title.into()))
                    .when(first, |h| h.child(self.interface_font_reset(cx)));
                form = form.child(heading);
            }
            form = form.child(self.basic_row(key, label, control, window, cx));
        }
        if editor.rows.is_empty() {
            form = form.child(div().text_color(self.foreground_or("descriptionForeground")).child(local(
                "Choose the workspace or your personal settings to edit this section.",
                "Чтобы изменить этот раздел, выберите рабочую область или «Для меня».",
            )));
        }
        form
    }

    fn basic_form(&self, width: f32, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let field = basic_field_width(width, scale);
        if editor.preview.basic_section != BasicSection::General {
            return self.basic_section_form(width, field, window, cx);
        }
        let mut form = div().w(px(width)).flex_none().flex().flex_col().child(self.preview_heading(local("Appearance", "Внешний вид").into()).mb(px(6.)));
        let item = |key| editor.model.index_of(key);
        let theme = editor.preview.theme_key;
        if let Some(id) = item(theme) {
            let control = div().w(px(field)).child(self.enum_control_width(id, field, cx)).into_any_element();
            form = form.child(self.basic_row(theme, local("Theme", "Тема"), control, window, cx));
        }
        let font = first_family(editor.basic_value("editor.fontFamily"));
        let control = self.basic_select("editor.fontFamily", font.into(), field, window, cx);
        form = form.child(self.basic_row("editor.fontFamily", local("Font", "Шрифт"), control, window, cx));
        if let Some(id) = item("editor.fontSize") {
            let control = div().w(px(field)).child(self.basic_size(id, window, cx)).into_any_element();
            form = form.child(self.basic_row("editor.fontSize", local("Size", "Размер"), control, window, cx));
        }
        let wrap = local("Word Wrap", "Перенос строк");
        let control = self.basic_switch("editor.wordWrap", wrap, cx);
        form = form.child(self.basic_row("editor.wordWrap", wrap, control, window, cx));
        let spaces = if editor.basic_value("editor.insertSpaces") == false { local("Tabs", "Табуляция") } else { local("Spaces", "Пробелы") };
        let size = editor.basic_value("editor.tabSize").as_f64().unwrap_or(4.);
        let controls = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .w(px(field))
            .child(self.basic_select("editor.insertSpaces", spaces.into(), (field - 74.).max(0.), window, cx))
            .child(self.basic_select("editor.tabSize", size.to_string(), 66., window, cx))
            .into_any_element();
        form = form.child(self.basic_row("editor.insertSpaces", local("Indentation", "Отступы"), controls, window, cx));
        if editor.basic_value(theme) == "JDE Evergreen" {
            let label = local("Falling Snow", "Падающий снег");
            let control = self.basic_switch(SNOW, label, cx);
            form = form.child(self.basic_row(SNOW, label, control, window, cx));
        }
        form = form.child(self.preview_heading(local("Saving", "Сохранение").into()).mt(px(18.)).mb(px(6.)));
        if let Some(id) = item("files.autoSave") {
            let delay = editor.basic_value("files.autoSave") == "afterDelay" && item("files.autoSaveDelay").is_some();
            let controls = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .w(px(field))
                .child(div().flex_1().min_w_0().child(self.enum_control_width(id, field, cx)))
                .when(delay, |r| {
                    let ms = editor.basic_value("files.autoSaveDelay").as_f64().unwrap_or(1000.) as u64;
                    r.child(self.basic_select("files.autoSaveDelay", delay_label(ms), 80., window, cx))
                })
                .into_any_element();
            form = form.child(self.basic_row("files.autoSave", local("Auto Save", "Автосохранение"), controls, window, cx));
        }
        let format = local("Format on Save", "Форматировать при сохранении");
        let control = self.basic_switch("editor.formatOnSave", format, cx);
        form.child(self.basic_row("editor.formatOnSave", format, control, window, cx))
    }
}

// Editor background, keyword, function, type and string colors from the
// packaged palettes. No reading or parsing theme JSON in the render pass.
const SWATCHES: [[u32; 5]; 5] = [
    [0x2B3242, 0xC8B3FF, 0x91C7FF, 0xF7C375, 0x91DCBE],
    [0x090F10, 0xB998FF, 0x80BEFF, 0xF0BB69, 0x75D8B9],
    [0xE2F2EB, 0x72519C, 0x285B99, 0x834E0F, 0x196142],
    [0xE6EDF9, 0x5241AF, 0x155D97, 0x864D10, 0x1D6249],
    [0x18271F, 0xE2B1F8, 0x91D1FF, 0xF5CE7D, 0x9AE4B6],
];

impl Workbench {
    pub(in crate::workbench) fn preview_swatch_colors(&self) -> [[u32; 5]; 5] {
        SWATCHES
    }

    fn basic_swatches(&self, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let key = editor.preview.theme_key;
        let Some(index) = editor.model.index_of(key) else { return div() };
        let disabled = editor.inspections[index].has_policy_value || editor.searching.is_some();
        let accent = self.foreground_or("textLink.foreground");
        let active = self.enum_value(index);
        let choices = JDE_THEMES.iter().zip(self.preview_swatch_colors()).enumerate().map(|(i, (&(id, _), palette))| {
            let selected = active == id;
            let name = jde_theme_label(id);
            let [bg, keyword, function, ty, string] = palette.map(gpui::rgb);
            let line = |fraction, color| div().h(px(4.)).rounded_full().w(gpui::relative(fraction)).bg(color);
            div()
                .id(("jde-swatch", i))
                .debug_selector(|| format!("jde-swatch-{id}"))
                .role(Role::Button)
                .aria_label(name)
                .aria_selected(selected)
                .aria_disabled(disabled)
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(5.))
                .h(px(62.))
                .px(px(11.))
                .rounded(px(10.))
                .border_2()
                .border_color(if selected { accent } else { self.color("settings.dropdownBorder") })
                .bg(bg)
                .child(line(0.61, function))
                .child(div().w_full().flex().gap(px(4.)).child(line(0.32, keyword)).child(line(0.43, ty)))
                .child(line(0.45, string))
                .child(line(0.70, function))
                .when(selected, |tile| {
                    tile.child(div().absolute().top(px(4.)).right(px(4.)).size(px(15.)).rounded_full().bg(self.color("button.background")).child(self.icon(
                        "check",
                        15.,
                        11.,
                        self.color("button.foreground"),
                    )))
                })
                .child(self.hover_target(SharedString::from(format!("jde-swatch-hint-{i}")), HoverContent::Text(name.to_string()), HoverOptions::mouse()))
                .when(!disabled, |tile| {
                    tile.tab_index(0)
                        .cursor_pointer()
                        .hover(|tile| tile.border_color(accent))
                        .focus(|tile| tile.border_color(self.color("focusBorder")))
                        .on_click(cx.listener(move |w, _, _, cx| w.basic_write(key, json!(id), cx)))
                        .on_key_down(cx.listener(move |w, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                w.basic_write(key, json!(id), cx);
                            }
                        }))
                })
        });
        div().flex().w_full().flex_none().gap(px(9.)).children(choices)
    }

    fn basic_live_sample(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let editor = &self.settings_editor;
        let value = |key| editor.model.index_of(key).map(|id| &editor.inspections[id].effective_value).unwrap_or(&Value::Null);
        let section = editor.preview.basic_section;
        if section == BasicSection::Window && editor.basic_key_visible(UI_FAMILY) && editor.model.index_of(UI_FAMILY).is_some() {
            return self.interface_font_sample(width, height);
        }
        let terminal = section == BasicSection::Terminal;
        let terminal_family = first_family(value("terminal.integrated.fontFamily"));
        let family = if terminal && !terminal_family.is_empty() { terminal_family } else { first_family(value("editor.fontFamily")) };
        let size_key = if terminal { "terminal.integrated.fontSize" } else { "editor.fontSize" };
        let size = value(size_key).as_f64().unwrap_or(14.).clamp(6., 100.) as f32;
        let spacing = value("editor.lineHeight").as_f64().unwrap_or(0.) as f32;
        let leading = if terminal {
            size * 1.35 * value("terminal.integrated.lineHeight").as_f64().unwrap_or(1.).max(1.) as f32
        } else if spacing <= 0. {
            size * 1.5
        } else if spacing < 8. {
            spacing * size
        } else {
            spacing
        };
        let indent = value("editor.tabSize").as_f64().unwrap_or(4.).clamp(1., 100.) as usize;
        let muted = self.foreground_or("descriptionForeground");
        let ordinary = self.color("editor.foreground");
        let keyword = self.foreground_or("terminal.ansiMagenta");
        let name = self.foreground_or("terminal.ansiBlue");
        let ty = self.foreground_or("terminal.ansiYellow");
        let number = self.foreground_or("terminal.ansiRed");
        type Line<'a> = (usize, &'a [(&'static str, Rgba)]);
        let code: &[Line<'_>] = &[
            (0, &[("fn ", keyword), ("next_burn", name), ("(fuel: ", ordinary), ("u32", ty), (") -> ", ordinary), ("bool", ty), (" {", ordinary)]),
            (1, &[("let ", keyword), ("reserve = ", ordinary), ("42", number), (";", ordinary)]),
            (1, &[("fuel > reserve", ordinary)]),
            (0, &[("}", ordinary)]),
            (0, &[]),
            (0, &[("fn ", keyword), ("main", name), ("() {", ordinary)]),
            (1, &[("let ", keyword), ("fuel = ", ordinary), ("120", number), (";", ordinary)]),
            (1, &[("if ", keyword), ("next_burn", name), ("(fuel) {", ordinary)]),
            (2, &[("launch", name), ("();", ordinary)]),
            (1, &[("}", ordinary)]),
            (0, &[("}", ordinary)]),
        ];
        let green = self.foreground_or("terminal.ansiGreen");
        let shell: &[Line<'_>] = &[
            (0, &[("orbit ", green), ("main ", keyword), ("› cargo check", ordinary)]),
            (0, &[("    Checking ", green), ("orbit v0.1.0", ordinary)]),
            (0, &[("    Finished ", green), ("dev", name)]),
            (0, &[]),
            (0, &[("orbit ", green), ("main ", keyword), ("› ", ordinary)]),
        ];
        let lines = if terminal { shell } else { code };
        let line_numbers = value("editor.lineNumbers").as_str().unwrap_or("on");
        let rows = lines.iter().enumerate().map(|(i, (depth, parts))| {
            let text = div()
                .flex()
                .flex_none()
                .when(!terminal && i == 2, |line| line.bg(self.color("editor.selectionBackground")).border_r_1().border_color(self.color("editorCursor.foreground")))
                .children(parts.iter().map(|&(s, color)| div().flex_none().text_color(color).child(SharedString::new_static(s))))
                .when(terminal && i + 1 == shell.len(), |line| {
                    let cursor = match value("terminal.integrated.cursorStyle").as_str() {
                        Some("line") => "▏",
                        Some("underline") => "_",
                        _ => "█",
                    };
                    line.child(div().text_color(ordinary).child(cursor))
                });
            div()
                .flex()
                .flex_none()
                .min_h(px(leading.clamp(6., 180.)))
                .items_center()
                .when(!terminal && line_numbers != "off", |row| {
                    let number = match line_numbers {
                        "interval" if i != 2 && (i + 1) % 10 != 0 => String::new(),
                        "relative" if i != 2 => i.abs_diff(2).to_string(),
                        _ => (i + 1).to_string(),
                    };
                    row.child(div().w(px(size * 2.7)).flex_none().text_color(muted).child(number))
                })
                .when(*depth > 0, |row| row.child(div().flex_none().child(" ".repeat(depth * indent))))
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(16.))
            .rounded(px(19.))
            .p(px(24.))
            .w(px(width))
            .h(px(height))
            .bg(self.color("sideBar.background"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .font_family("JDE Halo Mono")
                    .child(self.icon(if terminal { "terminal" } else { "file-code" }, 17., 16., ty))
                    .child(if terminal { local("Terminal", "Терминал") } else { "flight.rs" })
                    .when(section == BasicSection::Files, |row| {
                        let label = option_label("files.eol", value("files.eol").as_str().unwrap_or("auto")).unwrap_or("LF");
                        row.child(div().ml_auto().text_color(muted).child(label))
                    }),
            )
            .child(
                div()
                    .id("jde-basic-code")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_scroll()
                    .flex()
                    .flex_col()
                    .font_family(if family.is_empty() { "JDE Halo Mono".to_string() } else { family.to_string() })
                    .text_size(px(size))
                    .line_height(px(leading.clamp(6., 180.)))
                    .whitespace_nowrap()
                    .children(rows),
            )
            .when(section == BasicSection::General, |panel| panel.child(self.basic_swatches(cx)))
    }

    pub(super) fn preview_basics(&self, width: f32, height: f32, turn: crate::workbench::motion::Passage, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let pad = if width < 700. { 14. } else { 26. };
        let inner = (width - 2. * pad).clamp(0., 1110.);
        let scale = f32::from(window.adjusted_text_font("JDE Halo Sans", px(14.)).1).max(14.) / 14.;
        let stacked = inner < 400. * scale + 420.;
        let left = if stacked { inner } else { (inner * 0.44).max(400. * scale) };
        let right = if stacked { inner } else { inner - left - 28. };
        let version = version_caption();
        let sample_height = if stacked { 430. } else { (height - 144. - 30. * scale).clamp(388., 508.) };
        let body = div()
            .id("jde-settings-basic")
            .debug_selector(|| "jde-settings-basic".into())
            .track_focus(&editor.tree_focus)
            .flex()
            .w_full()
            .flex_col()
            .flex_none()
            .gap(px(15.))
            .child(self.basic_toolbar(inner, scale, window, cx))
            .child(self.basic_sections(inner / scale, cx))
            .child(
                div()
                    .id("jde-basic-controls")
                    .track_focus(&editor.control_focus)
                    .on_key_down(cx.listener(|w, event: &KeyDownEvent, window, cx| w.setting_control_key(event, window, cx)))
                    .flex()
                    .w_full()
                    .gap(px(28.))
                    .when(stacked, |d| d.flex_col())
                    .child(turn.reveal(self.basic_form(left, scale, window, cx), 0))
                    .child(turn.reveal(self.basic_live_sample(right, sample_height, cx), 1)),
            );
        let viewport = div()
            .id("jde-basic-viewport")
            .debug_selector(|| "jde-basic-viewport".into())
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .child(div().w(px(inner)).mx_auto().pt(px(18.)).pb(px(10.)).child(body));
        // Keep the installed version visible even when the preview stacks below the controls.
        let footer = div()
            .id("jde-basic-version")
            .debug_selector(|| "jde-basic-version".into())
            .role(Role::Label)
            .aria_label(version.clone())
            .flex_none()
            .w(px(inner))
            .mx_auto()
            .text_right()
            .pt(px(4.))
            .pb(px(9.))
            .text_size(px(12.))
            .text_color(self.foreground_or("descriptionForeground"))
            .child(version);
        div()
            .flex()
            .flex_col()
            .w(px(width))
            .h(px(height))
            .bg(self.color("editor.background"))
            .text_color(self.color("foreground"))
            .text_size(px(14.))
            .line_height(gpui::relative(1.43))
            .child(viewport)
            .child(footer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_caption_uses_running_product_and_localizes_the_build() {
        let version = crate::product::display_version();
        let build = crate::product::get("release").as_u64().unwrap();
        assert_eq!(version_caption(), format!("JDE {version} · Build {build}"));
        let _ru = crate::nls::test_pack::russian();
        assert_eq!(version_caption(), format!("JDE {version} · Сборка {build}"));
    }

    #[test]
    fn basic_fields_reflow_before_localized_compound_controls_collapse() {
        for scale in [1., 18. / 14.] {
            for width in [245., 330., 380., 400., 440., 510., 565., 730.] {
                let field = basic_field_width(width, scale);
                assert!(field <= width && field > 74.);
                // A compound selector needs its action, arrow and secondary field.
                assert!(field == width || field >= 250. * scale && width - field >= 150. * scale);
            }
        }
        assert_eq!(basic_field_width(440., 18. / 14.), 440.);
        assert_eq!(basic_field_width(480., 1.), 260.);
    }

    #[gpui::test]
    fn advanced_boolean_uses_a_stable_full_width_switch_after_click(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update_in(cx, |w, window, cx| {
            w.part_grid.motion.seek_ms(Some(250));
            w.open_advanced_settings(window, cx);
            w.set_settings_search("@id:editor.formatOnSave".into(), window, cx);
            w.flush_settings_search(cx);
        });
        cx.run_until_parked();
        let name = "setting-checkbox-editor.formatOnSave";
        let switch = cx.debug_bounds(name).expect("boolean in inspector");
        assert!(switch.size.width > px(100.) && switch.size.height >= px(39.));
        let before = w.read_with(cx, |w, _| w.setting("editor.formatOnSave"));
        cx.simulate_click(switch.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds(name), Some(switch));
        w.read_with(cx, |w, _| assert_ne!(before, w.setting("editor.formatOnSave")));
    }

    fn register_design(w: &mut Workbench, cx: &mut Context<Workbench>) {
        let manifest: Value = serde_json::from_str(include_str!("../../../../../../../port/preview/package.json")).unwrap();
        let registry = config::registry::Registry::with_extensions(&[("jde.jde-design", &manifest)]);
        w.settings.lock().unwrap().set_registry(registry);
        w.settings_editor_configuration_changed(cx);
    }

    #[gpui::test]
    fn interface_fonts_are_scoped_to_the_window_and_reset_together(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update_in(cx, |w, window, cx| {
            register_design(w, cx);
            w.select_basic_section(BasicSection::Window, window, cx);
        });
        cx.run_until_parked();
        let font = cx.debug_bounds("jde-select-jde.ui.fontFamily").expect("interface font selector");
        let old = w.read_with(cx, |w, _| (w.setting("editor.fontFamily"), w.setting("editor.fontSize"), w.setting("terminal.integrated.fontFamily")));
        cx.simulate_click(font.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-ui-font-dropdown").is_some());
        cx.simulate_keystrokes("home down enter");
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert_eq!(w.setting(UI_FAMILY), ".SystemUIFont");
            assert_eq!(w.setting(UI_SIZE).as_f64(), Some(14.));
            assert!(w.settings_editor.dropdown.is_none());
        });
        let plus = cx.debug_bounds("jde-step-add").expect("increase UI font size");
        cx.simulate_click(plus.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        w.update_in(cx, |w, window, cx| {
            assert_eq!(w.setting(UI_SIZE).as_f64(), Some(15.));
            let size = w.settings_editor.model.index_of(UI_SIZE).unwrap();
            for _ in 0..5 {
                w.preview_step_value(size, 1., cx);
            }
            assert_eq!(w.setting(UI_SIZE).as_f64(), Some(18.));
            for _ in 0..8 {
                w.preview_step_value(size, -1., cx);
            }
            assert_eq!(w.setting(UI_SIZE).as_f64(), Some(12.));
            w.focus_setting_control(window, cx);
            w.edit_settings_value(|input| *input = InputBox::new("17".into()), window, cx);
        });
        cx.run_until_parked();
        let reset = cx.debug_bounds("jde-ui-font-reset").expect("reset interface font and size");
        cx.simulate_click(reset.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert_eq!(w.setting(UI_FAMILY), "");
            assert_eq!(w.setting(UI_SIZE).as_f64(), Some(14.));
            assert!(w.settings_editor.writing.is_none());
            assert_eq!(old, (w.setting("editor.fontFamily"), w.setting("editor.fontSize"), w.setting("terminal.integrated.fontFamily")));
        });
    }

    #[gpui::test]
    fn primary_sections_match_the_registry_and_keep_edits_scoped_to_the_active_tab(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update(cx, register_design);
        cx.run_until_parked();
        for section in [BasicSection::Editor, BasicSection::Files, BasicSection::Window, BasicSection::Terminal] {
            let selector = format!("jde-basic-section-{}", section.tab().0);
            let tab = cx.all_debug_bounds().into_iter().find(|(id, _)| id == &selector).expect("section visible").1;
            cx.simulate_click(tab.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            w.read_with(cx, |w, _| {
                let editor = &w.settings_editor;
                assert!(editor.show_basics());
                assert_eq!(editor.preview.basic_section, section);
                assert_eq!(editor.rows.len(), section.fields().len());
                for (row, &(key, _, _)) in editor.rows.iter().zip(section.fields()) {
                    let Row::Setting(id, _) = row else { panic!("expected a setting") };
                    let setting = &editor.model.settings[*id];
                    assert_eq!(setting.key, key);
                    assert!(matches!(value_type(setting), ValueType::Boolean | ValueType::Enum | ValueType::Number | ValueType::Integer | ValueType::String));
                    for option in setting.enum_values.iter().flatten() {
                        assert!(option_label(key, option.as_str().unwrap()).is_some(), "{key}: {option}");
                    }
                }
            });
        }
        let toggle = cx.debug_bounds("setting-checkbox-terminal.integrated.copyOnSelection").expect("terminal switch");
        cx.simulate_click(toggle.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        w.update_in(cx, |w, window, cx| {
            assert_eq!(w.setting("terminal.integrated.copyOnSelection"), true);
            w.open_advanced_settings(window, cx);
            w.close_advanced_settings(window, cx);
            assert_eq!(w.settings_editor.preview.basic_section, BasicSection::Terminal);
            w.select_basic_section(BasicSection::Files, window, cx);
            w.basic_write("terminal.integrated.copyOnSelection", json!(false), cx);
            assert_eq!(w.setting("terminal.integrated.copyOnSelection"), true, "stale menu from another tab");
            w.basic_write("files.trimTrailingWhitespace", json!(true), cx);
            assert_eq!(w.setting("files.trimTrailingWhitespace"), true);
        });
    }

    #[gpui::test]
    fn basic_section_change_commits_pending_text_and_search_returns_to_the_same_section(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update_in(cx, |w, window, cx| {
            w.focus_setting_control(window, cx);
            w.edit_settings_value(|input| *input = InputBox::new("18".into()), window, cx);
            w.select_basic_section(BasicSection::Editor, window, cx);
            assert_eq!(w.setting("editor.fontSize").as_f64(), Some(18.));
            w.set_settings_search("@id:terminal.integrated.fontSize".into(), window, cx);
            w.flush_settings_search(cx);
            assert!(!w.settings_editor.show_basics());
            assert_eq!(w.settings_editor.rows.len(), 1);
            w.set_settings_search(String::new(), window, cx);
            w.flush_settings_search(cx);
            assert!(w.settings_editor.show_basics());
            assert_eq!(w.settings_editor.preview.basic_section, BasicSection::Editor);
            assert_eq!(w.settings_editor.basic_keys().first(), Some(&"editor.lineNumbers"));
        });
    }

    #[gpui::test]
    fn basic_swatches_write_each_theme_and_keep_the_dialog_open(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        for (id, _) in JDE_THEMES {
            let selector = format!("jde-swatch-{id}");
            let (_, tile) = cx.all_debug_bounds().into_iter().find(|(name, _)| *name == selector).expect("theme swatch");
            cx.simulate_click(tile.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            w.read_with(cx, |w, _| {
                assert!(w.settings_editor.open && w.settings_editor.show_basics());
                assert_eq!(w.setting("workbench.colorTheme"), id);
                assert_eq!(w.settings_editor.basic_keys().contains(&SNOW), id == "JDE Evergreen");
            });
        }
    }

    #[gpui::test]
    fn basic_font_menu_selects_a_preset_and_returns_to_the_form(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        let font = cx.debug_bounds("jde-select-editor.fontFamily").expect("font selector");
        cx.simulate_click(font.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.simulate_keystrokes("home down enter");
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert!(w.settings_editor.open && w.settings_editor.show_basics());
            assert_eq!(w.setting("editor.fontFamily"), "Menlo, Monaco, monospace");
        });
    }

    #[gpui::test]
    fn basic_settings_keep_autosave_delay_and_formatting_independent(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update(cx, |w, cx| {
            assert!(w.settings_editor.show_basics());
            assert!(w.settings_editor.rows.len() <= 10);
            assert!(!w.settings_editor.basic_keys().contains(&"files.autoSaveDelay"));
            w.basic_write("files.autoSave", json!("afterDelay"), cx);
            assert!(w.settings_editor.basic_keys().contains(&"files.autoSaveDelay"));
            w.basic_write("files.autoSaveDelay", json!(1500), cx);
            w.basic_write("editor.formatOnSave", json!(true), cx);
            w.basic_write("files.autoSave", json!("off"), cx);
            assert!(!w.settings_editor.basic_keys().contains(&"files.autoSaveDelay"));
            assert_eq!(w.setting("files.autoSaveDelay"), 1500);
            assert_eq!(w.setting("editor.formatOnSave"), true);
        });
    }

    #[gpui::test]
    fn basic_controls_write_the_setting_clicked_and_keep_the_pending_font_edit(cx: &mut gpui::TestAppContext) {
        let (w, cx) = super::super::super::tests::settings_editor_window(cx);
        w.update_in(cx, |w, window, cx| {
            w.focus_setting_control(window, cx);
            w.edit_settings_value(|input| *input = InputBox::new("19".into()), window, cx);
            w.basic_write("editor.insertSpaces", json!(false), cx);
            w.basic_write("editor.tabSize", json!(2), cx);
            assert_eq!(w.setting("editor.fontSize").as_f64(), Some(19.));
            assert_eq!(w.setting("editor.tabSize"), 2);
            assert_eq!(w.setting("editor.insertSpaces"), false);
            let wrap = w.settings_editor.model.index_of("editor.wordWrap").unwrap();
            w.toggle_basic_wrap(wrap, cx);
            assert_eq!(w.setting("editor.wordWrap"), "on");
        });
    }
}
