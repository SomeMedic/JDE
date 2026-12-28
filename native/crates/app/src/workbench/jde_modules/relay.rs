//! Apollo, Mission and Horizon open checked project files. Only Apollo can request
//! a merge or a project picker. External links always need confirmation.
use super::{
    ModuleContext, Workbench,
    manager::{HORIZON, MISSION, RELAY},
    rail, review, tr,
};
use crate::commands::Outcome;
use ::jde_modules::Permission;
use gpui::{Context, Window};
use serde_json::Value;
use std::{
    path::{Component, Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

fn project_file(root: &Path, relative: &str) -> Result<PathBuf, &'static str> {
    if relative.is_empty() || relative.len() > 8192 || relative.contains(['\0', '\\']) {
        return Err("invalid_path");
    }
    let relative = Path::new(relative);
    if !relative.components().all(|part| {
        matches!(part, Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git"))
            || matches!(part, Component::CurDir)
    }) {
        return Err("invalid_path");
    }
    let root = root.canonicalize().map_err(|_| "invalid_path")?;
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|_| "invalid_path")?;
    if !path.starts_with(&root) || !path.is_file()
        || path.strip_prefix(&root).ok().is_none_or(|relative| relative.components().any(|part| matches!(part, Component::Normal(name) if name.to_string_lossy().eq_ignore_ascii_case(".git")))) {
        return Err("invalid_path");
    }
    Ok(path)
}

fn web_url(raw: &str) -> Option<String> {
    checked_url(raw, false)
}

pub(super) fn checked_url(raw: &str, allow_http: bool) -> Option<String> {
    if raw.len() > 8192
        || raw.contains(|c: char| c.is_control() || c.is_whitespace())
        || raw.contains('\\')
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    ((url.scheme() == "https" || (allow_http && url.scheme() == "http"))
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

impl Workbench {
    pub(super) fn relay_native_action(
        &mut self,
        action: &str,
        message: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.modules.view else {
            return;
        };
        let Some(job) = &self.modules.running else {
            return;
        };
        let mission = action == "mission_open_file";
        let horizon = matches!(action, "horizon_open_file" | "horizon_open_external");
        let beside = mission || horizon;
        let (origin, grant) = if horizon {
            (HORIZON, Permission::ReadProject)
        } else if mission {
            (MISSION, Permission::ReadProject)
        } else {
            (RELAY, Permission::Git)
        };
        if view.module != origin
            || (beside
                && self
                    .navigator_view()
                    .is_none_or(|active| active.handle != view.handle))
            || view.closed
            || job.cancel.load(Ordering::Acquire)
            || !self.modules.installed.iter().any(|module| {
                module.enabled
                    && module.manifest.id == origin
                    && rail::is_builtin(module)
                    && module.manifest.permissions.contains(&grant)
            })
        {
            return;
        }
        let cancel = Arc::clone(&job.cancel);
        let handle = view.handle.clone();
        let context = ModuleContext::capture(self);
        if action == "relay_open_project" {
            // No page-supplied path is accepted. The standard native picker owns
            // unsaved-work checks, project switching and the new trust decision.
            let outcome =
                self.execute_command("workbench.action.files.openFolder", vec![], window, cx);
            super::super::keyboard::report_failure(outcome, cx);
            return;
        }
        if !self.workspace_trust.is_trusted()
            || self
                .workspace()
                .and_then(|ws| ws.folders.first())
                .and_then(|folder| folder.local_path())
                != job.project.as_deref()
        {
            return;
        }
        match action {
            "relay_open_external" | "horizon_open_external" => {
                let Some(url) = message["url"].as_str().and_then(|raw| {
                    if horizon {
                        checked_url(raw, true)
                    } else {
                        web_url(raw)
                    }
                }) else {
                    return;
                };
                let prompt = review::dialog(
                    tr("Open in Browser?", "Открыть в браузере?"),
                    url.clone(),
                    tr("Open", "Открыть"),
                );
                self.module_dialog(
                    prompt,
                    move |w, _, _, cx| {
                        if !cancel.load(Ordering::Acquire)
                            && context.matches(w)
                            && w.workspace_trust.is_trusted()
                        {
                            cx.open_url(&url);
                        }
                    },
                    window,
                    cx,
                );
            }
            "relay_open_file" | "mission_open_file" | "horizon_open_file" => {
                let Some(root) = job.project.clone() else {
                    return;
                };
                let Some(relative) = message["path"].as_str().map(str::to_owned) else {
                    return;
                };
                let line = message["line"]
                    .as_u64()
                    .unwrap_or(1)
                    .clamp(1, u32::MAX as u64);
                let column = message["column"]
                    .as_u64()
                    .unwrap_or(1)
                    .clamp(1, u32::MAX as u64);
                let merge = !beside && message["merge"].as_bool().unwrap_or(false);
                cx.spawn_in(window, async move |w, cx| {
                    let path = cx.background_executor().spawn(async move { project_file(&root, &relative) }).await;
                    let outcome = w.update_in(cx, |w, window, cx| {
                        if cancel.load(Ordering::Acquire) || !context.matches(w) || !w.workspace_trust.is_trusted() { return None; }
                        if beside && w.navigator_view().is_none_or(|active| active.handle != handle) {
                            return None;
                        }
                        match path {
                            Ok(path) => {
                                let uri = crate::editor::uri_value("file", &path);
                                if beside {
                                    // Preserve the module beside the file, including when a model
                                    // is already open with unsaved edits in the other group.
                                    let mut options = serde_json::json!({
                                        "position": super::super::webview_panels::SIDE_GROUP,
                                        "pinned": true,
                                        "preserveFocus": true
                                    });
                                    if horizon {
                                        options["selection"] = serde_json::json!({"startLineNumber":line,"startColumn":column});
                                        if let Some(left) = w.group_in_direction(crate::editor_grid::Direction::Left)
                                            && !w.editors.locked.contains(&left)
                                            && let Some(index) = w.groups_in_grid_order().iter().position(|id| *id == left)
                                        {
                                            options["position"] = Value::from(index);
                                        }
                                    }
                                    let origin_group = w.editors.id;
                                    let result = w.try_show_text_document(&uri, &options, window, cx);
                                    // preserveFocus keeps keyboard focus, but the editor service still
                                    // activates the target group. Keep the original navigator selected.
                                    if w.editors.id != origin_group {
                                        w.activate_group(origin_group);
                                        w.editors_changed(cx);
                                    }
                                    if result.is_err() {
                                        w.view_notice(&handle, tr("Could not open the file in the editor.", "Не удалось открыть файл в редакторе."));
                                    }
                                    return None;
                                }
                                // The built-in Git extension supplies index stages and
                                // native three-way merge inputs. Its activation and
                                // errors follow the same command path as the SCM view.
                                let command = if merge { "git.openMergeEditor" } else { "vscode.open" };
                                Some((path, w.execute_command(command, vec![uri], window, cx)))
                            }
                            Err(_) => {
                                w.view_notice(&handle, tr("The file must exist inside the current project.", "Файл должен существовать внутри текущего проекта."));
                                None
                            }
                        }
                    });
                    let Ok(Some((path, outcome))) = outcome else { return };
                    let result = match outcome {
                        Outcome::Ready(result) => result,
                        Outcome::Pending(pending) => pending.await.unwrap_or_else(|_| Err(Value::Null)),
                    };
                    let _ = w.update(cx, |w, _| {
                        if cancel.load(Ordering::Acquire) || !context.matches(w) { return; }
                        let merged = !merge || w.editors.active_merge().is_some_and(|merge| merge.result.path == path);
                        if result.is_err() || !merged {
                            w.view_notice(&handle, if merge {
                                tr("Could not open the merge editor. Check that the file has unresolved Git index stages and the built-in Git extension is enabled.", "Не удалось открыть редактор слияния. Проверьте, что у файла есть конфликтующие версии в индексе Git и встроенное расширение Git включено.")
                            } else {
                                tr("Could not open the file in the editor.", "Не удалось открыть файл в редакторе.")
                            });
                        }
                    });
                }).detach();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_browser_links_are_only_credential_free_https() {
        assert_eq!(
            web_url("https://github.com/owner/repo/pull/12").as_deref(),
            Some("https://github.com/owner/repo/pull/12")
        );
        assert!(web_url("https://git.example.test:8443/owner/repo").is_some());
        for url in [
            "http://github.com/o/r",
            "file:///etc/passwd",
            "command:evil",
            "https://user:token@github.com/o/r",
            "https://github.com\\@evil.test",
            "https://github.com/\n",
        ] {
            assert!(web_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn relay_native_files_cannot_escape_the_project_or_open_git_metadata() {
        let root = std::env::temp_dir().join(format!(
            "jde-relay-native-{}",
            crate::debug::generate_uuid()
        ));
        let project = root.join("project");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("outside.txt"), "outside").unwrap();
        std::fs::create_dir(project.join(".git")).unwrap();
        std::fs::write(project.join(".git/config"), "metadata").unwrap();
        std::os::unix::fs::symlink(project.join(".git/config"), project.join("metadata-alias"))
            .unwrap();
        std::os::unix::fs::symlink(root.join("outside.txt"), project.join("escape")).unwrap();
        assert_eq!(
            project_file(&project, "src/main.rs").unwrap(),
            project.join("src/main.rs").canonicalize().unwrap()
        );
        for path in [
            "../outside.txt",
            "/etc/passwd",
            "escape",
            ".git/config",
            ".GIT/config",
            "metadata-alias",
            "src",
            "src/missing.rs",
            "src\\main.rs",
        ] {
            assert!(project_file(&project, path).is_err(), "{path}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
