//! The interface font is a per-machine preference. Keep the system catalogue
//! out of the JSON schema and the editor/terminal font stacks.
use super::*;
use gpui::{ScrollStrategy, UniformListScrollHandle, uniform_list};

const HALO: &str = "JDE Halo Sans";
const SYSTEM: &str = ".SystemUIFont";

pub(super) fn preset_label(value: &str) -> Option<&'static str> {
    match value {
        "" => Some(HALO),
        SYSTEM => Some(local("System Font", "Системный шрифт")),
        _ => None,
    }
}

fn label(value: &str) -> &str {
    if let Some(preset) = preset_label(value) { preset } else { value }
}

fn families(mut installed: Vec<String>) -> Vec<String> {
    installed.retain(|name| !name.is_empty() && !name.starts_with(['.', '@']) && !name.eq_ignore_ascii_case(HALO) && !name.eq_ignore_ascii_case("codicon"));
    installed.sort_by_cached_key(|name| name.to_lowercase());
    installed.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    installed.splice(0..0, [String::new(), SYSTEM.to_owned()]);
    installed
}

#[derive(Default)]
pub(super) struct FontMenu {
    families: Vec<String>,
    scroll: UniformListScrollHandle,
    // Owned by the modal, so closing the editor cancels the completion.
    load: Option<Task<()>>,
}

impl SettingsEditor {
    pub(in crate::workbench::settings_editor_view) fn is_interface_font(&self, index: usize) -> bool {
        self.show_basics()
            && self.preview.basic_section == basics::BasicSection::Window
            && self.target == Target::UserLocal
            && self.model.settings[index].key == UI_FAMILY
    }

    fn highlight_interface_font(&mut self, current: &str) {
        let menu = &self.preview.ui_fonts;
        let active = menu.families.iter().position(|name| name.eq_ignore_ascii_case(current)).unwrap_or(0);
        self.dropdown = Some(active);
        menu.scroll.scroll_to_item_strict(active, ScrollStrategy::Center);
    }
}

impl Workbench {
    pub(super) fn load_interface_fonts(&mut self, cx: &mut Context<Self>) {
        let menu = &mut self.settings_editor.preview.ui_fonts;
        if menu.load.is_some() {
            return;
        }
        // Core Text and DirectWrite can enumerate thousands of descriptors.
        // Leave the two built-in choices usable while preparing the rest.
        menu.families = families(Vec::new());
        let system = cx.text_system().clone();
        let task = cx.background_executor().spawn(async move { families(system.all_font_names()) });
        menu.load = Some(cx.spawn(async move |this, cx| {
            let names = task.await;
            let _ = this.update(cx, |w, cx| {
                let editor = &mut w.settings_editor;
                editor.preview.ui_fonts.families = names;
                if let Some(index) = editor.focused_setting()
                    && editor.is_interface_font(index)
                    && editor.dropdown.is_some()
                {
                    let current = editor.inspections[index].value.as_str().unwrap_or_default().to_owned();
                    editor.highlight_interface_font(&current);
                    cx.notify();
                }
            });
        }));
    }

