//! The signed, offline page controls the position of WebKit surfaces inside its
//! own editor. Remote documents never receive a module or workbench bridge.
use super::{Workbench, manager::HORIZON, rail, relay};
use gpui::{Context, Window};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;

fn browser_scope(profile: &Path, project: &Path, publisher: &str) -> String {
    let mut scope = Sha256::new();
    for field in [
        b"jde.horizon.1".as_slice(),
        profile.as_os_str().as_encoded_bytes(),
        project.as_os_str().as_encoded_bytes(),
        publisher.as_bytes(),
    ] {
        scope.update((field.len() as u64).to_be_bytes());
        scope.update(field);
    }
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for byte in scope.finalize() {
        write!(&mut result, "{byte:02x}").expect("writing to String");
    }
    result
}

fn valid_command(m: &Value) -> bool {
    let Some(id) = m["tab"].as_str() else {
        return false;
    };
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return false;
    }
    let size = |n: &Value| n.as_f64().is_some_and(|n| (0.01..=32768.0).contains(&n));
    match m["op"].as_str().unwrap_or_default() {
        "close" | "back" | "forward" | "reload" | "stop" | "focus" | "clearData" => true,
        "load" => m["url"]
            .as_str()
            .and_then(|raw| relay::checked_url(raw, true))
            .filter(|url| url.len() <= 4096)
            .is_some(),
        "layout" => {
            size(&m["width"])
                && size(&m["height"])
                && m["rects"].as_array().is_some_and(|rects| {
                    rects.len() <= 2
                        && rects.iter().all(|r| {
                            size(&r["w"])
                                && size(&r["h"])
                                && r["scale"]
                                    .as_f64()
                                    .is_some_and(|s| (0.01..=4.0).contains(&s))
                                && ["x", "y"]
                                    .iter()
                                    .all(|k| r[*k].as_f64().is_some_and(|n| n.abs() <= 32768.0))
                        })
                })
        }
        "find" => {
            m["text"].as_str().is_some_and(|s| s.len() <= 2048) && m["backwards"].is_boolean()
        }
        "zoom" => m["zoom"]
            .as_f64()
            .is_some_and(|z| (0.25..=5.0).contains(&z)),
        "probe" => {
            matches!(m["target"].as_str(), Some("all" | "mobile" | "desktop"))
                && matches!(
                    m["command"]["op"].as_str(),
                    Some("pick" | "select" | "snapshot" | "storage" | "style")
                )
        }
        _ => false,
    }
}

impl Workbench {
    pub(super) fn horizon_action(
        &mut self,
        message: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(view), Some(job), Some(profile)) = (
            &self.modules.view,
            &self.modules.running,
            &self.user_data_profiles.state,
        ) else {
            return;
        };
        let Some(project) = job.project.as_deref() else {
            return;
        };
        if view.module != HORIZON
            || !self.workspace_trust.is_trusted()
            || self
                .workspace()
                .and_then(|ws| ws.folders.first())
                .and_then(|folder| folder.local_path())
                != Some(project)
        {
            return;
        }
        let Some(installed) = self
            .modules
            .installed
            .iter()
            .find(|item| item.enabled && item.manifest.id == HORIZON && rail::is_builtin(item))
        else {
            return;
        };
        if message["action"] == "horizon_split" {
            if self
                .navigator_view()
                .is_none_or(|v| v.handle != view.handle)
            {
                return;
            }
            let left = self
                .group_in_direction(crate::editor_grid::Direction::Left)
                .is_some();
            let command = if left {
                "workbench.action.moveEditorToLeftGroup"
            } else {
                "workbench.action.moveEditorToRightGroup"
            };
            let result = self.execute_command(command, vec![], window, cx);
            if self.navigator_view().is_some_and(|v| v.module == HORIZON) {
                self.select_nexus_tree(left);
            }
            super::super::keyboard::report_failure(result, cx);
            cx.notify();
            return;
        }
        if !valid_command(message) {
            return;
        }
        let json = message.to_string();
        if json.len() > 32 * 1024 {
            return;
        }
        if let Some(webview) = self
            .webview_panels
            .panels
            .iter()
            .find(|p| p.handle == view.handle)
            .and_then(|p| p.webview.as_ref())
        {
            let scope = browser_scope(&profile.current.location, project, &installed.public_key);
            webview.horizon_command(&scope, &json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn horizon_scopes_distinguish_profiles_projects_and_publishers() {
        let scope = |a: &str, b: &str, c: &str| browser_scope(Path::new(a), Path::new(b), c);
        let expected = scope("/p", "/a/b", "publisher");
        assert_eq!(expected, scope("/p", "/a/b", "publisher"));
        assert_ne!(expected, scope("/p/a", "/b", "publisher"));
        assert_ne!(expected, scope("/q", "/a/b", "publisher"));
        assert_ne!(expected, scope("/p", "/b", "publisher"));
        assert_ne!(expected, scope("/p", "/a/b", "other"));
    }
    #[test]
    fn horizon_only_accepts_typed_browser_messages() {
        for url in ["http://localhost:3010", "https://example.test/page?q=1"] {
            assert!(valid_command(&json!({"op":"load","tab":"a","url":url})));
        }
        for url in [
            "file:///tmp/index.html",
            "javascript:alert(1)",
            "https://me:password@example.test",
            "vscode-webview://host/",
        ] {
            assert!(!valid_command(&json!({"op":"load","tab":"a","url":url})));
        }
        let rect = json!({"x":0,"y":51,"w":400,"h":800,"scale":0.8});
        let layout = |rects: Value| {
            valid_command(&json!({"op":"layout","tab":"a","width":1024,"height":900,"rects":rects}))
        };
        assert!(layout(json!([])) && layout(json!([rect, rect])));
        assert!(!layout(json!([rect, rect, rect])) && !layout(json!([null])));
        assert!(!valid_command(
            &json!({"op":"probe","tab":"a","target":"desktop","command":{"op":"eval"}})
        ));
        assert!(!valid_command(&json!({"op":"zoom","tab":"a","zoom":"one"})));
        assert!(!valid_command(&json!({"op":"close","tab":"../home"})));
        assert!(valid_command(
            &json!({"op":"probe","tab":"m","target":"all","command":{"op":"pick","enabled":true}})
        ));
    }
}
