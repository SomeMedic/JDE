//! Offline highlights for the installed Preview. A walkThrough document uses the
//! regular tab lifecycle, editor group layout and scroll service without a webview.
use std::path::Path;

use gpui::{
    ClickEvent, Context, Div, FontWeight, KeyDownEvent, ObjectFit, Role, StyledImage, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px,
    relative, rgb,
};
use serde_json::json;

use super::{TextDocument, Workbench};
use crate::theme::{JDE_THEMES, jde_theme_label};
use crate::workbench::{
    art,
    themes::SettingTarget,
    welcome_page::{WALKTHROUGH_SCHEME, celestial},
};

pub(in crate::workbench) const PREVIEW_PATH: &str = "jde_preview_updates";

fn local(english: &'static str, russian: &'static str) -> &'static str {
    if crate::nls::is_russian() { russian } else { english }
}

pub(in crate::workbench) fn preview_title() -> &'static str {
    local("What's New", "Что нового")
}

const SETTINGS: &str = "workbench.action.openSettings";
const SHOW_AFTER_UPDATE: &str = "update.showReleaseNotes";

impl Workbench {
    pub(super) fn open_preview_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = Path::new(PREVIEW_PATH);
        self.close_modal_editor(window, cx);
        self.leave_locked_group(WALKTHROUGH_SCHEME, path);
        if let Some(index) = self.editors.editors.iter().position(|editor| editor.document().is(WALKTHROUGH_SCHEME, path)) {
            self.editors.activate(index);
        } else {
            let document = TextDocument::from_text(
                WALKTHROUGH_SCHEME,
                path,
                "",
                "utf8".into(),
                None,
                &self.languages,
                &self.settings.lock().unwrap(),
            );
            self.editors.open(document, false);
        }
        self.editors_changed(cx);
        window.focus(&self.editor_focus, cx);
        cx.notify();
    }

    fn preview_updates_hero(&self, compact: bool) -> Div {
        let bg = self.color("editor.background");
        let opaque = self.theme.kind.is_light();
        let accent = self.foreground_or("textLink.foreground");
        let height = if compact { 176. } else { 231. };
        let planet = |name: &'static str, right: f32, y: f32, width: f32, opacity: f32| {
            div()
                .absolute()
                .right(relative(right))
                .top(px(y))
                .w(relative(width))
                .h(px(height * width * 3.2))
                .opacity(opacity)
                .child(img(celestial(name)).size_full().object_fit(ObjectFit::Contain))
        };
        let cover = |angle: f32, first: gpui::Rgba, last: gpui::Rgba| {
            div()
                .absolute()
                .size_full()
                .bg(linear_gradient(angle, linear_color_stop(first, 0.), linear_color_stop(last, 1.)))
        };
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(if opaque { 0.13 } else { 0.46 })
                    .child(img(celestial("sky")).size_full().object_fit(ObjectFit::Cover)),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.18))
                    .w(relative(1.02))
                    .h(px(height * 1.7))
                    .top(px(-height * 0.20))
                    .opacity(0.65)
                    .child(img(celestial("orbit")).size_full().object_fit(ObjectFit::Fill)),
            )
            .child(cover(90., bg, bg.opacity(0.04)))
            .child(planet("moon", 0.41, height * 0.58, 0.052, 0.55))
            .child(planet("rings", 0.12, height * 0.08, 0.24, 1.))
            .child(planet("mint", 0.30, height * 0.12, 0.036, 0.94))
            .child(planet("gold", 0.08, height * 0.64, 0.034, 0.88))
            .child(div().absolute().bottom_0().left_0().w_full().h(px(height * 0.33)).bg(linear_gradient(
                180.,
                linear_color_stop(bg.opacity(0.), 0.),
                linear_color_stop(bg, 1.),
            )))
            .child(
                div()
                    .w(relative(0.88))
                    .max_w(px(985.))
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .items_center()
                            .text_color(accent)
                            .text_size(px(20.))
                            .line_height(px(36.))
                            .child(art::logo(35.))
                            .child(format!("{} {}", crate::product::name_short(), crate::product::display_version())),
                    )
                    .child(
                        div()
                            .mt(px(10.))
                            .text_size(px(if compact { 30. } else { 43. }))
                            .line_height(px(54.))
                            .child(preview_title()),
                    ),
            )
    }

    fn preview_updates_settings(&self) -> Div {
        let theme = jde_theme_label(&self.theme.settings_id).to_owned();
        let font = self
            .setting("editor.fontFamily")
            .as_str()
            .and_then(|value| value.split(',').next())
            .unwrap_or("JDE Halo Mono")
            .trim()
            .trim_matches(['\'', '"'])
            .to_owned();
        let size = self.setting("editor.fontSize").as_f64().unwrap_or(14.).to_string();
        let rows = [
            ("color-mode", local("Theme", "Тема"), theme),
            ("code", local("Font", "Шрифт"), font),
            ("settings", local("Size", "Размер"), size),
        ];
        div()
            .p(px(18.))
            .rounded(px(18.))
            .bg(self.color("sideBar.background"))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(rows.into_iter().map(|(icon, name, value)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.icon(icon, 16., 15., self.foreground_or("icon.foreground")))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .w(relative(0.57))
                            .flex()
                            .items_center()
                            .px(px(11.))
                            .py(px(6.))
                            .bg(self.color("editor.background"))
                            .rounded(px(8.))
                            .child(div().min_w_0().flex_1().truncate().child(value))
                            .child(self.icon("chevron-down", 12., 12., self.foreground_or("icon.foreground"))),
                    )
            }))
    }

    fn preview_updates_themes(&self, cx: &mut Context<Self>) -> Div {
        let accent = self.foreground_or("textLink.foreground");
        let tiles = JDE_THEMES.into_iter().zip(self.preview_swatch_colors()).map(|((id, _), colors)| {
            let selected = self.theme.settings_id == id;
            let [bg, keyword, function, _, string] = colors.map(rgb);
            let line = |width, color| div().w(relative(width)).h(px(4.)).rounded_full().bg(color);
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(jde_theme_label(id))
                .aria_selected(selected)
                .tab_index(0)
                .cursor_pointer()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                .h(px(77.))
                .gap(px(7.))
                .px(px(9.))
                .rounded(px(12.))
                .bg(bg)
                .border_2()
                .border_color(if selected { accent } else { self.color("settings.dropdownBorder") })
                .hover(|tile| tile.border_color(accent))
                .focus(|tile| tile.border_color(self.color("focusBorder")))
                .child(line(0.74, function))
                .child(line(0.48, keyword).ml(px(4.)))
                .child(line(0.74, string).ml(px(4.)))
                .child(line(0.34, function.opacity(0.68)))
                .on_click(cx.listener(move |w, _: &ClickEvent, _, cx| w.set_color_theme(id, SettingTarget::Auto, cx)))
                .on_key_down(cx.listener(move |w, e: &KeyDownEvent, _, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        w.set_color_theme(id, SettingTarget::Auto, cx);
                    }
                }))
        });
        div().flex().gap(px(8.)).children(tiles)
    }

    pub(in crate::workbench) fn preview_updates_body(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let turn = self.service_passage("jde-updates-page", 0, window);
        let foreground = self.foreground_or("foreground");
        let muted = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("textLink.foreground");
        let compact = f32::from(window.viewport_size().width) < 1100.;
        let settings = local("Open Settings", "Открыть настройки");
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .cursor_pointer()
                .rounded(px(8.))
                .border_1()
                .border_color(gpui::transparent_black())
                .focus(|b| b.border_color(self.color("focusBorder")))
                .hover(|b| b.bg(self.color("toolbar.hoverBackground")))
        };
        let open = |w: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            drop(w.execute_command(SETTINGS, Vec::new(), window, cx));
        };
        let settings_button = |id: &'static str| {
            button(id, settings)
                .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| open(w, window, cx)))
                .on_key_down(cx.listener(move |w, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        open(w, window, cx);
                    }
                }))
        };
        let mut link = settings_button("updates-open-settings")
            .debug_selector(|| "updates-open-settings".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .text_color(accent)
            .child(self.icon("settings", 16., 16., accent))
            .child(settings);
        if let Some(binding) = self.keybindings.resolver.lookup_primary_keybinding(SETTINGS, &self.key_context(window)) {
            for label in binding.keybinding.iter().flat_map(|chord| chord.key_caps()) {
                link = link.child(
                    div()
                        .px(px(5.))
                        .rounded(px(5.))
                        .text_size(px(12.))
                        .text_color(foreground)
                        .bg(foreground.opacity(0.09))
                        .child(label),
                );
            }
        }
        let text = |title: &'static str, description: &'static str| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(13.))
                .min_w_0()
                .flex_grow(1.)
                .flex_basis(px(345.))
                .child(
                    div()
                        .text_size(px(22.))
                        .line_height(px(28.))
                        .font_family("JDE Halo Display")
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_color(muted).child(description))
        };
        let row = || {
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(if compact { 26. } else { 56. }))
                .items_center()
        };
        let image = || div().flex_grow(0.9).flex_basis(px(312.)).min_w_0();
        let show_label = crate::nls::tr("Show release notes after an update");
        let enabled = self.setting(SHOW_AFTER_UPDATE) == true;
        let toggle = move |w: &mut Self, cx: &mut Context<Self>| {
            w.update_setting(SHOW_AFTER_UPDATE, json!(!enabled));
            cx.notify();
        };
        let content = div()
            .id("updates-content")
            .debug_selector(|| "jde-preview-updates".into())
            .flex().flex_col().items_center()
            .text_size(px(14.)).line_height(px(22.)).text_color(foreground)
            .child(turn.reveal(self.preview_updates_hero(compact), 0))
            .child(div().w(relative(0.88)).max_w(px(985.)).map(|d| turn.reveal(d, 1)).py(px(38.)).gap(px(if compact { 34. } else { 58. })).flex_none().flex().flex_col().items_start()
                .child(row()
                    .child(text(local("Smoother Navigation", "Плавные переходы"),
                        local("Try switching between settings or guide steps. To skip transitions, set workbench.reduceMotion to “on” in Settings.", "Переключите раздел настроек или перейдите к следующему шагу урока. Чтобы отключить переходы, задайте для workbench.reduceMotion значение «on».")).child(link))
                    .child(image().child(settings_button("updates-settings-sample").child(self.preview_updates_settings()))))
                .child(row()
                    .child(text(local("Five JDE Themes", "Пять тем JDE"),
                        local("Select a swatch to change the theme. Evergreen also lets you turn on falling snow in Settings.", "Выберите образец, чтобы сменить тему. Для «Хвои» в настройках можно включить падающий снег.")))
                    .child(image().child(self.preview_updates_themes(cx))))
                .child(button("updates-after-update", show_label)
                    .flex().items_center().gap(px(9.)).text_color(muted)
                    .child(self.icon(if enabled { "pass-filled" } else { "circle-large" }, 16., 16., if enabled { accent } else { muted }))
                    .child(show_label)
                    .on_click(cx.listener(move |w, _: &ClickEvent, _, cx| toggle(w, cx)))
                    .on_key_down(cx.listener(move |w, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            toggle(w, cx);
                        }
                    }))));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(self.color("editor.background"))
            .child(self.dom_scrollable("jde-updates", None, content, cx).flex_1().track_focus(&self.editor_focus))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_tab_follows_the_ui_language() {
        assert_eq!(preview_title(), "What's New");
        let _language = crate::nls::test_pack::russian();
        assert_eq!(preview_title(), "Что нового");
    }

    #[gpui::test]
    fn preview_updates_are_offline_and_reuse_one_editor(cx: &mut gpui::TestAppContext) {
        let root = Path::new(env!("VSCODE_SRC")).to_owned();
        let theme = crate::theme::load_theme(
            &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
            "Dark Modern",
        )
        .unwrap();
        let (workbench, cx) = cx.add_window_view(|_, cx| {
            Workbench::new(
                theme,
                root,
                None,
                crate::languages::Languages::new(&[]),
                crate::default_settings(),
                crate::host_sync::HostSync::new(std::sync::mpsc::channel().0),
                cx,
            )
        });
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        workbench.update_in(cx, |w, window, cx| {
            for _ in 0..2 {
                drop(w.execute_command("update.showCurrentReleaseNotes", Vec::new(), window, cx));
            }
            let path = Path::new(PREVIEW_PATH);
            assert_eq!(
                w.editors.editors.iter().filter(|editor| editor.document().is(WALKTHROUGH_SCHEME, path)).count(),
                1
            );
            assert_eq!(w.walkthrough_editor_name(path), preview_title());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("updates-open-settings").is_some());
    }
}
