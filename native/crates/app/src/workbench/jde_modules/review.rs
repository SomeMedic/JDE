//! Package identity, source key and every requested grant are shown as plain
//! text. Neither signed metadata nor module output may add actions or links.
use ::jde_modules::{Entry, Installed, Manifest, Permission, Setting};
use gpui::{Context, Window};
use serde_json::Value;

use super::super::dialog_view::{CustomDialog, DialogButton, DialogInput, DialogResult};
use super::{ModuleContext, Workbench, manager, tr};

fn button(label: &str) -> DialogButton {
    DialogButton {
        label: label.into(),
        detail: None,
    }
}

pub(super) fn dialog(
    message: impl Into<String>,
    detail: impl Into<String>,
    primary: &str,
) -> CustomDialog {
    CustomDialog {
        icon: "shield",
        message: message.into(),
        detail: Some(detail.into()),
        details: Vec::new(),
        inputs: Vec::new(),
        checkbox: None,
        checkbox_checked: false,
        buttons: vec![button(primary), button(tr("Cancel", "Отмена"))],
        cancel: Some(1),
    }
}

pub(super) fn module_trust_dialog(
    workspace: &config::workspace::Workspace,
    name: &str,
) -> CustomDialog {
    let location = workspace.file.as_deref().or_else(|| {
        workspace
            .folders
            .first()
            .and_then(|folder| folder.local_path())
    });
    let path = location
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| workspace.label());
    let warning = tr(
        "Trust enables tasks, debugging and extensions that can run code in this project. Continue only if you trust its authors.",
        "Доверие разрешит запуск задач, отладку и работу расширений, которые могут выполнять код проекта. Продолжайте, только если доверяете его авторам.",
    );
    dialog(
        tr("Do You Trust This Project?", "Вы доверяете этому проекту?"),
        format!("{path}\n\n{warning}"),
        &format!("{} {name}", tr("Trust and Open", "Доверять и открыть")),
    )
}

pub(super) fn input(placeholder: &str, value: &str) -> DialogInput {
    DialogInput {
        placeholder: placeholder.into(),
        password: false,
        value: value.into(),
    }
}

fn grant(permission: Permission) -> &'static str {
    match permission {
        Permission::ReadProject => tr("Read project files", "Читать файлы проекта"),
        Permission::WriteProject => tr("Write project files", "Изменять файлы проекта"),
        Permission::Network => tr("Make network requests", "Отправлять сетевые запросы"),
        Permission::RunProcess => tr("Run approved tools", "Запускать разрешённые программы"),
        Permission::Git => tr(
            "Read and change Git repositories; run configured hooks, filters and signing tools; contact remotes using your Git credentials",
            "Читать и изменять Git-репозитории; запускать настроенные хуки, фильтры и средства подписи; подключаться к удалённым репозиториям с вашими учётными данными Git",
        ),
        Permission::Connections => tr(
            "Use configured connections",
            "Использовать настроенные подключения",
        ),
        Permission::Interactive => tr(
            "Open an interactive editor",
            "Открывать интерактивную вкладку",
        ),
        Permission::LoopbackListener => tr(
            "Listen for local webhook requests on this Mac",
            "Принимать локальные вебхуки на этом Mac",
        ),
        Permission::Outbound => tr(
            "Connect directly to the internet, local network and services on this Mac",
            "Подключаться напрямую к интернету, локальной сети и сервисам на этом Mac",
        ),
        Permission::InvokeModule => tr("Call other modules", "Вызывать другие модули"),
    }
}

pub(super) fn package_detail(manifest: &Manifest, key: &str, bytes: Option<u64>) -> String {
    let mut detail = format!(
        "{} · {}\nJDE {} · {} · {}",
        manifest.id, manifest.version, manifest.jde, manifest.os, manifest.arch
    );
    if let Some(size) = bytes {
        let bytes = tr("bytes", "байт");
        if size >= 1_000_000 {
            let mb = format!("{:.1}", size as f64 / 1_000_000.0);
            let mb = mb.replace('.', tr(".", ","));
            detail.push_str(&format!(" · {mb} {} ({size} {bytes})", tr("MB", "МБ")));
        } else {
            detail.push_str(&format!(" · {size} {bytes}"));
        }
    }
    let chunks = key
        .as_bytes()
        .chunks(8)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ");
    detail.push_str(&format!(
        "\n{}\n{chunks}",
        tr("Publisher Key", "Ключ издателя")
    ));
    detail.push_str(&format!(
        "\n\n{}",
        tr("Requested Permissions", "Запрашиваемые разрешения")
    ));
    if manifest.permissions.is_empty() {
        detail.push_str(tr("\nNone", "\nНет"));
    }
    for permission in &manifest.permissions {
        detail.push_str(&format!("\n• {}", grant(*permission)));
    }
    if manifest.permissions.contains(&Permission::RunProcess) {
        detail.push_str(tr(
            "\nApprove tools with jde-module allow-tool.",
            "\nРазрешить инструменты можно через jde-module allow-tool.",
        ));
    }
    if manifest.permissions.contains(&Permission::Connections) {
        detail.push_str(tr(
            "\nConfigure credentials with jde-module connect.",
            "\nУчётные данные задаются через jde-module connect.",
        ));
    }
    detail.push_str(&format!(
        "\n\n{}\n",
        tr("External Requirements", "Внешние зависимости")
    ));
    if manifest.requires.is_empty() {
        detail.push_str(tr("None", "Нет"));
    } else {
        detail.push_str(&manifest.requires.join(", "));
    }
    detail.push_str(tr(
        "\n\nOnly run native code from publishers you trust.",
        "\n\nЗапускайте нативный код только от издателей, которым доверяете.",
    ));
    detail
}

