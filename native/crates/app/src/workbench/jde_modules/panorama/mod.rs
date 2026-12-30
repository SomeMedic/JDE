//! Panorama is a host-owned catalog, independent of running module processes.
//! Only a private panel handle can address it. The page receives presentation
//! data and fixed item indices, never paths, publisher keys or shell commands.
use super::{
    Workbench,
    manager::{self, BURAN, CASSINI, HORIZON, MISSION, NEXUS, ORBIT, PIONEER, RELAY, STRATA},
    panel::offline_html,
    tr,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::path::Path;

pub(super) const IDS: [&str; 9] = [
    ORBIT, RELAY, STRATA, NEXUS, PIONEER, BURAN, MISSION, HORIZON, CASSINI,
];

#[derive(Default)]
pub(super) struct Panorama {
    pub(super) handle: Option<String>,
    loading: bool,
    ready: bool,
    sent: Option<(u64, bool, bool)>,
}

impl Panorama {
    pub(super) fn owns(&self, handle: &str) -> bool {
        self.handle.as_deref() == Some(handle)
    }

    pub(super) fn invalidate(&mut self) {
        self.sent = None;
    }
}

// Only run on a background executor, and only after an explicit open. The
// approved illustrations are fixed, local WebP layers. No catalog fetch here.
fn template(root: &Path, language: &str) -> Result<String, String> {
    let mut html = format!(
        r#"<!DOCTYPE html><html lang="{language}"><head><!--CSP--><meta charset="utf-8"><style>"#
    );
    let design = root.join("extensions/jde-design");
    for (family, weight, path) in [
        ("Halo", 400, "fonts/JDEHaloSans-Regular.ttf"),
        ("Halo", 600, "fonts/JDEHaloSans-SemiBold.ttf"),
        ("Display", 600, "fonts/JDEHaloDisplay-SemiBold.ttf"),
        ("Mono", 400, "fonts/JDEHaloMono-Regular.ttf"),
        ("Pebble", 400, "icons/JDE-Pebble.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(design.join(path)) {
            html.push_str(&format!("@font-face{{font-family:{family};font-weight:{weight};src:url(data:font/ttf;base64,"));
            STANDARD.encode_string(bytes, &mut html);
            html.push_str(") format('truetype')}");
        }
    }
    html.push_str(include_str!("panorama.css"));
    html.push_str(r#"</style></head><body><main></main><div id="veil" hidden></div><script nonce="JDE_NONCE">"use strict";
const art = ["#);
    macro_rules! scene {
        ($key:literal, $radius:literal) => {{
            html.push_str("{icon:");
            let svg = include_str!(concat!(
                "../../../../../../../port/preview/icons/pebble/",
                $key,
                ".svg"
            ));
            html.push_str(&json!(svg.trim()).to_string());
            html.push_str(concat!(
                ",radius:",
                stringify!($radius),
                ",sky:'data:image/webp;base64,"
            ));
            STANDARD.encode_string(
                include_bytes!(concat!("art/", $key, "-sky.webp")),
                &mut html,
            );
            html.push_str("',planet:'data:image/webp;base64,");
            STANDARD.encode_string(
                include_bytes!(concat!("art/", $key, "-planet.webp")),
                &mut html,
            );
            html.push_str("'},\n");
        }};
    }
    scene!("orbit", 202);
    scene!("relay", 345);
    scene!("strata", 202);
    scene!("nexus", 202);
    scene!("pioneer", 202);
    scene!("buran", 345);
    scene!("mission", 202);
    scene!("horizon", 565);
    scene!("cassini", 241);
    html.push_str("];\nart[2].demo='data:image/webp;base64,");
    STANDARD.encode_string(include_bytes!("art/strata-demo.webp"), &mut html);
    html.push_str("';\nart[8].demo='data:image/webp;base64,");
    STANDARD.encode_string(include_bytes!("art/cassini-demo.webp"), &mut html);
    html.push_str("';\n");
    html.push_str(include_str!("catalog.js"));
    html.push_str(include_str!("sky.js"));
    html.push_str(include_str!("details.js"));
    html.push_str(include_str!("motion.js"));
    html.push_str(include_str!("page.js"));
    html.push_str("</script></body></html>");
    offline_html(&html)
}

impl Workbench {
    pub(super) fn panorama_active(&self) -> bool {
        let Some(handle) = &self.modules.panorama.handle else {
            return false;
        };
        self.editors.active().is_some_and(|editor| {
            self.webview_panels
                .panels
                .iter()
                .any(|p| p.handle == *handle && p.shows(editor))
        })
    }

    pub(super) fn open_panorama(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_hover(cx);
        if self.module_menu_open() {
            self.hide_context_menu(window, cx);
        }
        if let Some(handle) = self.modules.panorama.handle.clone() {
            self.reveal_webview_panel(&handle, &Value::Null, window, cx);
            return;
        }
        if self.modules.panorama.loading {
            return;
        }
        self.modules.panorama.loading = true;
        let profile = self.modules.profile;
        let root = self.app_root.clone();
        let language = tr("en", "ru");
        cx.spawn_in(window, async move |workbench, cx| {
            let page = cx
                .background_executor()
                .spawn(async move { template(&root, language) })
                .await;
            let _ = workbench.update_in(cx, |w, window, cx| {
                if w.modules.profile != profile {
                    return;
                }
                w.modules.panorama.loading = false;
                match page {
                    Ok(html) => {
                        let handle = w.open_offline_panel(
                            "jde.panorama",
                            tr("Modules", "Модули"),
                            html,
                            window,
                            cx,
                        );
                        w.modules.panorama.handle = Some(handle);
                    }
                    Err(message) => w.notify_error(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn panorama_item(&self, id: &str) -> (Option<usize>, &'static str) {
        let Some(index) = self
            .modules
            .installed
            .iter()
            .position(|m| m.manifest.id == id)
        else {
            return (
                None,
                if self.offers_builtin_install(id) {
                    "install"
                } else {
                    "unavailable"
                },
            );
        };
        let m = &self.modules.installed[index];
        let approved = manager::orbit_key().is_some()
            && manager::can_open_builtin(&m.manifest, &m.public_key, manager::orbit_key());
        (
            Some(index),
            if approved && !manager::supported(&m.manifest) {
                "update"
            } else if approved && m.enabled {
                "open"
            } else {
                "manage"
            },
        )
    }

    // Called with webview visibility updates. Steady-state frames only compare
    // scalar state. Hidden tabs retain filters and scroll position, but stop drawing.
    pub(in crate::workbench) fn sync_panorama(&mut self) {
        if !self.modules.panorama.ready {
            return;
        }
        let active = self.panorama_active();
        let busy = self.modules.running.is_some() && self.modules.view.is_none();
        let state = (self.modules.inventory, active, busy);
        if self.modules.panorama.sent == Some(state) {
            return;
        }
        let Some(handle) = self.modules.panorama.handle.clone() else {
            return;
        };
        let entries = IDS.map(|id| {
            let (index, action) = self.panorama_item(id);
            json!({
                "name":manager::builtin_name(id), "action":action,
                "installed": index.is_some(),
                "version": index.filter(|_|action=="open").map(|i|self.modules.installed[i].manifest.version.to_string()),
                "pinned":index.is_some_and(|i| self.modules.pinned.contains(&i))
            })
        });
        let message = json!({"kind":"panorama","inventory":state.0.to_string(),"active":active,"busy":busy,"entries":entries});
        if self.post_module_panel_to(&handle, message).is_ok() {
            self.modules.panorama.sent = Some(state);
        }
    }

    pub(super) fn panorama_event(
        &mut self,
        event: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = event["action"].as_str() else {
            return;
        };
        if action == "ready" {
            self.modules.panorama.ready = true;
            self.modules.panorama.invalidate();
            self.sync_panorama();
            return;
        }
        if !self.panorama_active() || !self.modules.panorama.ready {
            return;
        }
        if event["inventory"] != self.modules.inventory.to_string() {
            self.sync_panorama();
            return;
        }
        if action == "settings" {
            self.open_modules(window, cx);
            return;
        }
        let Some(&id) = event["index"].as_u64().and_then(|i| IDS.get(i as usize)) else {
            return;
        };
        match (action, self.panorama_item(id)) {
            ("install", (None, "install")) => self.install_builtin(id, window, cx),
            ("open", (Some(index), "open")) => self.launch_rail_module(index, window, cx),
            ("pin", (Some(index), "open")) => {
                self.toggle_module_pin(index);
                cx.notify();
            }
            ("manage", (Some(_), "manage" | "open")) | ("update", (Some(_), "update")) => {
                self.module_actions(id, window, cx)
            }
            _ => return,
        }
        self.sync_panorama();
    }
}
