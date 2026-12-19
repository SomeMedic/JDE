//! Optional native modules belong to the current user profile. Load only their
//! declarations on startup, never the executable or a remote catalog.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use ::jde_modules::{Command, Event, Installed, Manager};
use futures::{StreamExt, channel::mpsc};
use gpui::{Context, Window};
use serde_json::Value;

use super::Workbench;
use crate::{
    command_palette::MenuItem,
    commands::{Outcome, Registration},
    contextkey::Expr,
    keybindings::{Item, parse_keybinding},
    notifications::{Action, Notification, Progress, Run, Severity},
};

mod errors;
mod interactive;
mod manager;
mod panel;
mod prompt;
mod rail;
mod review;
#[cfg(test)]
mod tests;

fn tr(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

#[derive(Default)]
pub(super) struct State {
    installed: Vec<Installed>,
    // Indices into this inventory, rebuilt only on profile, package or pin changes.
    pinned: Vec<usize>,
    registrations: Vec<(String, Registration)>,
    // Each profile switch invalidates any outstanding prompts. The inventory
    // counter also prevents startup reads from undoing a later mutation.
    profile: u64,
    inventory: u64,
    pending_trust: Option<ModuleContext>,
    running: Option<Running>,
    view: Option<interactive::View>,
}

// An explicit user gesture belongs to the project and module inventory it
// started in. Never carry it over to a replacement package or another profile.
struct ModuleContext {
    profile: u64,
    inventory: u64,
    workspace: Option<config::workspace::Workspace>,
}

impl ModuleContext {
    fn capture(w: &Workbench) -> Self {
        Self {
            profile: w.modules.profile,
            inventory: w.modules.inventory,
            workspace: w.workspace().cloned(),
        }
    }

    fn matches(&self, w: &Workbench) -> bool {
        self.profile == w.modules.profile
            && self.inventory == w.modules.inventory
            && self.workspace.as_ref() == w.workspace()
    }
}

struct Running {
    cancel: Arc<AtomicBool>,
    notification: Option<u64>,
    invocation: bool,
    prompt: Option<prompt::Pending>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

const PREFIX: &str = "jde.module.";
const MANAGE: &str = "jde.modules.manage";
const CANCEL: &str = "jde.modules.cancel";

impl State {
    fn commands(&self) -> impl Iterator<Item = (String, &Installed, &Command)> {
        self.installed
            .iter()
            .filter(|module| module.enabled)
            .flat_map(|module| {
                module.manifest.commands.iter().map(move |command| {
                    (
                        format!("{PREFIX}{}:{}", module.manifest.id, command.id),
                        module,
                        command,
                    )
                })
            })
    }

    pub(super) fn with_commands(&self, mut menu: Vec<MenuItem>) -> Vec<MenuItem> {
        menu.retain(|entry| {
            !(entry.id.starts_with(PREFIX)
                || entry.id.starts_with("jde.modules.") && entry.source.is_some())
        });
        if self.registrations.is_empty() {
            return menu;
        }
        let ru = crate::nls::is_russian();
        menu.extend(self.commands().map(|(id, module, command)| MenuItem {
            id,
            title: command.title.get(ru).into(),
            category: Some(format!("JDE · {}", module.manifest.name.get(ru))),
            description: Some(module.manifest.description.get(ru).into()),
            when: None,
            precondition: None,
            source: None,
        }));
        menu
    }

    pub(super) fn with_shortcuts(&self, mut defaults: Vec<Item>) -> Vec<Item> {
        defaults.retain(|item| {
            !item.command.starts_with(PREFIX) && !item.command.starts_with("jde.modules.")
        });
        if self.registrations.is_empty() {
            return defaults;
        }
        // The resolver prefers the last applicable binding. Preserve existing
        // JDE and user shortcuts when a module suggests a conflicting key.
        let mut shortcuts = self
            .commands()
            .filter_map(|(id, _, command)| {
                let keys = parse_keybinding(command.shortcut.as_deref()?);
                Some(Item::new(
                    keys,
                    &id,
                    None,
                    Expr::deserialize("!inQuickInput && !isInEmbeddedEditor"),
                    true,
                ))
            })
            .collect::<Vec<_>>();
        shortcuts.extend(defaults);
        shortcuts
    }
}

impl Workbench {
    pub(super) fn register_module_commands(&mut self) {
        self.commands.register(MANAGE, |workbench, _, window, cx| {
            workbench.open_modules(window, cx);
            Outcome::done()
        });
        self.commands.register(CANCEL, |workbench, _, window, cx| {
            workbench.modules.pending_trust = None;
            if let Some(job) = &workbench.modules.running {
                job.cancel.store(true, Ordering::Release);
            }
            workbench.dismiss_module_prompt(window, cx);
            cx.notify();
            Outcome::done()
        });
    }

    fn module_manager(&self) -> Option<Manager> {
        let root = self
            .user_data_profiles
            .state
            .as_ref()?
            .current
            .location
            .join("modules");
        Some(Manager::new(root, env!("CARGO_PKG_VERSION").into()))
    }

    pub(super) fn cancel_module_invocation(&self) {
        if let Some(job) = &self.modules.running
            && job.invocation
        {
            job.cancel.store(true, Ordering::Release);
        }
    }

    pub(super) fn clear_module_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modules.profile += 1;
        self.modules.pending_trust = None;
        if self.modules.view.take().is_some() {
            self.close_module_panel(window, cx);
        }
        self.dismiss_module_prompt(window, cx);
        if let Some(notification) = self.modules.running.take().and_then(|job| job.notification) {
            self.close_notification(notification, window, cx);
        }
        self.replace_modules(Vec::new(), window, cx);
    }

    pub(super) fn load_module_profile(&mut self, cx: &mut Context<Self>) {
        let Some(manager) = self.module_manager() else {
            return;
        };
        self.modules.inventory += 1;
        let inventory = self.modules.inventory;
        cx.spawn(async move |workbench, cx| {
            let installed = cx
                .background_executor()
                .spawn(async move { manager.installed() })
                .await;
            let _ = workbench.update(cx, |workbench, cx| {
                if inventory == workbench.modules.inventory
                    && let Ok(installed) = installed
                    && !installed.is_empty()
                {
                    workbench.bind_modules(installed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn replace_modules(
        &mut self,
        installed: Vec<Installed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.module_menu_open() {
            self.hide_context_menu(window, cx);
        }
        self.modules.inventory += 1;
        let closed: Vec<_> = self
            .modules
            .installed
            .iter()
            .filter(|old| {
                old.enabled
                    && !installed.iter().any(|new| {
                        new.enabled
                            && new.manifest == old.manifest
                            && new.public_key == old.public_key
                    })
            })
            .map(|old| old.manifest.id.clone())
            .collect();
        for id in closed {
            self.close_module_results(&id, window, cx);
        }
        if self.modules.installed != installed {
            self.bind_modules(installed);
        }
        cx.notify();
    }

    fn bind_modules(&mut self, installed: Vec<Installed>) {
        let had_commands = !self.modules.registrations.is_empty();
        for (id, registration) in self.modules.registrations.drain(..) {
            self.commands.dispose(&id, registration);
        }
        self.modules.installed = installed;
        self.restore_module_pins();
        self.modules.registrations = self
            .modules
            .commands()
            .map(|(id, _, _)| {
                // The palette and the resolver need registered ids, but extension
                // RPC, command links, tasks and runCommands have no user gesture.
                let registration = self.commands.register(id.clone(), |_, _, _, _| {
                    Outcome::error(tr("Run this module from JDE.", "Запустите модуль из JDE."))
                });
                (id, registration)
            })
            .collect();
        if had_commands || !self.modules.registrations.is_empty() {
            let menu = std::mem::take(&mut self.quick_access.menu);
            self.set_command_palette_menu(menu);
            self.rebuild_resolver();
        }
    }

    pub(super) fn pick_module_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((module, command)) = id.strip_prefix(PREFIX).and_then(|id| id.split_once(':'))
        else {
            return false;
        };
        self.run_module(module, command, serde_json::json!({}), window, cx);
        true
    }

    /// All file, network and child-process work happens off the foreground
    /// executor. Never queue a second invocation or replay a failed one.
    fn module_job<T: Send + 'static>(
        &mut self,
        progress: Option<(String, bool)>,
        work: impl FnOnce(Manager, &AtomicBool, &mut dyn FnMut(Event)) -> Result<T, String>
        + Send
        + 'static,
        finish: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(manager) = self.module_manager() else {
            self.notify_warning(tr(
                "The profile is still loading.",
                "Профиль ещё загружается.",
            ));
            cx.notify();
            return;
        };
        if self.modules.running.is_some() {
            self.notify_warning(tr("Another module operation is running. Use Cancel Module Operation to stop it.", "Выполняется другая операция. Чтобы остановить её, выберите «Отменить операцию модуля»."));
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let invocation = progress.as_ref().is_some_and(|(_, invocation)| *invocation);
        let notification = progress.as_ref().and_then(|(label, _)| {
            let mut notice = Notification::new(Severity::Info, label);
            notice.progress = Some(Progress {
                infinite: true,
                ..Default::default()
            });
            notice.primary.push(Action {
                id: CANCEL.into(),
                label: tr("Cancel", "Отмена").into(),
                run: Run::Command(CANCEL.into(), vec![]),
            });
            self.notify(notice)
        });
        self.modules.running = Some(Running {
            cancel: cancel.clone(),
            notification,
            invocation,
            prompt: None,
        });
        let profile = self.modules.profile;
        cx.notify();
        cx.spawn_in(window, async move |workbench, cx| {
            let (mut sender, mut events) = mpsc::channel(8);
            let worker = cancel.clone();
            let task = cx.background_executor().spawn(async move {
                work(manager, &worker, &mut |event| {
                    // A fresh sender reserves one slot for a prompt even when
                    // progress events have saturated their bounded queue.
                    if !matches!(event, Event::Progress { .. }) {
                        let _ = sender.clone().try_send(event);
                    } else {
                        let _ = sender.try_send(event);
                    }
                })
            });
            while let Some(event) = events.next().await {
                let Some((label, _)) = &progress else {
                    continue;
                };
                let _ = workbench.update_in(cx, |workbench, window, cx| {
                    if profile != workbench.modules.profile || cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let Event::Progress { percent, message } = event else {
                        workbench.module_ui_event(event, window, cx);
                        return;
                    };
                    if let Some(item) =
                        notification.and_then(|key| workbench.notifications.model.item_mut(key))
                    {
                        item.progress = Some(Progress {
                            total: Some(100.),
                            worked: Some(f64::from(percent.min(100))),
                            infinite: false,
                        });
                        item.update_message(&format!("{label} · {message}"));
                        cx.notify();
                    }
                });
            }
            let result = task.await;
            let _ = workbench.update_in(cx, |workbench, window, cx| {
                if workbench.modules.profile != profile {
                    return;
                }
                let cancelled = cancel.load(Ordering::Acquire);
                workbench.dismiss_module_prompt(window, cx);
                let interactive = workbench.modules.view.take();
                if interactive.is_some() {
                    workbench.close_module_panel(window, cx);
                }
                let notification = workbench
                    .modules
                    .running
                    .take()
                    .and_then(|job| job.notification);
                if let Some(key) = notification {
                    workbench.close_notification(key, window, cx);
                }
                if let Some(view) = interactive
                    && (view.closed || result.is_ok())
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(value) if !cancelled => finish(workbench, value, window, cx),
                    _ if cancelled => {
                        // Cancellation may race a successful package commit. Reconcile
                        // the inventory without showing a picker or starting code.
                        if !invocation && result.is_ok() {
                            workbench.load_module_profile(cx);
                        }
                        workbench.notify(Notification::new(
                            Severity::Info,
                            tr("Module operation cancelled.", "Операция модуля отменена."),
                        ));
                    }
                    Err(error) if invocation => {
                        let mut message = errors::describe(&error);
                        if matches!(
                            error.as_str(),
                            "module_exited" | "module_timeout" | "watchdog_failed"
                        ) {
                            message.push_str(tr(
                                " Run the command again to start a new process.",
                                " Запустите команду ещё раз, чтобы открыть новый процесс.",
                            ));
                        }
                        let mut notice = Notification::new(Severity::Error, message);
                        notice.primary.push(Action {
                            id: MANAGE.into(),
                            label: tr("Manage Modules", "Управление модулями").into(),
                            run: Run::Command(MANAGE.into(), vec![]),
                        });
                        workbench.notify(notice);
                    }
                    Err(error) => workbench.notify_error(errors::describe(&error)),
                    Ok(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn run_module(
        &mut self,
        module: &str,
        command: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(installed) = self
            .modules
            .installed
            .iter()
            .find(|item| item.enabled && item.manifest.id == module)
        else {
            return;
        };
        let Some(command) = installed
            .manifest
            .commands
            .iter()
            .find(|item| item.id == command)
            .cloned()
        else {
            return;
        };
        let ru = crate::nls::is_russian();
        let title = format!(
            "{} · {}",
            installed.manifest.name.get(ru),
            command.title.get(ru)
        );
        let project = self
            .workspace()
            .and_then(|ws| ws.folders.first())
            .and_then(|folder| folder.local_path())
            .map(ToOwned::to_owned);
        let trusted = self.workspace_trust.is_trusted();
        // Keep the runtime check too. A profile or its trust can change before launch.
        if project.is_some()
            && !trusted
            && installed.manifest.permissions.iter().any(|permission| {
                use ::jde_modules::Permission;
                matches!(
                    permission,
                    Permission::Interactive | Permission::LoopbackListener | Permission::Outbound
                )
            })
        {
            if self.modules.pending_trust.is_some() || self.modules.running.is_some() {
                return;
            }
            let profile = self.modules.profile;
            let module = module.to_owned();
            let dialogs = self.dialogs.len();
            let custom = self
                .workspace()
                .filter(|_| command.id == "open" && rail::is_orbit(installed))
                .map(review::orbit_trust_dialog);
            let Outcome::Pending(answer) = self.request_workspace_trust_if(
                &Value::Null,
                custom,
                move |w| {
                    profile == w.modules.profile
                        && w.modules
                            .pending_trust
                            .as_ref()
                            .is_some_and(|context| context.matches(w))
                },
                window,
                cx,
            ) else {
                return;
            };
            // A shared startup request already owns its own focus policy.
            if self.dialogs.len() > dialogs {
                self.guard_destructive_choice(0);
            }
            self.modules.pending_trust = Some(ModuleContext::capture(self));
            cx.spawn_in(window, async move |workbench, cx| {
                let approved = matches!(answer.await, Ok(Ok(Value::Bool(true))));
                let _ = workbench.update_in(cx, |w, window, cx| {
                    if profile != w.modules.profile {
                        return;
                    }
                    let Some(context) = w.modules.pending_trust.take() else {
                        return;
                    };
                    if approved && context.matches(w) && w.workspace_trust.is_trusted() {
                        w.run_module(&module, &command.id, args, window, cx);
                    }
                });
            })
            .detach();
            return;
        }
        if command.id == "open"
            && rail::is_orbit(installed)
            && self
                .modules
                .view
                .as_ref()
                .is_some_and(|view| view.orbit && !view.closed)
            && let Some(panel) = self
                .webview_panels
                .panels
                .iter()
                .find(|p| crate::webview::is_module_panel(&p.handle))
        {
            self.reveal_webview_panel(&panel.handle.clone(), &Value::Null, window, cx);
            return;
        }
        let id = module.to_owned();
        let args = if installed
            .manifest
            .permissions
            .contains(&::jde_modules::Permission::Interactive)
        {
            serde_json::json!({"input":args, "profile":self.user_data_profiles.state.as_ref().map(|s|&s.current.name)})
        } else {
            args
        };
        let worker_id = id.clone();
        let action = command.id.clone();
        self.module_job(
            Some((title.clone(), true)),
            move |manager, cancel, events| {
                manager.invoke(
                    &worker_id,
                    &action,
                    args,
                    project.as_deref(),
                    trusted,
                    ru,
                    cancel,
                    events,
                )
            },
            move |workbench, result, window, cx| {
                workbench.show_module_result(
                    &id,
                    &command.id,
                    title,
                    command.surface,
                    result,
                    window,
                    cx,
                )
            },
            window,
            cx,
        );
    }
}