pub(super) fn setting_value(default: &Value, raw: &str) -> Option<Value> {
    match default {
        Value::Bool(_) => raw.trim().parse::<bool>().ok().map(Value::Bool),
        Value::String(_) => Some(Value::String(raw.into())),
        Value::Number(_) => serde_json::from_str::<Value>(raw)
            .ok()
            .filter(Value::is_number),
        _ => None,
    }
}

impl Workbench {
    pub(super) fn module_dialog(
        &mut self,
        dialog: CustomDialog,
        accept: impl FnOnce(&mut Workbench, DialogResult, &mut Window, &mut Context<Workbench>)
        + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancel = dialog.cancel;
        let reply = if dialog.inputs.is_empty() {
            let reply = self.show_custom_dialog(dialog, cx);
            // Do not approve installation, removal or a rollback on a repeated Enter.
            self.guard_destructive_choice(0);
            reply
        } else {
            self.show_input_dialog(dialog, window, cx)
        };
        let profile = self.modules.profile;
        cx.spawn_in(window, async move |workbench, cx| {
            let Ok(result) = reply.await else { return };
            if Some(result.button) == cancel {
                return;
            }
            let _ = workbench.update_in(cx, |workbench, window, cx| {
                if profile == workbench.modules.profile {
                    accept(workbench, result, window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn add_module_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut prompt = dialog(
            tr("Add a Module Source", "Добавление источника"),
            tr(
                "Enter an absolute path or HTTPS URL to a .jdemod.json file. Verify the public key with the publisher independently.",
                "Укажите полный путь или HTTPS-ссылку на файл .jdemod.json. Сверьте открытый ключ с издателем по независимому каналу.",
            ),
            tr("Add", "Добавить"),
        );
        prompt.inputs = vec![
            input(tr("Path or HTTPS URL", "Путь или ссылка HTTPS"), ""),
            input(
                tr(
                    "Public key · 64 hex digits",
                    "Открытый ключ · 64 шестнадцатеричные цифры",
                ),
                "",
            ),
        ];
        self.module_dialog(
            prompt,
            |w, reply, window, cx| {
                let [source, key] = reply.values.as_slice() else {
                    return;
                };
                let (source, key) = (source.trim().to_owned(), key.trim().to_owned());
                w.change_modules(
                    move |manager| manager.add_catalog(&source, &key),
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn remove_module_source(
        &mut self,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prompt = dialog(
            tr("Remove This Source?", "Удалить источник?"),
            format!(
                "{source}\n{}",
                tr(
                    "Installed modules will stay in this profile.",
                    "Установленные модули останутся в этом профиле."
                )
            ),
            tr("Remove", "Удалить"),
        );
        self.module_dialog(
            prompt,
            move |w, _, window, cx| {
                w.change_modules(move |manager| manager.remove_catalog(&source), window, cx);
            },
            window,
            cx,
        );
    }

    pub(super) fn review_module(
        &mut self,
        entry: Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let manifest = &entry.manifest;
        let current = self
            .modules
            .installed
            .iter()
            .find(|module| module.manifest.id == manifest.id);
        let name = manifest.name.get(crate::nls::is_russian());
        let title = match current {
            Some(module) => format!(
                "{name} · {} → {}",
                module.manifest.version, manifest.version
            ),
            None => format!("{name} · {}", manifest.version),
        };
        let open = current.is_none()
            && manager::can_open_builtin(manifest, &entry.public_key, manager::orbit_key());
        let accept = if open {
            format!("{} {name}", tr("Install and Open", "Установить и открыть"))
        } else if current.is_some() {
            tr("Approve and Update", "Разрешить и обновить").to_owned()
        } else {
            tr("Approve and Install", "Разрешить и установить").to_owned()
        };
        let prompt = dialog(
            title,
            package_detail(manifest, &entry.public_key, Some(entry.size)),
            &accept,
        );
        let id = manifest.id.clone();
        let context = ModuleContext::capture(self);
        self.module_dialog(
            prompt,
            move |w, _, window, cx| {
                if !context.matches(w)
                    || (open && w.modules.installed.iter().any(|m| m.manifest.id == id))
                {
                    return;
                }
                w.module_job(
                    Some((tr("Installing module…", "Установка модуля…").into(), false)),
                    move |manager, cancel, _| {
                        let package =
                            manager.install(&entry, &entry.manifest.permissions, cancel)?;
                        let sources = if open { None } else { Some(manager.sources()?) };
                        Ok((package, manager.installed()?, sources))
                    },
                    move |w, (package, installed, sources), window, cx| {
                        let resume = context.matches(w);
                        w.replace_modules(installed, window, cx);
                        if !resume {
                            return;
                        }
                        if let Some(sources) = sources {
                            w.module_home(sources, window, cx);
                        } else if package.enabled
                            && package.previous.is_none()
                            && w.modules.installed.contains(&package)
                        {
                            w.run_module(&id, "open", serde_json::json!({}), window, cx);
                        } else {
                            w.notify_warning(super::errors::describe("unknown_module"));
                        }
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn module_info(
        &mut self,
        module: Installed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut prompt = dialog(
            module.manifest.name.get(crate::nls::is_russian()),
            package_detail(&module.manifest, &module.public_key, None),
            tr("Back", "Назад"),
        );
        prompt.buttons.truncate(1);
        prompt.cancel = Some(0);
        let reply = self.show_custom_dialog(prompt, cx);
        let profile = self.modules.profile;
        cx.spawn_in(window, async move |workbench, cx| {
            if reply.await.is_ok() {
                let _ = workbench.update_in(cx, |w, window, cx| {
                    if profile == w.modules.profile {
                        w.module_actions(&module.manifest.id, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn rollback_module(
        &mut self,
        module: Installed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(previous) = module.previous else {
            return;
        };
        let prompt = dialog(
            format!(
                "{} · {} → {}",
                previous.name.get(crate::nls::is_russian()),
                module.manifest.version,
                previous.version
            ),
            package_detail(&previous, &module.public_key, None),
            tr("Approve and Roll Back", "Разрешить и вернуть"),
        );
        self.module_dialog(
            prompt,
            move |w, _, window, cx| {
                w.change_modules(
                    move |manager| {
                        manager
                            .rollback(&previous.id, &previous.permissions)
                            .map(|_| ())
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn uninstall_module(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut prompt = dialog(
            format!("{} · {id}", tr("Uninstall Module?", "Удалить модуль?")),
            tr(
                "Keep settings and connections for a future installation or permanently erase the module’s data.",
                "Сохраните настройки и подключения для повторной установки либо удалите все данные модуля навсегда.",
            ),
            tr("Erase Data", "Стереть данные"),
        );
        prompt
            .buttons
            .push(button(tr("Keep Data", "Сохранить данные")));
        self.module_dialog(
            prompt,
            move |w, reply, window, cx| {
                w.change_modules(
                    move |manager| manager.remove(&id, reply.button == 0),
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn edit_module_setting(
        &mut self,
        id: String,
        setting: Setting,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut prompt = dialog(
            setting.title.get(crate::nls::is_russian()),
            format!(
                "{} · {}\n{}",
                tr("Default", "По умолчанию"),
                setting.default,
                tr(
                    "Settings are stored as plain text. Do not enter credentials.",
                    "Настройки хранятся открытым текстом. Не вводите пароли и токены."
                )
            ),
            tr("Reset", "Сбросить"),
        );
        // The macOS dialog reverses the order. Enter in a text field chooses
        // the first visible non-cancel action, which must save, never reset.
        if let Some(enabled) = value.as_bool() {
            prompt.buttons.push(button(if enabled {
                tr("Disable", "Отключить")
            } else {
                tr("Enable", "Включить")
            }));
        } else {
            prompt.buttons.push(button(tr("Save", "Сохранить")));
            let raw = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            prompt.inputs.push(input(&setting.id, &raw));
        }
        self.module_dialog(
            prompt,
            move |w, reply, window, cx| {
                let next = if reply.button == 0 {
                    Value::Null
                } else if let Some(enabled) = value.as_bool() {
                    Value::Bool(!enabled)
                } else if let Some(next) = reply
                    .values
                    .first()
                    .and_then(|raw| setting_value(&setting.default, raw))
                {
                    next
                } else {
                    w.notify_error(tr("Enter a valid number.", "Введите корректное число."));
                    cx.notify();
                    return;
                };
                w.save_module_setting(id, setting, next, window, cx);
            },
            window,
            cx,
        );
    }
}
