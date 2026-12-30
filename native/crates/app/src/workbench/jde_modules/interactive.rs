//! Bridge for an interactive, signed module. Never interpret messages as commands.
//! Secrets, clipboard writes and file exports are handled by JDE, outside the page's process.
use super::{
    Event, Workbench,
    manager::{BURAN, CASSINI, HORIZON, MISSION, NEXUS, PIONEER, STRATA},
    review, tr,
};
use ::jde_modules::{Permission, ViewInput, broker};
use gpui::{ClipboardItem, Context, Window};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering};

pub(super) struct View {
    pub(super) module: String,
    pub(super) handle: String,
    input: ViewInput,
    pub(super) closed: bool,
    pub(super) navigator: Option<super::nexus::Navigator>,
}

impl Workbench {
    pub(super) fn module_ui_event(
        &mut self,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::OpenView {
                title,
                module,
                html,
                input,
                reply,
            } => {
                if !self.modules.running.as_ref().is_some_and(|job| {
                    job.invocation
                        && job.module.as_deref() == Some(&module)
                        && !job.cancel.load(Ordering::Acquire)
                }) {
                    let _ = reply.try_send(Err("invalid_frame".into()));
                    return;
                }
                let name = self
                    .modules
                    .installed
                    .iter()
                    .find(|installed| installed.manifest.id == module)
                    .and_then(|installed| {
                        super::manager::builtin_display_name(
                            &installed.manifest,
                            &installed.public_key,
                        )
                    });
                let result = self.open_module_panel(name.unwrap_or(&title), &html, window, cx);
                if let Ok(handle) = &result {
                    self.modules.view = Some(View {
                        module,
                        handle: handle.clone(),
                        input,
                        closed: false,
                        navigator: None,
                    });
                    self.flush_cassini_open(handle);
                    if let Some(key) = self
                        .modules
                        .running
                        .as_mut()
                        .and_then(|job| job.notification.take())
                    {
                        self.close_notification(key, window, cx);
                    }
                }
                let _ = reply.try_send(result.map(|_| ()));
            }
            Event::PostMessage { mut message, reply } => {
                // Negotiate per invocation. Older pages ignore this capability and
                // continue to supply their own navigator inside the editor.
                if message["kind"] == "state"
                    && let Some(capability) = self.module_tree_capability()
                {
                    message[capability] = json!(1);
                }
                let _ = reply.try_send(self.post_module_panel(message));
            }
            _ => self.module_prompt(event, window, cx),
        }
    }

    pub(in crate::workbench) fn module_panel_closed(
        &mut self,
        handle: &str,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "jde-preview")]
        self.module_link_closed(handle);
        if self.modules.panorama.owns(handle) {
            self.modules.panorama = Default::default();
            return;
        }
        if let Some(cancel) = self.modules.panel_invocation(handle) {
            self.with_module_session(&cancel, |w| {
                if let Some(view) = &mut w.modules.view {
                    view.closed = true;
                }
                cancel.store(true, Ordering::Release);
                cx.notify();
            });
        }
    }

    pub(super) fn view_notice(&mut self, handle: &str, body: &str) {
        let _ = self.post_module_panel_to(handle, json!({"kind":"notice","body":body}));
    }

    pub(in crate::workbench) fn module_panel_event(
        &mut self,
        message: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.modules.view else {
            return;
        };
        let Some(job) = &self.modules.running else {
            return;
        };
        if view.closed || job.cancel.load(Ordering::Acquire) {
            return;
        }
        let module = view.module.clone();
        let handle = view.handle.clone();
        let cancel = Arc::clone(&job.cancel);
        let action = message["action"].as_str().unwrap_or_default();
        match action {
            "cassini_mode" if module == CASSINI => self.cassini_mode(&message, window, cx),
            "cassini_navigator" if module == CASSINI => self.receive_module_tree(message, cx),
            "cassini_show_files" if module == CASSINI => {
                self.module_show_files(CASSINI, window, cx)
            }
            "cassini_mode" | "cassini_navigator" | "cassini_show_files" => {}
            "horizon_browser" | "horizon_split" if module == HORIZON => {
                self.horizon_action(&message, window, cx);
            }
            "horizon_navigator" if module == HORIZON => self.receive_module_tree(message, cx),
            "horizon_show_files" if module == HORIZON => {
                self.module_show_files(HORIZON, window, cx)
            }
            "horizon_open_file"
            | "horizon_open_external"
            | "mission_open_file"
            | "relay_open_file"
            | "relay_open_external"
            | "relay_open_project" => {
                self.relay_native_action(action, &message, window, cx);
            }
            "strata_show_files" if module == STRATA => self.module_show_files(STRATA, window, cx),
            "buran_navigator" if module == BURAN => self.receive_module_tree(message, cx),
            "mission_navigator" if module == MISSION => self.receive_module_tree(message, cx),
            "buran_show_files" if module == BURAN => self.module_show_files(BURAN, window, cx),
            "mission_show_files" if module == MISSION => {
                self.module_show_files(MISSION, window, cx)
            }
            "pioneer_navigator" if module == PIONEER => self.receive_module_tree(message, cx),
            "nexus_navigator" if module == NEXUS => self.receive_module_tree(message, cx),
            "pioneer_show_files" if module == PIONEER => {
                self.module_show_files(PIONEER, window, cx)
            }
            "nexus_show_files" if module == NEXUS => self.module_show_files(NEXUS, window, cx),
            "strata_pick_file" | "strata_restart" | "strata_revoke_files" => {
                self.strata_native_action(action, &message, window, cx);
            }
            "strata_show_files" | "nexus_show_files" | "pioneer_show_files" | "nexus_navigator"
            | "pioneer_navigator" | "buran_navigator" | "buran_show_files"
            | "mission_navigator" | "mission_show_files" => {}
            "export" => {
                let Some(body) = message["body"].as_str().map(String::from) else {
                    return;
                };
                let name = message["name"]
                    .as_str()
                    .filter(|n| {
                        n.len() <= 160
                            && (n.ends_with(".json")
                                || matches!(module.as_str(), STRATA | NEXUS) && n.ends_with(".csv")
                                || module == STRATA && n.ends_with(".sql"))
                            && !n.starts_with('.')
                            && !n.contains(['/', '\\'])
                            && !n.contains(char::is_control)
                    })
                    .unwrap_or("collection.json");
                let path = cx.prompt_for_new_path(std::path::Path::new(""), Some(name));
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(path))) = path.await else {
                        return;
                    };
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            use std::io::Write;
                            use std::os::unix::fs::OpenOptionsExt;
                            // Never overwrite an existing file or follow a destination symlink.
                            let mut file = std::fs::OpenOptions::new()
                                .create_new(true)
                                .write(true)
                                .mode(0o600)
                                .open(path)?;
                            file.write_all(body.as_bytes())
                        })
                        .await;
                    let _ = this.update(cx, |this, _| {
                        if !cancel.load(Ordering::Acquire) {
                            this.view_notice(
                                &handle,
                                if result.is_ok() {
                                    tr("Exported", "Экспорт завершён")
                                } else {
                                    tr(
                                        "Export failed. Choose a new filename.",
                                        "Не удалось сохранить. Выберите новое имя файла.",
                                    )
                                },
                            );
                        }
                    });
                })
                .detach();
            }
            "copy" => {
                let Some(text) = message["body"].as_str().map(String::from) else {
                    return;
                };
                let dialog = review::dialog(
                    tr("Copy to Clipboard?", "Скопировать в буфер обмена?"),
                    format!("{}\n{}", module, text.chars().take(240).collect::<String>()),
                    tr("Copy", "Скопировать"),
                );
                self.module_dialog(
                    dialog,
                    move |_, _, _, cx| {
                        if !cancel.load(Ordering::Acquire) {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    },
                    window,
                    cx,
                );
            }
            "connect" | "disconnect" => {
                if !self.modules.installed.iter().any(|i| {
                    i.enabled
                        && i.manifest.id == module
                        && i.manifest.permissions.contains(&Permission::Connections)
                }) || !self.workspace_trust.is_trusted()
                {
                    return;
                }
                let Some(manager) = self.module_manager() else {
                    return;
                };
                let name = message["name"].as_str().unwrap_or_default().to_owned();
                let origin = message["origin"].as_str().unwrap_or_default().to_owned();
                let secret = message["token"].as_str().unwrap_or_default().to_owned();
                if name.len() > 80
                    || origin.len() > 2048
                    || name.contains(char::is_control)
                    || origin.contains(char::is_control)
                {
                    return;
                }
                let remove = action == "disconnect";
                let dialog = review::dialog(
                    if remove {
                        tr("Remove Connection?", "Удалить подключение?")
                    } else {
                        tr(
                            "Save Bearer Token in Keychain?",
                            "Сохранить токен в связке ключей?",
                        )
                    },
                    format!("{module} · {name}\n{origin}"),
                    if remove {
                        tr("Remove", "Удалить")
                    } else {
                        tr("Save", "Сохранить")
                    },
                );
                self.module_dialog(
                    dialog,
                    move |_, _, _, cx| {
                        if cancel.load(Ordering::Acquire) {
                            return;
                        }
                        cx.spawn(async move |this, cx| {
                            let outcome = cx.background_executor().spawn(async move {
                                let root = manager.profile_root();
                                if remove {
                                    broker::remove_connection(root, &module, &name)?;
                                } else {
                                    broker::set_connection(root, &module, &name, &origin, &secret)?;
                                }
                                broker::list_connections(root, &module)
                            }).await;
                            let _ = this.update(cx, |this, _| {
                                if cancel.load(Ordering::Acquire) {
                                    return;
                                }
                                match outcome {
                                    Ok(connections) => {
                                        let _ = this.post_module_panel_to(&handle, json!({
                                            "kind": "connections",
                                            "connections": connections
                                        }));
                                    }
                                    Err(_) => this.view_notice(&handle, tr(
                                        "Could not update Keychain. Check the connection name and HTTPS origin.",
                                        "Не удалось обновить связку ключей. Проверьте имя и HTTPS-адрес.",
                                    )),
                                }
                            });
                        }).detach();
                    },
                    window,
                    cx,
                );
            }
            _ => {
                if view.input.send(message).is_err() {
                    self.view_notice(
                        &handle,
                        tr(
                            "The module is busy. Try again.",
                            "Модуль занят. Повторите попытку.",
                        ),
                    );
                }
            }
        }
    }
}