    pub(in crate::workbench::settings_editor_view) fn open_interface_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_interface_fonts(cx);
        let editor = &mut self.settings_editor;
        let Some(index) = editor.focused_setting() else { return };
        let current = editor.inspections[index].value.as_str().unwrap_or_default().to_owned();
        editor.highlight_interface_font(&current);
        window.focus(&editor.control_focus, cx);
        cx.notify();
    }

    fn choose_interface_font(&mut self, option: usize, window: &mut Window, cx: &mut Context<Self>) {
        let editor = &self.settings_editor;
        if editor.dropdown.is_none() || !editor.focused_setting().is_some_and(|id| editor.is_interface_font(id)) {
            return;
        }
        if let Some(name) = editor.preview.ui_fonts.families.get(option) {
            self.basic_write(UI_FAMILY, json!(name), cx);
            window.focus(&self.settings_editor.tree_focus, cx);
        }
    }

    pub(in crate::workbench::settings_editor_view) fn interface_font_key(
        &mut self,
        key: &str,
        option: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = &mut self.settings_editor;
        let menu = &editor.preview.ui_fonts;
        let count = menu.families.len();
        if option >= count {
            return self.dismiss_settings_dropdown(cx);
        }
        let next = match key {
            "enter" | "space" => {
                self.choose_interface_font(option, window, cx);
                return true;
            }
            "escape" | "tab" => {
                window.focus(&editor.tree_focus, cx);
                return self.dismiss_settings_dropdown(cx);
            }
            "home" => 0,
            "end" => count.saturating_sub(1),
            "up" => option.saturating_sub(1),
            "down" => option + 1,
            "pageup" => option.saturating_sub(8),
            "pagedown" => option + 8,
            // Cycle matching initials, just like a native select.
            key if key.chars().count() == 1 => {
                let prefix = key.to_lowercase();
                (option + 1..count).chain(0..=option).find(|&i| label(&menu.families[i]).to_lowercase().starts_with(&prefix)).unwrap_or(option)
            }
            _ => return false,
        }
        .min(count.saturating_sub(1));
        editor.dropdown = Some(next);
        menu.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        editor.dropdown_paint.redraw(cx);
        true
    }

    fn interface_font_option(&self, index: usize, option: usize, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let Some(family) = editor.preview.ui_fonts.families.get(option) else { return div().into_any_element() };
        let name = label(family).to_string();
        let current = editor.inspections[index].value.as_str().unwrap_or_default();
        let selected = family.eq_ignore_ascii_case(current) || (option == 0 && current.eq_ignore_ascii_case(HALO));
        let active = editor.dropdown == Some(option);
        self.settings_dropdown_option(div().id(("jde-interface-font", option)), active, selected, editor.preview.ui_fonts.families.len())
            .h(px(28.))
            .debug_selector(|| format!("jde-ui-font-option-{option}"))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(selected)
            .w_full()
            .child(div().min_w_0().truncate().child(name))
            .on_hover(cx.listener(move |w, hovered: &bool, _, cx| {
                let editor = &mut w.settings_editor;
                if *hovered && editor.focused_setting() == Some(index) && editor.dropdown.is_some_and(|old| old != option) {
                    editor.dropdown = Some(option);
                    editor.dropdown_paint.redraw(cx);
                }
            }))
            .on_click(cx.listener(move |w, _, window, cx| w.choose_interface_font(option, window, cx)))
            .into_any_element()
    }

    pub(super) fn interface_font_select(&self, index: usize, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let editor = &self.settings_editor;
        let current = label(editor.inspections[index].value.as_str().unwrap_or_default());
        let disabled = editor.inspections[index].has_policy_value || editor.searching.is_some();
        let open = editor.focused_setting() == Some(index) && editor.dropdown.is_some();
        let toggle = move |w: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if open {
                w.dismiss_settings_dropdown(cx);
                window.focus(&w.settings_editor.tree_focus, cx);
            } else {
                w.focus_setting_by_index(index, window, cx);
            }
        };
        let button = div()
            .id("jde-ui-font-select")
            .debug_selector(|| "jde-select-jde.ui.fontFamily".into())
            .role(Role::Button)
            .aria_label(format!("{} · {current}", local("Interface Font", "Шрифт интерфейса")))
            .aria_disabled(disabled)
            .w_full()
            .min_h(px(28.))
            .py(px(3.))
            .px(px(9.))
            .flex()
            .items_center()
            .justify_between()
            .bg(self.color("settings.dropdownBackground"))
            .text_color(self.color("settings.dropdownForeground"))
            .rounded(px(9.))
            .border_1()
            .border_color(self.color(if open { "focusBorder" } else { "settings.dropdownBorder" }))
            .child(div().min_w_0().truncate().child(current.to_owned()))
            .child(self.icon(if open { "chevron-up" } else { "chevron-down" }, 15., 14., self.foreground_or("icon.foreground")).flex_none())
            .when(disabled, |b| b.opacity(0.55))
            .when(!disabled, |b| {
                b.cursor_pointer()
                    .tab_index(0)
                    .focus(|b| b.border_color(self.color("focusBorder")))
                    .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                    .active(|b| b.border_color(self.color("focusBorder")))
                    .on_click(cx.listener(move |w, _, window, cx| toggle(w, window, cx)))
                    .on_key_down(cx.listener(move |w, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space" | "down") {
                            cx.stop_propagation();
                            toggle(w, window, cx);
                        }
                    }))
            });
        let field = div().relative().w(px(width)).max_w_full().child(button);
        if !open {
            return field.into_any_element();
        }
        editor.dropdown_paint.track(cx);
        let fonts = &editor.preview.ui_fonts;
        let list = uniform_list(
            "jde-ui-font-list",
            fonts.families.len(),
            cx.processor(move |w, range: std::ops::Range<usize>, _, cx| range.map(|i| w.interface_font_option(index, i, cx)).collect::<Vec<_>>()),
        )
        .track_scroll(&fonts.scroll)
        .w_full()
        .h(px(28. * fonts.families.len().min(9) as f32));
        let menu = div()
            .debug_selector(|| "jde-ui-font-dropdown".into())
            .w(px(width.max(248.)))
            .p(px(5.))
            .bg(self.color("settings.dropdownBackground"))
            .text_color(self.color("settings.dropdownForeground"))
            .occlude()
            .child(list);
        let menu = crate::workbench::floating::surface(menu, self, 14.);
        let popup = anchored().position_mode(gpui::AnchoredPositionMode::Local).offset(point(px(0.), px(4.))).child(menu);
        field.child(deferred(popup).with_priority(2)).into_any_element()
    }
}

