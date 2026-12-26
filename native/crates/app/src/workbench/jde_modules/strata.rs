//! Explicit native file selection and navigation for Strata. The module cannot
//! grant itself arbitrary paths or change the user's persistent window layout.
use super::{ModuleContext, Workbench, manager::STRATA, rail, tr};
use ::jde_modules::{
    Permission,
    broker::{self, LocalFileKind},
};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

fn selection(message: &Value) -> Option<(&str, LocalFileKind)> {
    let key = message["key"].as_str()?;
    if !::jde_modules::valid_id(key) {
        return None;
    }
    let kind = match message["purpose"].as_str()? {
        "sqlite" if message["writable"] == true => LocalFileKind::SqliteWrite,
        "sqlite" => LocalFileKind::SqliteRead,
        "certificate" | "private_key" => LocalFileKind::ReadFile,
        "oracle_client" => LocalFileKind::OracleClient,
        _ => return None,
    };
    Some((key, kind))
}

fn revocation_keys(message: &Value) -> Option<Vec<String>> {
    let keys = message["keys"].as_array()?;
    if keys.is_empty() || keys.len() > 32 {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    keys.iter()
        .map(|value| {
            let key = value.as_str()?;
            (::jde_modules::valid_id(key) && seen.insert(key)).then(|| key.to_owned())
        })
        .collect()
}

impl Workbench {
    /// Continue the reviewed native restart only after the previous invocation
    /// has released its process and panel. Generic command RPC intentionally
    /// rejects module launches because it carries no native user gesture.
    pub(super) fn reopen_strata_after_stop(
        &mut self,
        cancel: &Arc<std::sync::atomic::AtomicBool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .modules
            .running
            .iter()
            .chain(self.modules.sessions.iter().map(|session| &session.running))
            .any(|job| Arc::ptr_eq(&job.cancel, cancel))
        {
            return false;
        }
        self.run_module(STRATA, "open", json!({}), window, cx);
        true
    }

    /// Opening a native navigator leaves the database editor alive in its tab.
    /// Do not change the selected native section or focus: its action owns both.
    pub(in crate::workbench) fn leave_strata_navigator(&mut self, cx: &mut Context<Self>) {
        if !self.strata_navigator_active() {
            return;
        }
        if let Some(index) = self
            .editors
            .editors
            .iter()
            .position(|editor| matches!(editor.document().scheme.as_str(), "file" | "untitled"))
        {
            self.editors.activate(index);
        } else {
            let path = (1..)
                .map(|number| std::path::PathBuf::from(format!("Untitled-{number}")))
                .find(|path| self.editors.model("untitled", path).is_none())
                .expect("a free untitled name");
            let language = self.untitled_language(None);
            let document = crate::editor::TextDocument::untitled(
                &path,
                "",
                language.as_deref(),
                &self.languages,
                &self.settings.lock().unwrap(),
            );
            self.leave_locked_group("untitled", &path);
            self.editors.open(document, false);
        }
        self.restore_module_sidebar();
        self.editors_changed(cx);
    }

    pub(in crate::workbench) fn strata_navigator_active(&self) -> bool {
        let Some(editor) = self.editors.active().filter(|editor| {
            editor.document().scheme == super::super::webview_panels::WEBVIEW_PANEL_SCHEME
        }) else {
            return false;
        };
        let Some(view) = self.modules.view_for_module(STRATA) else {
            return false;
        };
        self.webview_panels
            .panels
            .iter()
            .any(|panel| panel.handle == view.handle && panel.shows(editor))
    }

    pub(super) fn strata_native_action(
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
        if view.module != STRATA
            || view.closed
            || job.cancel.load(Ordering::Acquire)
            || !self.workspace_trust.is_trusted()
            || !self
                .modules
                .installed
                .iter()
                .any(|item| item.enabled && item.manifest.id == STRATA && rail::is_builtin(item))
        {
            return;
        }
        let cancel = Arc::clone(&job.cancel);
        let handle = view.handle.clone();
        let context = ModuleContext::capture(self);
        match action {
            "strata_show_files" => {
                // Switching to an existing file restores the user's prior sidebar.
                // Keep Strata running in its own tab so Databases returns instantly.
                self.leave_strata_navigator(cx);
                let result = self.execute_command("workbench.view.explorer", vec![], window, cx);
                super::super::keyboard::report_failure(result, cx);
            }
            "strata_restart" | "strata_revoke_files" => {
                // The module sends this only after its prepare_restart command
                // has persisted state and closed all live database transactions.
                let revoke = if action == "strata_revoke_files" {
                    if !self.modules.installed.iter().any(|item| {
                        item.manifest.id == STRATA
                            && item.manifest.permissions.contains(&Permission::LocalFiles)
                    }) {
                        return;
                    }
                    let Some(keys) = revocation_keys(message) else {
                        return;
                    };
                    let Some(manager) = self.module_manager() else {
                        return;
                    };
                    Some((manager.profile_root().to_owned(), keys))
                } else {
                    None
                };
                cx.spawn_in(window, async move |w, cx| {
                    if let Some((root, keys)) = &revoke {
                        let (root, keys) = (root.clone(), keys.clone());
                        let valid = cx.background_executor().spawn(async move {
                            broker::check_local_file_revocation(&root, STRATA, &keys)
                        }).await;
                        if valid.is_err() {
                            let _ = w.update(cx, |w, _| {
                                if context.matches(w) && !cancel.load(Ordering::Acquire) {
                                    w.view_notice(&handle, tr("File access changed. Reopen its list and choose an existing permission.", "Доступ к файлам изменился. Откройте список заново и выберите существующее разрешение."));
                                }
                            });
                            return;
                        }
                    }
                    let accepted = w.update(cx, |w, _| {
                        if !context.matches(w) || !w.workspace_trust.is_trusted() || cancel.load(Ordering::Acquire) { return false; }
                        if revoke.is_some() {
                            let _ = w.post_module_panel_to(&handle, json!({"kind":"file_access_revoking","restartRequired":true}));
                        }
                        cancel.store(true, Ordering::Release);
                        true
                    }).unwrap_or(false);
                    if !accepted { return; }
                    if let Some((root, keys)) = revoke {
                        let result = cx.background_executor().spawn(async move {
                            broker::revoke_local_files(&root, STRATA, &keys)
                        }).await;
                        if result.is_err() {
                            let _ = w.update(cx, |w, cx| {
                                if context.matches(w) {
                                    w.notify_error(tr("Could not revoke file access. Strata has been stopped; review its permissions before reopening it.", "Не удалось отозвать доступ к файлам. Strata остановлена; проверьте разрешения перед повторным открытием."));
                                    cx.notify();
                                }
                            });
                            return;
                        }
                    }
                    for _ in 0..200 {
                        cx.background_executor().timer(Duration::from_millis(50)).await;
                        let done = w.update_in(cx, |w, window, cx| {
                            if !context.matches(w) { return true; }
                            w.reopen_strata_after_stop(&cancel, window, cx)
                        }).unwrap_or(true);
                        if done { return; }
                    }
                    let _ = w.update(cx, |w, cx| { if context.matches(w) { w.notify_error(tr("Strata could not restart. Close its tab and reopen it.", "Не удалось перезапустить Strata. Закройте вкладку и откройте её снова.")); cx.notify(); } });
                }).detach();
            }
            "strata_pick_file" => {
                if !self.modules.installed.iter().any(|item| {
                    item.manifest.id == STRATA
                        && item.manifest.permissions.contains(&Permission::LocalFiles)
                }) {
                    return;
                }
                let Some((key, kind)) = selection(message) else {
                    return;
                };
                let Some(manager) = self.module_manager() else {
                    return;
                };
                let root = manager.profile_root().to_owned();
                let key = key.to_owned();
                let purpose = message["purpose"].as_str().unwrap_or_default().to_owned();
                let title = match kind {
                    LocalFileKind::SqliteWrite => tr(
                        "Allow Strata to Modify This SQLite Database",
                        "Разрешить Strata изменять эту базу SQLite",
                    ),
                    LocalFileKind::SqliteRead => tr(
                        "Allow Strata to Read This SQLite Database",
                        "Разрешить Strata читать эту базу SQLite",
                    ),
                    LocalFileKind::OracleClient => tr(
                        "Choose the Oracle Instant Client Folder",
                        "Выберите папку Oracle Instant Client",
                    ),
                    LocalFileKind::ReadFile => tr(
                        "Choose a Certificate or Private Key for Strata",
                        "Выберите сертификат или закрытый ключ для Strata",
                    ),
                };
                let directory = kind == LocalFileKind::OracleClient;
                let picked = crate::file_dialog::show_open_dialog(
                    crate::file_dialog::FileDialog {
                        title: Some(title.into()),
                        files: !directory,
                        folders: directory,
                        ..Default::default()
                    },
                    cx,
                );
                cx.spawn_in(window, async move |w, cx| {
                    let Some(path) = picked.await.ok().and_then(|paths| paths.into_iter().next()) else { return };
                    if cancel.load(Ordering::Acquire) || !w.update(cx, |w, _| context.matches(w) && w.workspace_trust.is_trusted()).unwrap_or(false) { return; }
                    let result = cx.background_executor().spawn(async move {
                        let path = path.canonicalize().map_err(|_| "invalid_path".to_owned())?;
                        broker::allow_local_file(&root, STRATA, &key, &path, kind)?;
                        Ok::<_, String>((key, path))
                    }).await;
                    let _ = w.update(cx, |w, _| {
                        if cancel.load(Ordering::Acquire) || !context.matches(w) { return; }
                        match result {
                            Ok((key, path)) => { let _ = w.post_module_panel_to(&handle, json!({"kind":"file_selected","purpose":purpose,"key":key,"path":path,"restartRequired":true})); }
                            Err(_) => w.view_notice(&handle, tr("Could not authorize the selected file. Choose an existing regular file, or the Oracle client folder.", "Не удалось разрешить доступ. Выберите существующий обычный файл или папку клиента Oracle.")),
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
    fn picker_accepts_only_known_purposes_and_bounded_keys() {
        assert_eq!(
            selection(&json!({"key":"db.local","purpose":"sqlite","writable":true}))
                .unwrap()
                .1,
            LocalFileKind::SqliteWrite
        );
        assert_eq!(
            selection(&json!({"key":"tls","purpose":"certificate"}))
                .unwrap()
                .1,
            LocalFileKind::ReadFile
        );
        for request in [
            json!({"key":"../escape","purpose":"sqlite"}),
            json!({"key":"db","purpose":"directory"}),
            json!({"purpose":"sqlite"}),
        ] {
            assert!(selection(&request).is_none());
        }
    }

    #[test]
    fn revocation_accepts_only_a_bounded_unique_list_of_exact_keys() {
        assert_eq!(
            revocation_keys(&json!({"keys":["strata.first","strata.client.second"]})),
            Some(vec!["strata.first".into(), "strata.client.second".into()])
        );
        for request in [
            json!({}),
            json!({"keys":[]}),
            json!({"keys":["strata.first","strata.first"]}),
            json!({"keys":["../escape"]}),
            json!({"keys":["/absolute/file"]}),
            json!({"keys":[false]}),
            json!({"keys":(0..33).map(|index|format!("strata.{index}")).collect::<Vec<_>>()}),
        ] {
            assert!(revocation_keys(&request).is_none());
        }
    }
}
