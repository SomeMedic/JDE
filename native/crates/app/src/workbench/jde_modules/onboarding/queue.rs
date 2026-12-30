//! Opening a folder replaces the Station window. Persist the selection in the
//! active profile, never a publisher decision or permission to run a package.
use super::super::{ModuleContext, manager, review};
use super::{EXTENSIONS, IDS, Workbench, generate_uuid, tr};
use crate::{
    commands::Outcome,
    extension_enablement::EnablementState,
    extensions_model::Extension,
    notifications::{Notification, Severity},
};
use futures::channel::oneshot;
use gpui::{Context, Window};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const KEY: &str = "jde.studio.setup.v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    #[default]
    Pending,
    Ready,
    Restart,
    Disabled,
    Skipped,
}

fn extension_status(local: &[Extension], id: &str) -> Status {
    match local.iter().find(|e| {
        e.local
            .as_ref()
            .is_some_and(|s| s.id.eq_ignore_ascii_case(id))
    }) {
        None => Status::Pending,
        Some(e) if !e.enablement.is_enabled() => Status::Disabled,
        Some(e) if e.restart_required => Status::Restart,
        Some(_) => Status::Ready,
    }
}

fn module_status(w: &Workbench, id: &str) -> Status {
    match w.modules.installed.iter().find(|m| m.manifest.id == id) {
        None => Status::Pending,
        Some(m) if !m.enabled => Status::Disabled,
        Some(_) => Status::Ready,
    }
}

pub(super) fn tool_states(w: &Workbench) -> Value {
    let local = w.local_extensions();
    json!({
        "extensions": EXTENSIONS.map(|id| extension_status(&local, id)),
        "modules": module_states(w),
    })
}

pub(super) fn module_states(w: &Workbench) -> Value {
    json!(IDS.map(|id| module_status(w, id)))
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    profile: String,
    ticket: String,
    items: Vec<(String, Status)>,
}

fn profile_id(w: &Workbench) -> &str {
    w.user_data_profiles
        .state
        .as_ref()
        .map_or("", |state| &state.current.id)
}

impl Plan {
    fn load(w: &Workbench) -> Option<Self> {
        let storage = w.profile_storage.lock().unwrap();
        let data = storage.get(KEY)?;
        if data.len() > 4096 {
            return None;
        }
        let plan: Self = serde_json::from_str(data).ok()?;
        let valid = plan.profile == profile_id(w)
            && plan.ticket.len() == 36
            && !plan.items.is_empty()
            && plan.items.len() <= EXTENSIONS.len() + IDS.len()
            && plan.items.iter().enumerate().all(|(i, (id, _))| {
                (EXTENSIONS.contains(&id.as_str()) || IDS.contains(&id.as_str()))
                    && !plan.items[..i].iter().any(|(other, _)| id == other)
            });
        valid.then_some(plan)
    }

    fn store(&self, w: &Workbench) {
        w.profile_storage
            .lock()
            .unwrap()
            .set(KEY, json!(self).to_string());
    }

    fn summary(&self) -> String {
        let mut lines = vec![];
        for (status, title) in [
            (Status::Ready, tr("Enabled", "Включено")),
            (Status::Restart, tr("Restart required", "После перезапуска")),
            (
                Status::Disabled,
                tr("Still disabled", "Оставлено выключенным"),
            ),
            (
                Status::Skipped,
                tr("Skipped or not installed", "Пропущено или не установлено"),
            ),
            (
                Status::Pending,
                tr("Waiting for review", "Ожидает подтверждения"),
            ),
        ] {
            let names: Vec<_> = self
                .items
                .iter()
                .filter(|(_, s)| *s == status)
                .map(|(id, _)| manager::builtin_name(id).unwrap_or(id))
                .collect();
            if !names.is_empty() {
                lines.push(format!("{title} — {}", names.join(", ")));
            }
        }
        lines.join(". ")
    }

    fn finish(self, w: &mut Workbench, cx: &mut Context<Workbench>) {
        w.profile_storage.lock().unwrap().delete(KEY);
        let severity = if self.items.iter().all(|(_, s)| *s == Status::Ready) {
            Severity::Info
        } else {
            Severity::Warning
        };
        w.notify(Notification::new(
            severity,
            format!(
                "{} {}",
                tr("Setup results.", "Итоги настройки."),
                self.summary()
            ),
        ));
        cx.notify();
    }

    fn pending_extensions(&self, w: &Workbench) -> Vec<Extension> {
        if self
            .items
            .iter()
            .any(|(id, status)| *status == Status::Pending && EXTENSIONS.contains(&id.as_str()))
        {
            w.local_extensions()
        } else {
            Vec::new()
        }
    }

    // Only reconcile pending items. In particular a declined enablement or
    // installation is final, even when another window continues this plan.
    fn reconcile(&mut self, w: &Workbench, local: &[Extension]) {
        for (id, status) in &mut self.items {
            if *status != Status::Pending {
                continue;
            }
            let actual = if IDS.contains(&id.as_str()) {
                module_status(w, id)
            } else {
                extension_status(local, id)
            };
            if matches!(actual, Status::Ready | Status::Restart) {
                *status = actual;
            }
        }
    }

