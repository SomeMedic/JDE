//! Studio owns the first-run window until the user skips or confirms the review.
//! The page is local, has no resource roots, and is never an editor or an extension panel.
use super::{Workbench, manager, panel, panorama::IDS, tr};
use crate::{
    debug::generate_uuid,
    notifications::{Notification, Severity},
    preview::Entrance,
    theme::JDE_THEMES,
    webview::{self, Webview, WebviewEvent},
    workbench::themes::SettingTarget,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::channel::oneshot;
use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px, rgb};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

// Match the order of the samples in ide.js. No package names, URLs or settings
// keys supplied by the page reach either installer.
const EXTENSIONS: [&str; 12] = [
    "ms-python.python",
    "rust-lang.rust-analyzer",
    "golang.go",
    "esbenp.prettier-vscode",
    "dbaeumer.vscode-eslint",
    "vue.volar",
    "swiftlang.swift-vscode",
    "fwcd.kotlin",
    "dart-code.dart-code",
    "redhat.vscode-yaml",
    "redhat.java",
    "llvm-vs-code-extensions.vscode-clangd",
];

pub(super) struct Session {
    id: String,
    view: Option<Webview>,
    ready: bool,
    active: Option<bool>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Message {
    Ready {},
    Failed {},
    Skip {},
    Apply {
        language: u8,
        theme: usize,
        zoom: u8,
        minimap: bool,
        extensions: Vec<usize>,
        modules: Vec<usize>,
    },
}

fn valid_selection(indices: &[usize], len: usize) -> bool {
    indices.len() <= len
        && indices
            .iter()
            .enumerate()
            .all(|(i, n)| *n < len && !indices[..i].contains(n))
}

fn parse(data: &Value) -> Option<Message> {
    if data["message"].as_str()?.len() > 1024 {
        return None;
    }
    let msg = serde_json::from_value(panel::decode_message(data)?).ok()?;
    if let Message::Apply {
        language,
        theme,
        zoom,
        extensions,
        modules,
        ..
    } = &msg
        && (*language > 1
            || *theme >= JDE_THEMES.len()
            || !(11..=20).contains(zoom)
            || !valid_selection(extensions, EXTENSIONS.len())
            || !valid_selection(modules, IDS.len()))
    {
        return None;
    }
    Some(msg)
}

fn template(root: &Path, initial: &Value) -> Result<String, String> {
    let mut style = String::new();
    let design = root.join("extensions/jde-design");
    for (family, path) in [
        ("Halo", "fonts/JDEHaloDisplay-SemiBold.ttf"),
        ("Italic", "fonts/JDEHaloSans-MediumItalic.ttf"),
        ("Sans", "fonts/JDEHaloSans-Medium.ttf"),
        ("Strong", "fonts/JDEHaloSans-SemiBold.ttf"),
        ("Regular", "fonts/JDEHaloSans-Regular.ttf"),
        ("Mono", "fonts/JDEHaloMono-Regular.ttf"),
        ("Pebble", "icons/JDE-Pebble.ttf"),
    ] {
        let bytes = std::fs::read(design.join(path)).map_err(|e| e.to_string())?;
        style.push_str(&format!(
            "@font-face{{font-family:{family};src:url(data:font/ttf;base64,"
        ));
        STANDARD.encode_string(bytes, &mut style);
        style.push_str(") format('truetype')}");
    }
    style.push_str(
        &include_str!("look.css").replace("@SKY", &STANDARD.encode(include_bytes!("stars.webp"))),
    );
    let script = format!(
        "\"use strict\";const initial={initial};const {{logo,glyph,aur,themes,items}}={};\n{}\n{}",
        include_str!("assets.json"),
        include_str!("ide.js"),
        include_str!("setup.js")
    );
    panel::offline_html(
        &include_str!("frame.html")
            .replace("/*STYLE*/", &style)
            .replace("/*SCRIPT*/", &script),
    )
}

impl Workbench {
    pub(crate) fn begin_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !webview::supported() || !self.on_station() || self.modules.onboarding.is_some() {
            return;
        }
        let id = format!("{}{}", webview::MODULE_PANEL_PREFIX, generate_uuid());
        let root = self.app_root.clone();
        let initial = json!({
            "language":u8::from(!crate::nls::is_russian()),
            "theme":JDE_THEMES.iter().position(|(id,_)|*id==self.theme.settings_id).unwrap_or_default(),
            "zoom":self.setting("editor.fontSize").as_f64().unwrap_or(14.).round().clamp(11.,20.) as u8,
            "minimap":self.setting("editor.minimap.enabled").as_bool().unwrap_or(false),
            "reduced":self.is_motion_reduced(),
        });
        self.modules.onboarding = Some(Session {
            id: id.clone(),
            view: None,
            ready: false,
            active: None,
        });
        cx.spawn_in(window, async move |workbench, cx| {
            let html = cx
                .background_executor()
                .spawn(async move { template(&root, &initial) })
                .await;
            let mounted = workbench.update_in(cx, |w, window, cx| {
                if !w.owns_onboarding(&id) || !w.on_station() {
                    return false;
                }
                let Ok(html) = html else {
                    w.onboarding_failed(window, cx);
                    return false;
                };
                let events = w.webview_events(window, cx);
                let pre = w
                    .app_root
                    .join("src/vs/workbench/contrib/webview/browser/pre");
                let mut view = Webview::new_element(
                    window,
                    cx,
                    &id,
                    &generate_uuid(),
                    "jde.onboarding",
                    pre,
                    vec![],
                    events,
                );
                if view.element().is_none() {
                    w.onboarding_failed(window, cx);
                    return false;
                }
                view.send("styles", w.webview_styles());
                view.send(
                    "content",
                    json!({
                        "contents": html, "title": "JDE",
                        "options": {
                            "allowMultipleAPIAcquire": false,
                            "allowScripts": true,
                            "allowForms": false,
                            "allowFullscreen": false,
                        },
                        "state": null, "cspSource": "'self' https://*.vscode-cdn.net",
                        "confirmBeforeClose": "keyboardOnly",
                    }),
                );
                if let Some(session) = &mut w.modules.onboarding {
                    session.view = Some(view);
                }
                cx.notify();
                true
            });
            if !matches!(mounted, Ok(true)) {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            let _ = workbench.update_in(cx, |w, window, cx| {
                if w.modules
                    .onboarding
                    .as_ref()
                    .is_some_and(|s| s.id == id && !s.ready)
                {
                    w.onboarding_failed(window, cx);
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn has_onboarding(&self) -> bool {
        self.modules.onboarding.is_some()
    }

    pub(in crate::workbench) fn owns_onboarding(&self, id: &str) -> bool {
        self.modules.onboarding.as_ref().is_some_and(|s| s.id == id)
    }

    pub(in crate::workbench) fn discard_onboarding(&mut self) {
        if let Some(view) = self.modules.onboarding.take().and_then(|s| s.view) {
            view.hide();
        }
    }

    fn onboarding_failed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.discard_onboarding();
        if self.on_station() {
            self.prepare_station(Entrance::Normal, window, cx);
            self.notify_warning(tr(
                "Setup could not open. You can still use Settings and Modules.",
                "Не удалось открыть настройку. Параметры редактора и модули доступны в JDE.",
            ));
        }
        cx.notify();
    }

    pub(in crate::workbench) fn onboarding_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let covered = self.webview_covered();
        let active = window.is_window_active() && window.is_visible() && !covered;
        let element = self.modules.onboarding.as_mut().and_then(|session| {
            let view = session.view.as_mut()?;
            view.set_accessibility_blocked(covered);
            if session.ready && session.active != Some(active) {
                session.active = Some(active);
                view.send(
                    "message",
                    json!({"message":json!({"active":active}).to_string(),"buffers":[]}),
                );
                if active {
                    cx.defer_in(window, |w, window, cx| {
                        if let Some(s) = &mut w.modules.onboarding
                            && s.active == Some(true)
                            && let Some(view) = &mut s.view
                        {
                            if let Some(focus) = view.focus_handle(cx) {
                                window.focus(&focus, cx);
                            }
                            view.focus();
                        }
                    });
                }
            }
            view.element()
        });
        div()
            .absolute()
            .size_full()
            .occlude()
            .bg(rgb(0x111729))
            .children(element.map(|e| {
                e.set_background(rgb(0x111729), cx);
                div().absolute().size_full().child(e)
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(82.))
                    .right_0()
                    .h(px(34.))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    }),
            )
            .into_any_element()
    }

    pub(in crate::workbench) fn onboarding_event(
        &mut self,
        event: WebviewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.read.is_some() || !self.owns_onboarding(&event.id) || !self.on_station() {
            return;
        }
        let Some(session) = &mut self.modules.onboarding else {
            return;
        };
        match event.channel.as_str() {
            "webview-ready" => {
                if let Some(view) = &mut session.view {
                    view.did_become_ready();
                }
                return;
            }
            "module-load-failed" | "fatal-error" | "no-csp-found" => {
                return self.onboarding_failed(window, cx);
            }
            "onmessage" => {}
            _ => return,
        }
        let Some(msg) = parse(&event.data) else {
            return;
        };
        match msg {
            Message::Ready {} => {
                session.ready = true;
                cx.notify();
                return;
            }
            Message::Failed {} => return self.onboarding_failed(window, cx),
            _ if !session.ready || session.active != Some(true) || self.webview_covered() => return,
            _ => {}
        }
        self.discard_onboarding();
        self.prepare_station(Entrance::Normal, window, cx);
        cx.notify();
        let Message::Apply {
            language,
            theme,
            zoom,
            minimap,
            extensions,
            modules,
        } = msg
        else {
            return;
        };
        if let Err(error) =
            self.apply_preview_locale(Some(if language == 0 { "ru" } else { "en" }), window, cx)
        {
            self.notify_error(error.to_string());
        }
        self.update_user_setting("editor.fontSize", json!(zoom));
        self.update_user_setting("editor.minimap.enabled", json!(minimap));
        self.update_user_setting("workbench.colorTheme", json!(JDE_THEMES[theme].0));
        self.set_color_theme(JDE_THEMES[theme].0, SettingTarget::Preview, cx);
        self.install_setup_tools(extensions, modules, window, cx);
    }

    fn install_setup_tools(
        &mut self,
        extensions: Vec<usize>,
        modules: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<_> = extensions
            .into_iter()
            .map(|i| EXTENSIONS[i])
            .filter(|id| {
                !self
                    .extensions
                    .iter()
                    .any(|e| e.id.eq_ignore_ascii_case(id))
            })
            .map(str::to_owned)
            .collect();
        let task = (!ids.is_empty()).then(|| self.install_gallery_extensions(ids, window, cx));
        if task.is_none() && modules.is_empty() {
            return;
        }
        let profile = self.modules.profile;
        cx.spawn_in(window, async move |w, cx| {
            let mut missed = Vec::new();
            if let Some(task) = task {
                for (id, _) in task.await {
                    if !missed.contains(&id) {
                        missed.push(id);
                    }
                }
            }
            // Only one package review at a time. Declining drops its sender;
            // this advances the queue without approving or opening anything.
            for index in modules {
                let id = IDS[index];
                let Ok(next) = w.update_in(cx, |w, window, cx| {
                    if w.modules.profile != profile || !w.on_station() {
                        return Err(());
                    }
                    if w.modules.installed.iter().any(|m| m.manifest.id == id) {
                        return Ok(None);
                    }
                    let (tx, rx) = oneshot::channel();
                    w.install_builtin_then(id, Some(tx), window, cx);
                    Ok(Some(rx))
                }) else {
                    return;
                };
                match next {
                    Ok(Some(rx)) => {
                        if rx.await.is_err() {
                            missed.push(manager::builtin_name(id).unwrap_or(id).to_string());
                        }
                    }
                    Ok(None) => {}
                    Err(()) => return,
                }
            }
            let _ = w.update(cx, |w, cx| {
                if w.modules.profile != profile {
                    return;
                }
                if missed.is_empty() {
                    w.notify(Notification::new(
                        Severity::Info,
                        tr("Setup complete.", "Настройка завершена.").to_owned(),
                    ));
                } else {
                    w.notify_warning(format!(
                        "{} {}",
                        tr("Skipped or not installed:", "Пропущены или не установлены:"),
                        missed.join(", ")
                    ));
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