impl Workbench {
    fn reset_interface_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = &mut self.settings_editor;
        if !editor.open || !editor.show_basics() || editor.preview.basic_section != basics::BasicSection::Window || editor.target != Target::UserLocal {
            return;
        }
        // Discard a pending size edit; it must not overwrite the reset one second later.
        editor.writing = None;
        editor.value = None;
        editor.dropdown = None;
        window.focus(&editor.tree_focus, cx);
        for key in [UI_FAMILY, UI_SIZE] {
            let editor = &self.settings_editor;
            if let Some(id) = editor.model.index_of(key)
                && editor.inspections[id].is_configured
                && !editor.inspections[id].has_policy_value
            {
                self.write_setting(id, None, true, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn interface_font_reset(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let editor = &self.settings_editor;
        let enabled = editor.searching.is_none()
            && [UI_FAMILY, UI_SIZE].iter().any(|key| {
                editor.model.index_of(key).is_some_and(|id| {
                    let inspection = &editor.inspections[id];
                    !inspection.has_policy_value && (inspection.is_configured || editor.value.as_ref().is_some_and(|(active, _)| *active == id))
                })
            });
        let color = self.foreground_or(if enabled { "textLink.foreground" } else { "descriptionForeground" });
        div()
            .id("jde-ui-font-reset")
            .debug_selector(|| "jde-ui-font-reset".into())
            .role(Role::Button)
            .aria_label(local("Reset Interface Font and Size", "Сбросить шрифт и размер интерфейса"))
            .aria_disabled(!enabled)
            .flex()
            .items_center()
            .flex_none()
            .gap(px(5.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(7.))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(px(13.))
            .text_color(color)
            .child(self.icon("discard", 15., 14., color))
            .child(local("Reset", "Сбросить"))
            .when(!enabled, |b| b.opacity(0.55))
            .when(enabled, |b| {
                b.cursor_pointer()
                    .tab_index(0)
                    .focus(|b| b.border_color(self.color("focusBorder")))
                    .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
                    .on_click(cx.listener(|w, _, window, cx| w.reset_interface_font(window, cx)))
                    .on_key_down(cx.listener(|w, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                            cx.stop_propagation();
                            w.reset_interface_font(window, cx);
                        }
                    }))
            })
    }

    pub(super) fn interface_font_sample(&self, width: f32, height: f32) -> Div {
        let editor = &self.settings_editor;
        let effective = |key| editor.model.index_of(key).map(|i| &editor.inspections[i].effective_value).unwrap_or(&Value::Null);
        let family = label(effective(UI_FAMILY).as_str().unwrap_or_default());
        let size = effective(UI_SIZE).as_f64().unwrap_or(14.).clamp(12., 18.);
        let muted = self.foreground_or("descriptionForeground");
        let text = self.foreground_or("foreground");
        let accent = self.foreground_or("textLink.foreground");
        let items = [
            ("new-file", local("New File", "Создать файл"), "⌘N"),
            ("folder-opened", local("Open Folder…", "Открыть папку…"), "⌘O"),
            ("save", local("Save", "Сохранить"), "⌘S"),
            ("save-as", local("Save As…", "Сохранить как…"), "⇧⌘S"),
        ];
        let rows = items.into_iter().enumerate().map(|(i, (icon, name, key))| {
            let color = if i == 1 { accent } else { text };
            div()
                .flex()
                .items_center()
                .w_full()
                .rounded(px(9.))
                .gap(px(10.))
                .px(px(12.))
                .min_h(px(39.))
                .text_color(color)
                .when(i == 1, |r| r.bg(self.color("toolbar.hoverBackground")))
                .child(self.icon(icon, 17., 16., color).flex_none())
                .child(div().min_w_0().flex_1().truncate().child(name))
                .when(cfg!(target_os = "macos"), |r| r.child(div().flex_none().text_color(muted).child(key)))
        });
        // Use the same inherited interface text styles as the surrounding window.
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(20.))
            .rounded(px(19.))
            .p(px(24.))
            .w(px(width))
            .h(px(height))
            .bg(self.color("sideBar.background"))
            .child(div().truncate().text_color(muted).child(local("Preview", "Предпросмотр")))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).line_height(px(28.)).child(format!("{family} · {size} px")))
                    .child(div().truncate().text_color(muted).child("Aa Bb Cc   Аа Бб Вв   0123456789")),
            )
            .child(div().w_full().flex().flex_col().rounded(px(13.)).p(px(8.)).bg(self.color("editorWidget.background")).children(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_font_catalog_uses_the_installed_names_once_after_the_two_presets() {
        let names = ["Zebra", ".Hidden", "@Vertical", HALO, "codicon", "Avenir", "avenir", SYSTEM];
        let choices = families(names.map(str::to_string).to_vec());
        assert_eq!(choices, ["", SYSTEM, "Avenir", "Zebra"]);
        assert_eq!(label(""), HALO);
        assert_eq!(label("Avenir"), "Avenir");
    }
}