    fn offer(mut self, w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
        self.reconcile(w, &self.pending_extensions(w));
        if !self.items.iter().any(|(_, s)| *s == Status::Pending) {
            self.finish(w, cx);
            return;
        }
        self.store(w);
        let generation = (w.user_data_profiles.generation, w.modules.profile);
        let reply = w.prompt_notification(
            Severity::Warning,
            format!(
                "{} {}",
                tr("Setup paused.", "Настройка приостановлена."),
                self.summary()
            ),
            &[
                tr("Continue setup", "Продолжить настройку"),
                tr("Discard", "Отменить"),
            ],
        );
        cx.notify();
        cx.spawn_in(window, async move |w, cx| {
            let Ok(Ok(Value::Number(choice))) = reply.await else {
                return;
            };
            let _ = w.update_in(cx, |w, window, cx| {
                if generation != (w.user_data_profiles.generation, w.modules.profile)
                    || Plan::load(w).as_ref() != Some(&self)
                {
                    return;
                }
                match choice.as_u64() {
                    Some(0) => self.start(w, window, cx),
                    Some(1) => {
                        for (_, status) in &mut self.items {
                            if *status == Status::Pending {
                                *status = Status::Skipped;
                            }
                        }
                        self.finish(w, cx);
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn start(mut self, w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
        self.ticket = generate_uuid();
        let generation = (w.user_data_profiles.generation, w.modules.profile);
        let station = w.on_station();
        let current = move |w: &Workbench, plan: &Self| {
            generation == (w.user_data_profiles.generation, w.modules.profile)
                && Plan::load(w).is_some_and(|saved| saved.ticket == plan.ticket)
        };
        let local = self.pending_extensions(w);
        self.reconcile(w, &local);
        self.store(w);
        let missing: Vec<_> = self
            .items
            .iter()
            .filter(|(id, s)| {
                *s == Status::Pending
                    && EXTENSIONS.contains(&id.as_str())
                    && extension_status(&local, id) == Status::Pending
            })
            .map(|(id, _)| id.clone())
            .collect();
        let gallery = (!missing.is_empty())
            .then(|| w.install_gallery_extensions(missing.clone(), window, cx));
        cx.spawn_in(window, async move |w, cx| {
            if let Some(task) = gallery {
                let _ = task.await;
                let Ok(true) = w.update(cx, |w, _| {
                    if !current(w, &self) {
                        return false;
                    }
                    let local = self.pending_extensions(w);
                    self.reconcile(w, &local);
                    for (id, status) in &mut self.items {
                        if missing.contains(id) && extension_status(&local, id) == Status::Pending {
                            *status = Status::Skipped;
                        }
                    }
                    self.store(w);
                    true
                }) else {
                    return;
                };
            }

            // One explicit review at a time. Neither resume nor selecting a
            // tool grants permission to enable it or run a module.
            for index in 0..self.items.len() {
                if self.items[index].1 != Status::Pending {
                    continue;
                }
                let Ok(Some(reply)) = w.update_in(cx, |w, window, cx| {
                    if !current(w, &self) || w.on_station() != station {
                        return None;
                    }
                    let id = self.items[index].0.as_str();
                    let (tx, rx) = oneshot::channel();
                    if let Some(&id) = IDS.iter().find(|&&candidate| candidate == id) {
                        match module_status(w, id) {
                            Status::Pending => w.install_builtin_then(id, Some(tx), window, cx),
                            Status::Disabled => enable_module(w, id, tx, window, cx),
                            _ => {}
                        }
                    } else {
                        enable_extension(w, id, tx, window, cx);
                    }
                    Some(rx)
                }) else {
                    break;
                };
                let _ = reply.await;
                let Ok(true) = w.update(cx, |w, _| {
                    if !current(w, &self) {
                        return false;
                    }
                    let local = self.pending_extensions(w);
                    self.reconcile(w, &local);
                    if self.items[index].1 == Status::Pending && w.on_station() == station {
                        let (id, status) = &mut self.items[index];
                        *status = if module_status(w, id) == Status::Disabled
                            || extension_status(&local, id) == Status::Disabled
                        {
                            Status::Disabled
                        } else {
                            Status::Skipped
                        };
                    }
                    self.store(w);
                    true
                }) else {
                    return;
                };
            }
            let _ = w.update_in(cx, |w, window, cx| {
                if current(w, &self) {
                    self.offer(w, window, cx);
                }
            });
        })
        .detach();
    }
}

pub(super) fn install_setup_tools(
    w: &mut Workbench,
    extensions: Vec<usize>,
    modules: Vec<usize>,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    if extensions.is_empty() && modules.is_empty() {
        return;
    }
    let items = extensions
        .into_iter()
        .map(|i| EXTENSIONS[i])
        .chain(modules.into_iter().map(|i| IDS[i]))
        .map(|id| (id.to_owned(), Status::Pending))
        .collect();
    Plan {
        profile: profile_id(w).to_owned(),
        ticket: String::new(),
        items,
    }
    .start(w, window, cx);
}

impl Workbench {
    pub(crate) fn offer_setup_resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = Plan::load(self) else { return };
        // Loading a profile and restoring its window race. A disabled package
        // must never look absent and be offered for installation a second time.
        let pending_module = plan
            .items
            .iter()
            .any(|(id, status)| *status == Status::Pending && IDS.contains(&id.as_str()));
        let Some(manager) = self
            .module_manager()
            .filter(|_| pending_module && self.modules.installed.is_empty())
        else {
            plan.offer(self, window, cx);
            return;
        };
        let generation = (self.user_data_profiles.generation, self.modules.profile);
        let inventory = self.modules.inventory;
        cx.spawn_in(window, async move |w, cx| {
            let installed = cx
                .background_executor()
                .spawn(async move { manager.installed() })
                .await;
            let _ = w.update_in(cx, |w, window, cx| {
                if generation != (w.user_data_profiles.generation, w.modules.profile)
                    || Plan::load(w).as_ref() != Some(&plan)
                {
                    return;
                }
                if inventory == w.modules.inventory
                    && let Ok(installed) = installed
                    && !installed.is_empty()
                {
                    w.replace_modules(installed, window, cx);
                }
                plan.offer(w, window, cx);
            });
        })
        .detach();
    }
}

fn enable_module(
    w: &mut Workbench,
    id: &'static str,
    done: oneshot::Sender<()>,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    let Some(package) = w
        .modules
        .installed
        .iter()
        .find(|m| m.manifest.id == id)
        .cloned()
    else {
        return;
    };
    if !manager::can_open_builtin(&package.manifest, &package.public_key, manager::orbit_key()) {
        return;
    }
    let title = format!(
        "{} · {}",
        manager::builtin_name(id).unwrap_or(id),
        tr("Disabled", "Выключен")
    );
    let detail = review::package_detail(&package.manifest, &package.public_key, None);
    let dialog = review::dialog(title, detail, tr("Enable module", "Включить модуль"));
    let context = ModuleContext::capture(w);
    let generation = w.user_data_profiles.generation;
    w.module_dialog(
        dialog,
        move |w, _, window, cx| {
            if !context.matches(w)
                || w.user_data_profiles.generation != generation
                || !w.modules.installed.contains(&package)
            {
                return;
            }
            w.module_job(
                None,
                move |manager, cancel, _| {
                    if !manager.installed()?.contains(&package)
                        || cancel.load(std::sync::atomic::Ordering::Acquire)
                    {
                        return Err("unknown_module".into());
                    }
                    manager.set_enabled(id, true)?;
                    manager.installed()
                },
                move |w, installed, window, cx| {
                    w.replace_modules(installed, window, cx);
                    let _ = done.send(());
                },
                window,
                cx,
            );
        },
        window,
        cx,
    );
}

fn enable_extension(
    w: &mut Workbench,
    id: &str,
    done: oneshot::Sender<()>,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    let Some(ext) = w.local_extensions().into_iter().find(|e| {
        e.local
            .as_ref()
            .is_some_and(|s| s.id.eq_ignore_ascii_case(id))
    }) else {
        return;
    };
    let state = match ext.enablement {
        EnablementState::DisabledGlobally => EnablementState::EnabledGlobally,
        EnablementState::DisabledWorkspace => EnablementState::EnabledWorkspace,
        _ => return,
    };
    if !w.can_change_enablement(id) {
        return;
    }
    let id = id.to_owned();
    let message = format!("{id} · {}", tr("Disabled", "Выключено"));
    let detail = if state == EnablementState::EnabledWorkspace {
        tr(
            "Enable this extension in this workspace?",
            "Включить расширение в этой рабочей области?",
        )
    } else {
        tr(
            "Enable this extension in this profile?",
            "Включить расширение в этом профиле?",
        )
    };
    let dialog = review::dialog(
        message,
        detail,
        tr("Enable extension", "Включить расширение"),
    );
    let workspace = w.workspace().cloned();
    let generation = w.user_data_profiles.generation;
    w.module_dialog(
        dialog,
        move |w, _, _, cx| {
            if workspace.as_ref() != w.workspace()
                || generation != w.user_data_profiles.generation
                || !w.local_extensions().iter().any(|current| {
                    current.identifier() == ext.identifier()
                        && current.version() == ext.version()
                        && current.local.as_ref().map(|e| &e.location)
                            == ext.local.as_ref().map(|e| &e.location)
                        && current.enablement == ext.enablement
                })
            {
                return;
            }
            match w.enable_setup_extension(id, state, cx) {
                Outcome::Ready(_) => drop(done),
                Outcome::Pending(pending) => cx
                    .spawn(async move |_, _| {
                        let _ = pending.await;
                        let _ = done.send(());
                    })
                    .detach(),
            }
        },
        window,
        cx,
    );
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
