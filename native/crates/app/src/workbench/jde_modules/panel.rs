//! An offline editor owned by one running module. Use the normal webview element and
//! pre/index.html message port, but give each invocation a fresh identity and policy.
use super::{Workbench, tr};
use crate::{
    debug::generate_uuid,
    editor::TextDocument,
    webview::{MODULE_MESSAGE_LIMIT, MODULE_PANEL_PREFIX, is_module_panel},
    workbench::webview_panels::{WEBVIEW_PANEL_SCHEME, WebviewPanel},
};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::path::PathBuf;

const VIEW_TYPE: &str = "jde.moduleEditor";
const CSP: &str = "<!--CSP-->";
const SCRIPT_NONCE: &str = r#"nonce="JDE_NONCE""#;
// Match the runtime's bounded input pipe while WebKit is loading or unavailable.
const MAX_PENDING: usize = 16;

/// Require the template to start with a literal head and policy marker. A marker
/// anywhere else could be inert text or come after page-controlled resources.
pub(super) fn offline_html(template: &str) -> Result<String, String> {
    let invalid = || {
        tr(
            "Invalid module editor template.",
            "Неверный шаблон редактора модуля.",
        )
        .to_owned()
    };
    let (prefix, body) = template.split_once(CSP).ok_or_else(invalid)?;
    let prefix = prefix.trim();
    let root = prefix
        .strip_prefix("<!DOCTYPE html>")
        .or_else(|| prefix.strip_prefix("<!doctype html>"))
        .unwrap_or(prefix)
        .trim_start();
    let root = root.strip_suffix("<head>").ok_or_else(invalid)?.trim_end();
    if !matches!(
        root,
        "<html>" | r#"<html lang="en">"# | r#"<html lang="ru">"#
    ) || body.contains(CSP)
        || !body.contains(SCRIPT_NONCE)
    {
        return Err(invalid());
    }
    let nonce = generate_uuid().replace('-', "");
    let policy = include_str!("panel_csp.html").replace("JDE_NONCE", &nonce);
    let content = body.replace(SCRIPT_NONCE, &format!(r#"nonce="{nonce}""#));
    Ok(format!("{prefix}{policy}{content}"))
}

pub(super) fn decode_message(data: &Value) -> Option<Value> {
    // The extension bridge transports ArrayBuffers out of band. Modules speak JSON only.
    if !data["buffers"].as_array()?.is_empty() {
        return None;
    }
    let text = data["message"].as_str()?;
    if text.len() > MODULE_MESSAGE_LIMIT {
        return None;
    }
    serde_json::from_str(text).ok().filter(Value::is_object)
}

impl Workbench {
    pub(super) fn open_module_panel(
        &mut self,
        title: &str,
        html: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if self.modules.view.is_some()
            || (self.modules.running.is_none()
                && self.webview_panels.panels.iter().any(|panel| {
                    is_module_panel(&panel.handle) && !self.modules.panorama.owns(&panel.handle)
                }))
        {
            return Err(tr(
                "A module editor is already open.",
                "Редактор модуля уже открыт.",
            )
            .into());
        }
        #[cfg(feature = "jde-preview")]
        let linked = self.module_link_template(html);
        #[cfg(feature = "jde-preview")]
        let html = linked.as_deref().unwrap_or(html);
        Ok(self.open_offline_panel(VIEW_TYPE, title, offline_html(html)?, window, cx))
    }

    pub(super) fn open_offline_panel(
        &mut self,
        view_type: &str,
        title: &str,
        html: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        let handle = format!("{MODULE_PANEL_PREFIX}{}", generate_uuid());
        // The tab URI is public to extensions. Never derive it from the private handle.
        let path = PathBuf::from(format!("webview-panel/jde-{}", generate_uuid()));
        let document = TextDocument::from_text(
            WEBVIEW_PANEL_SCHEME,
            &path,
            "",
            "utf8".into(),
            None,
            &self.languages,
            &self.settings.lock().unwrap(),
        );
        let mut panel = WebviewPanel::new(
            handle.clone(),
            WEBVIEW_PANEL_SCHEME.into(),
            path,
            view_type,
            title.into(),
            &Value::Null,
            json!({"enableScripts":true,"enableForms":false,"enableCommandUris":false,"localResourceRoots":[]}),
            true,
            None,
        );
        panel.origin = generate_uuid();
        panel.html = html;
        self.webview_panels.panels.push(panel);
        self.leave_locked_group(WEBVIEW_PANEL_SCHEME, &document.path);
        self.editors.open(document, false);
        self.editors_changed(cx);
        self.focus_webview_panel(&handle, window, cx);
        handle
    }

    fn current_module_panel_handle(&self) -> Option<String> {
        if let Some(view) = &self.modules.view {
            return Some(view.handle.clone());
        }
        // Tests and the initial panel setup may not have attached a view yet.
        // An ambiguous collection is never a valid target.
        if self.modules.running.is_some() || !self.modules.sessions.is_empty() {
            return None;
        }
        let mut panels = self.webview_panels.panels.iter().filter(|panel| {
            is_module_panel(&panel.handle) && !self.modules.panorama.owns(&panel.handle)
        });
        let handle = panels.next()?.handle.clone();
        panels.next().is_none().then_some(handle)
    }

    pub(super) fn post_module_panel(&mut self, message: Value) -> Result<(), String> {
        let handle = self.current_module_panel_handle().ok_or_else(|| {
            tr("The module editor is closed.", "Редактор модуля закрыт.").to_owned()
        })?;
        self.post_module_panel_to(&handle, message)
    }

    pub(super) fn post_module_panel_to(
        &mut self,
        handle: &str,
        message: Value,
    ) -> Result<(), String> {
        let closed = || tr("The module editor is closed.", "Редактор модуля закрыт.").to_owned();
        let panel = self
            .webview_panels
            .panels
            .iter_mut()
            .find(|panel| panel.handle == handle && is_module_panel(handle))
            .ok_or_else(closed)?;
        let queued = match &panel.webview {
            Some(webview) => webview.pending_count(),
            None => panel.first_load_messages.as_ref().ok_or_else(closed)?.len(),
        };
        if queued >= MAX_PENDING {
            return Err(tr("The module editor is busy.", "Редактор модуля занят.").into());
        }
        let text = message.to_string();
        if text.len() > MODULE_MESSAGE_LIMIT {
            return Err(tr(
                "The module message is too large.",
                "Сообщение модуля слишком большое.",
            )
            .into());
        }
        let payload = json!({"message":text, "buffers":[]});
        match (&mut panel.webview, &mut panel.first_load_messages) {
            (Some(webview), _) => webview.send("message", payload),
            (None, Some(pending)) => pending.push(payload),
            (None, None) => return Err(closed()),
        }
        Ok(())
    }

    pub(in crate::workbench) fn receive_module_panel_message(
        &mut self,
        handle: &str,
        data: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = decode_message(data) else {
            return;
        };
        #[cfg(feature = "jde-preview")]
        if matches!(
            message["action"].as_str(),
            Some("jde_links_ready" | "jde_link")
        ) {
            self.module_link_event(handle, message, window, cx);
            return;
        }
        if self.modules.panorama.owns(handle) {
            self.panorama_event(&message, window, cx);
        } else if let Some(cancel) = self.modules.panel_invocation(handle) {
            self.with_module_session(&cancel, |w| w.module_panel_event(message, window, cx));
        }
    }

    pub(in crate::workbench) fn module_panel_failed(
        &mut self,
        handle: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.module_panel_closed(handle, cx);
        self.close_module_panel_handle(handle, window, cx);
        self.notify_error(tr(
            "Could not load the module editor securely.",
            "Не удалось безопасно загрузить редактор модуля.",
        ));
        cx.notify();
    }

    pub(super) fn close_module_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.current_module_panel_handle() {
            self.close_module_panel_handle(&handle, window, cx);
        }
    }

    pub(super) fn close_module_panel_handle(
        &mut self,
        handle: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .webview_panels
            .panels
            .iter()
            .position(|panel| panel.handle == handle && is_module_panel(handle))
        else {
            return;
        };
        // Detach first. A shutdown initiated by the broker must not echo the user-close event.
        #[cfg(feature = "jde-preview")]
        self.module_link_closed(handle);
        let panel = self.webview_panels.panels.remove(index);
        let active = self
            .editors
            .active()
            .is_some_and(|editor| panel.shows(editor));
        for group in self.editors.group_ids_mru() {
            if !self
                .editors
                .group_tabs(group)
                .0
                .iter()
                .any(|editor| panel.shows(editor))
            {
                continue;
            }
            self.with_group(group, |w| {
                for index in (0..w.editors.editors.len()).rev() {
                    if panel.shows(&w.editors.editors[index]) {
                        w.editors.close(index);
                    }
                }
            });
            self.close_group_if_empty(group);
        }
        if active {
            self.focus_group(self.editors.id, window, cx);
        } else {
            self.editors_changed(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = r#"<!DOCTYPE html>
<html>
<head>
<!--CSP--><meta charset="UTF-8"></head><body><script nonce="JDE_NONCE">acquireVsCodeApi()</script></body></html>"#;

    #[test]
    fn module_panel_policy_precedes_content_and_uses_a_fresh_nonce() {
        let html = offline_html(TEMPLATE).unwrap();
        assert_ne!(html, offline_html(TEMPLATE).unwrap());
        let nonce = html
            .split_once("script-src 'nonce-")
            .unwrap()
            .1
            .split_once('\'')
            .unwrap()
            .0;
        assert!(html.contains(&format!(r#"<script nonce="{nonce}">"#)));
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("form-action 'none'"));
        assert!(html.contains("connect-src 'none'"));
        assert!(html.contains("img-src data: blob:;"));
        assert!(!html.contains("img-src https:"));
        assert!(!html.contains("JDE_NONCE"));
        assert!(offline_html(&TEMPLATE.replace(CSP, "")).is_err());
        assert!(offline_html(&TEMPLATE.replace(CSP, "<img src=x><!--CSP-->")).is_err());
        assert!(offline_html(&TEMPLATE.replace(CSP, "<!--CSP--><!--CSP-->")).is_err());
        assert!(offline_html(&TEMPLATE.replace(SCRIPT_NONCE, "")).is_err());
    }

    #[test]
    fn module_panel_accepts_only_bounded_json() {
        let payload = |message: &str| json!({"message":message, "buffers":[]});
        assert_eq!(
            decode_message(&payload(r#"{"type":"click"}"#)),
            Some(json!({"type":"click"}))
        );
        assert!(decode_message(&payload("{")).is_none());
        assert!(decode_message(&json!({"message":"1","buffers":["AAAA"]})).is_none());
        assert!(decode_message(&payload("null")).is_none());
        let max = json!({"a":"x".repeat(MODULE_MESSAGE_LIMIT - 8)}).to_string();
        assert!(decode_message(&payload(&max)).is_some());
        assert!(decode_message(&payload(&format!("{max} "))).is_none());
    }

    #[gpui::test]
    fn module_panel_is_a_private_session_and_ignores_stale_events(cx: &mut gpui::TestAppContext) {
        use crate::{commands::Outcome, host_sync::HostSync, webview::WebviewEvent};

        let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
        let theme = crate::theme::load_theme(
            &[
                exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true)
                    .unwrap(),
            ],
            "Dark Modern",
        )
        .unwrap();
        let (host, messages) = std::sync::mpsc::channel();
        let (workbench, cx) = cx.add_window_view(|_, cx| {
            Workbench::new(
                theme,
                root,
                None,
                crate::languages::Languages::new(&[]),
                crate::default_settings(),
                HostSync::new(host),
                cx,
            )
        });
        let (events, handle, origin) = workbench.update_in(cx, |w, window, cx| {
            assert!(
                w.open_module_panel("Invalid", "<script>1</script>", window, cx)
                    .is_err()
            );
            w.open_module_panel("Private Session", TEMPLATE, window, cx)
                .unwrap();
            assert!(
                w.open_module_panel("Duplicate", TEMPLATE, window, cx)
                    .is_err()
            );
            let panel = &w.webview_panels.panels[0];
            let handle = panel.handle.clone();
            let origin = panel.origin.clone();
            assert!(is_module_panel(&handle));
            assert!(!panel.path.to_string_lossy().contains(&handle));
            assert!(!w.host.is_document(w.editors.active().unwrap()));
            assert_eq!(panel.content_options["localResourceRoots"], json!([]));
            assert_eq!(panel.content_options["enableForms"], false);
            assert_eq!(panel.content_options["enableCommandUris"], false);
            assert!(panel.retain_context_when_hidden);
            drop(w.handle_webview_request("$registerSerializer", &[json!(VIEW_TYPE)], window, cx));
            assert!(
                w.serialized_webview_editor(w.editors.active().unwrap())
                    .is_none()
            );
            for (method, args) in [
                (
                    "$createWebviewPanel",
                    vec![
                        json!({}),
                        json!(handle),
                        json!("forged"),
                        json!({}),
                        json!({}),
                    ],
                ),
                ("$setHtml", vec![json!(handle), json!("replaced")]),
                (
                    "$setOptions",
                    vec![json!(handle), json!({"enableCommandUris":true})],
                ),
                ("$postMessage", vec![json!(handle), json!("{}")]),
                ("$disposeWebview", vec![json!(handle)]),
            ] {
                assert!(matches!(
                    w.handle_webview_request(method, &args, window, cx),
                    Outcome::Ready(Ok(Value::Bool(false)))
                ));
            }
            assert!(
                w.post_module_panel(json!({"tooLarge":"x".repeat(MODULE_MESSAGE_LIMIT)}))
                    .is_err()
            );
            w.post_module_panel(json!({"kind":"initial"})).unwrap();
            let panel = &w.webview_panels.panels[0];
            assert_eq!(
                panel.first_load_messages.as_ref().unwrap().as_slice(),
                &[json!({"message":r#"{"kind":"initial"}"#,"buffers":[]})]
            );
            for _ in 1..MAX_PENDING {
                w.post_module_panel(json!({})).unwrap();
            }
            assert!(w.post_module_panel(json!({})).is_err());
            (w.webview_events(window, cx), handle, origin)
        });
        let post = |id: &str, channel: &str, data: Value| {
            events
                .unbounded_send(WebviewEvent {
                    id: id.into(),
                    channel: channel.into(),
                    data,
                    read: None,
                })
                .unwrap()
        };
        post(&handle, "do-update-state", json!("private"));
        post(&handle, "onmessage", json!({"message":"{}","buffers":[]}));
        events
            .unbounded_send(WebviewEvent {
                id: handle.clone(),
                channel: "load-resource".into(),
                data: Value::Null,
                read: Some(crate::webview::ResourceRead {
                    resource: files::Resource::file("not-a-module-resource"),
                    respond: Box::new(|_| panic!("offline panel reached the file service")),
                }),
            })
            .unwrap();
        post(
            &handle,
            "did-context-menu",
            json!({"context":{"test":true}}),
        );
        cx.run_until_parked();
        let next = workbench.update_in(cx, |w, window, cx| {
            assert!(w.context_menu.is_none());
            assert!(w.webview_panels.panels[0].state.is_null());
            w.close_module_panel(window, cx);
            assert!(w.webview_panels.panels.is_empty());
            assert!(w.post_module_panel(json!({})).is_err());
            w.open_module_panel("New Session", TEMPLATE, window, cx)
                .unwrap();
            let panel = &w.webview_panels.panels[0];
            assert_ne!(panel.origin, origin);
            assert_ne!(panel.handle, handle);
            panel.handle.clone()
        });
        post(&handle, "fatal-error", Value::Null);
        cx.run_until_parked();
        workbench.update(cx, |w, cx| {
            assert_eq!(w.webview_panels.panels[0].handle, next);
            w.editors.close(w.editors.active_index().unwrap());
            w.editors_changed(cx);
            assert!(w.webview_panels.panels.is_empty());
            assert!(w.post_module_panel(json!({})).is_err());
        });
        for message in messages.try_iter() {
            assert!(!message.proxy.starts_with("ExtHostWebview"));
            let data = json!(message.args).to_string();
            assert!(
                !data.contains(&handle)
                    && !data.contains(&origin)
                    && !data.contains("Private Session")
            );
        }
    }
}
