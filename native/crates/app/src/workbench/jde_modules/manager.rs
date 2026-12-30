//! Reuse JDE's searchable, keyboard-accessible quick picks for every level.
//! Picking a package only opens its review. No executable runs during discovery.
use super::{Manager, Workbench, tr};
use crate::quick_input::{self, Item, Kind, QuickInput};
use ::jde_modules::{Entry, Manifest, Permission, Setting, Surface};
use gpui::{Context, Window};
use semver::Version;
use serde_json::Value;

type Pick = Box<dyn FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>)>;

// IDs are persistent storage keys. Names and wire aliases can differ from them.
// The first signed releases supporting the v1 handshake are listed here.
pub(super) struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub alias: &'static str,
    pub links_since: &'static str,
}

macro_rules! builtins {
    ($(($key:ident, $id:literal, $name:literal, $alias:literal, $links:literal)),+ $(,)?) => {
        $(pub(super) const $key: &str = $id;)+
        pub(super) const BUILTINS: &[Builtin] = &[
            $(Builtin {id: $key, name: $name, alias: $alias, links_since: $links},)+
        ];
    };
}

builtins! {
    (ORBIT, "jde.orbit", "Voyager", "voyager", "0.5.0"),
    (RELAY, "jde.relay", "Apollo", "apollo", "0.2.0"),
    (STRATA, "jde.strata", "Kepler", "kepler", "0.2.0"),
    (NEXUS, "jde.nexus", "Hubble", "hubble", "0.2.0"),
    (PIONEER, "jde.pioneer", "Pioneer", "pioneer", "0.2.0"),
    (BURAN, "jde.buran", "Buran", "buran", "0.2.0"),
    (MISSION, "jde.mission", "Mission", "mission", "0.2.0"),
    (HORIZON, "jde.horizon", "Horizon", "horizon", "0.2.0"),
    (CASSINI, "jde.cassini", "Cassini", "cassini", "0.2.0"),
}

pub(super) fn builtin(id: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|entry| entry.id == id)
}

pub(super) fn orbit_key() -> Option<&'static str> {
    option_env!("JDE_MODULE_PUBLIC_KEY")
        .map(str::trim)
        .filter(|key| !key.is_empty())
}

// Catalog entries have already been verified against the user's source pin.
// Builds with a bundled key require built-in modules to match that signer.
#[cfg(test)]
pub(super) fn can_open_orbit(manifest: &Manifest, publisher: &str, key: Option<&str>) -> bool {
    can_open_builtin(manifest, publisher, key) && manifest.id == ORBIT
}

pub(super) fn can_open_builtin(manifest: &Manifest, publisher: &str, key: Option<&str>) -> bool {
    // A user-pinned catalog alone cannot grant access to native viewer controls.
    // Unkeyed unit tests use in-memory module fixtures without a release key.
    if matches!(manifest.id.as_str(), HORIZON | CASSINI) && key.is_none() && !cfg!(test) {
        return false;
    }
    builtin(&manifest.id).is_some()
        && key.is_none_or(|key| key.eq_ignore_ascii_case(publisher))
        && manifest
            .commands
            .iter()
            .any(|c| c.id == "open" && c.surface == Surface::Tab)
        && manifest.permissions.contains(&Permission::Interactive)
        && (manifest.id != BURAN || manifest.permissions.contains(&Permission::Containers))
        && (manifest.id != HORIZON
            || (manifest.permissions.contains(&Permission::ReadProject)
                && manifest.permissions.contains(&Permission::Outbound)))
        && (manifest.id != CASSINI
            || (manifest.permissions.len() == 2
                && manifest.permissions.contains(&Permission::ReadDocuments)))
        && (manifest.id != MISSION
            || (manifest.permissions.contains(&Permission::ReadProject)
                && manifest.permissions.contains(&Permission::Git)))
}

pub(super) fn builtin_name(id: &str) -> Option<&'static str> {
    builtin(id).map(|entry| entry.name)
}

pub(super) fn supported(manifest: &Manifest) -> bool {
    ::jde_modules::package::compatible(manifest, env!("CARGO_PKG_VERSION")).is_ok()
}

// A signed package can predate the rename. Never rewrite its manifest on disk.
pub(super) fn builtin_display_name(manifest: &Manifest, publisher: &str) -> Option<&'static str> {
    if !can_open_builtin(manifest, publisher, orbit_key()) {
        return None;
    }
    builtin_name(&manifest.id)
}

pub(super) fn display_name<'a>(manifest: &'a Manifest, publisher: &str, ru: bool) -> &'a str {
    builtin_display_name(manifest, publisher).unwrap_or_else(|| manifest.name.get(ru))
}

pub(super) fn install_orbit_title() -> &'static str {
    tr("Install Voyager", "Установить Voyager")
}

pub(super) fn install_relay_title() -> &'static str {
    tr("Install Apollo", "Установить Apollo")
}

pub(super) fn install_strata_title() -> &'static str {
    tr("Install Kepler", "Установить Kepler")
}

pub(super) fn install_nexus_title() -> &'static str {
    tr("Install Hubble", "Установить Hubble")
}

pub(super) fn install_pioneer_title() -> &'static str {
    tr("Install Pioneer", "Установить Pioneer")
}

pub(super) fn install_buran_title() -> &'static str {
    tr("Install Buran", "Установить Buran")
}

pub(super) fn install_mission_title() -> &'static str {
    tr("Install Mission", "Установить Mission")
}

pub(super) fn install_horizon_title() -> &'static str {
    tr("Install Horizon", "Установить Horizon")
}

pub(super) fn install_cassini_title() -> &'static str {
    tr("Install Cassini", "Установить Cassini")
}

struct Row {
    item: Item,
    pick: Pick,
}

impl Row {
    fn new(
        icon: &str,
        label: impl Into<String>,
        pick: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) -> Self {
        Self {
            item: Item {
                icon: Some(icon.into()),
                label: label.into(),
                ..Default::default()
            },
            pick: Box::new(pick),
        }
    }

    fn description(mut self, text: impl Into<String>) -> Self {
        self.item.description = Some(text.into());
        self
    }

    fn detail(mut self, text: impl Into<String>) -> Self {
        self.item.detail = Some(text.into());
        self
    }

    fn back() -> Self {
        Row::new(
            "arrow-left",
            tr("Back to Modules", "К списку модулей"),
            Workbench::open_modules,
        )
    }
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

pub(super) fn newer(candidate: &str, installed: &str) -> bool {
    match (Version::parse(candidate), Version::parse(installed)) {
        (Ok(next), Ok(old)) => next.cmp_precedence(&old).is_gt(),
        _ => false,
    }
}

impl Workbench {
    pub(super) fn offers_orbit_install(&self) -> bool {
        self.offers_builtin_install(ORBIT)
    }

    pub(super) fn offers_relay_install(&self) -> bool {
        self.offers_builtin_install(RELAY)
    }

    pub(super) fn offers_strata_install(&self) -> bool {
        self.offers_builtin_install(STRATA)
    }

    pub(super) fn offers_nexus_install(&self) -> bool {
        self.offers_builtin_install(NEXUS)
    }

    pub(super) fn offers_pioneer_install(&self) -> bool {
        self.offers_builtin_install(PIONEER)
    }

    pub(super) fn offers_buran_install(&self) -> bool {
        self.offers_builtin_install(BURAN)
    }

    pub(super) fn offers_mission_install(&self) -> bool {
        self.offers_builtin_install(MISSION)
    }

    pub(super) fn offers_horizon_install(&self) -> bool {
        self.offers_builtin_install(HORIZON)
    }

    pub(super) fn offers_cassini_install(&self) -> bool {
        self.offers_builtin_install(CASSINI)
    }

    pub(super) fn offers_builtin_install(&self, id: &str) -> bool {
        orbit_key().is_some() && !self.modules.installed.iter().any(|m| m.manifest.id == id)
    }

    // Both the manager and rail require a direct user choice before the first
    // connection. Package bytes still wait for review_module's separate consent.
    pub(super) fn install_orbit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(ORBIT, window, cx);
    }

    pub(super) fn install_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(RELAY, window, cx);
    }

    pub(super) fn install_strata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(STRATA, window, cx);
    }

    pub(super) fn install_nexus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(NEXUS, window, cx);
    }

    pub(super) fn install_pioneer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(PIONEER, window, cx);
    }

    pub(super) fn install_buran(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(BURAN, window, cx);
    }

    pub(super) fn install_mission(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(MISSION, window, cx);
    }

    pub(super) fn install_horizon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(HORIZON, window, cx);
    }

    pub(super) fn install_cassini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install_builtin(CASSINI, window, cx);
    }

    pub(super) fn install_builtin(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.install_builtin_then(id, None, window, cx);
    }

    pub(super) fn install_builtin_then(
        &mut self,
        id: &'static str,
        complete: Option<futures::channel::oneshot::Sender<()>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = orbit_key().filter(|_| self.offers_builtin_install(id)) else {
            return;
        };
        let context = super::ModuleContext::capture(self);
        let Some(name) = builtin_name(id) else { return };
        self.module_job(
            Some((
                format!(
                    "{} {name}…",
                    tr("Checking the Release of", "Проверка выпуска")
                ),
                false,
            )),
            move |manager, cancel, _| {
                #[cfg(feature = "jde-preview")]
                if let Some(source) = if id == BURAN {
                    option_env!("JDE_PREVIEW_BURAN_INDEX")
                } else if id == HORIZON {
                    option_env!("JDE_PREVIEW_HORIZON_INDEX")
                } else if id == CASSINI {
                    option_env!("JDE_PREVIEW_CASSINI_INDEX")
                } else if id == MISSION {
                    option_env!("JDE_PREVIEW_MISSION_INDEX")
                } else if id == PIONEER {
                    option_env!("JDE_PREVIEW_PIONEER_INDEX")
                } else if id == NEXUS {
                    option_env!("JDE_PREVIEW_NEXUS_INDEX")
                } else if id == STRATA {
                    option_env!("JDE_PREVIEW_STRATA_INDEX")
                } else if id == RELAY {
                    option_env!("JDE_PREVIEW_RELAY_INDEX")
                } else {
                    option_env!("JDE_PREVIEW_ORBIT_INDEX")
                } {
                    // Like release catalogs, a local preview's index is added
                    // only on explicit Install. Never overwrite another pin.
                    if !std::path::Path::new(source).is_absolute() {
                        return Err("catalog_mismatch".into());
                    }
                    manager.add_catalog(source, key)?;
                    return manager
                        .pinned_local_catalog(source, key, cancel)?
                        .into_iter()
                        .find(|entry| {
                            entry.manifest.id == id
                                && can_open_builtin(&entry.manifest, &entry.public_key, Some(key))
                        })
                        .ok_or_else(|| "catalog_mismatch".into());
                }
                if id == BURAN {
                    manager.buran_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == HORIZON {
                    manager.horizon_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == CASSINI {
                    manager.cassini_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == MISSION {
                    manager.mission_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == PIONEER {
                    manager.pioneer_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == NEXUS {
                    manager.nexus_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == STRATA {
                    manager.strata_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else if id == RELAY {
                    manager.relay_release(env!("CARGO_PKG_VERSION"), key, cancel)
                } else {
                    manager.orbit_release(env!("CARGO_PKG_VERSION"), key, cancel)
                }
            },
            move |w, entry, window, cx| {
                if context.matches(w) && w.offers_builtin_install(id) {
                    w.review_module_then(entry, complete, window, cx);
                }
            },
            window,
            cx,
        );
    }

    fn pick_module_row(
        &mut self,
        title: String,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut picker = QuickInput::new(0, Kind::QuickPick);
        picker.title = Some(title);
        picker.placeholder =
            Some(tr("Search modules and actions", "Найти модуль или действие").into());
        picker.match_on_description = true;
        picker.match_on_detail = true;
        picker.sort_by_label = false;
        let (items, picks): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .enumerate()
            .map(|(index, mut row)| {
                row.item.handle = index as i64;
                (quick_input::Entry::Item(row.item), row.pick)
            })
            .unzip();
        picker.set_items(items);
        let picked = self.choose(picker, window, cx);
        let profile = self.modules.profile;
        cx.spawn_in(window, async move |workbench, cx| {
            let Ok(Ok(value)) = picked.await else { return };
            let Some(index) = value.as_u64() else { return };
            let Some(pick) = picks.into_iter().nth(index as usize) else {
                return;
            };
            let _ = workbench.update_in(cx, |workbench, window, cx| {
                if profile == workbench.modules.profile {
                    pick(workbench, window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn open_modules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.module_job(
            None,
            |manager, _, _| Ok((manager.installed()?, manager.sources()?)),
            |workbench, (installed, sources), window, cx| {
                workbench.replace_modules(installed, window, cx);
                workbench.module_home(sources, window, cx);
            },
            window,
            cx,
        );
    }

    pub(super) fn module_home(
        &mut self,
        sources: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ru = crate::nls::is_russian();
        let mut rows = Vec::new();
        if !sources.is_empty() {
            rows.push(
                Row::new(
                    "cloud-download",
                    tr("Browse Catalog and Updates", "Каталог и обновления"),
                    Self::browse_modules,
                )
                .detail(tr(
                    "Check signed packages from your sources",
                    "Проверить подписанные пакеты из ваших источников",
                )),
            );
        }
        for module in &self.modules.installed {
            let manifest = &module.manifest;
            let name = display_name(manifest, &module.public_key, ru);
            let id = manifest.id.clone();
            let status = if module.enabled {
                tr("Enabled", "Включён")
            } else {
                tr("Disabled", "Отключён")
            };
            rows.push(
                Row::new(
                    if module.enabled {
                        "package"
                    } else {
                        "circle-slash"
                    },
                    name,
                    move |workbench, window, cx| workbench.module_actions(&id, window, cx),
                )
                .description(format!("{} · {status} · {}", manifest.version, manifest.id))
                .detail(manifest.description.get(ru)),
            );
        }
        if self.offers_orbit_install() {
            rows.push(
                Row::new("cloud-download", install_orbit_title(), Self::install_orbit).detail(tr(
                    "Review the signed API client from the official JDE release on GitHub",
                    "Проверить подписанный API-клиент из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_relay_install() {
            rows.push(
                Row::new("git-branch", install_relay_title(), Self::install_relay).detail(tr(
                    "Review the signed Git client from the official JDE release on GitHub",
                    "Проверить подписанный Git-клиент из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_strata_install() {
            rows.push(
                Row::new("database", install_strata_title(), Self::install_strata).detail(tr(
                    "Review the signed SQL client from the official JDE release on GitHub",
                    "Проверить подписанный SQL-клиент из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_nexus_install() {
            rows.push(
                Row::new("database", install_nexus_title(), Self::install_nexus).detail(tr(
                    "Review the signed MongoDB and Redis client from the official JDE release on GitHub",
                    "Проверить подписанный клиент MongoDB и Redis из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_pioneer_install() {
            rows.push(
                Row::new("remote", install_pioneer_title(), Self::install_pioneer).detail(tr(
                    "Review the signed SSH and SFTP client from the official JDE release on GitHub",
                    "Проверить подписанный клиент SSH и SFTP из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_buran_install() {
            rows.push(
                Row::new(
                    "server-environment",
                    install_buran_title(),
                    Self::install_buran,
                )
                .detail(tr(
                    "Review the signed Docker client from the official JDE release on GitHub",
                    "Проверить подписанный клиент Docker из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_mission_install() {
            rows.push(
                Row::new("checklist", install_mission_title(), Self::install_mission).detail(tr(
                    "Review the signed task tracker from the official JDE release on GitHub",
                    "Проверить подписанный трекер задач из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_horizon_install() {
            rows.push(
                Row::new("globe", install_horizon_title(), Self::install_horizon).detail(tr(
                    "Review the signed browser from the official JDE release on GitHub",
                    "Проверить подписанный браузер из официального выпуска JDE на GitHub",
                )),
            );
        }
        if self.offers_cassini_install() {
            rows.push(
                Row::new("book", install_cassini_title(), Self::install_cassini).detail(tr(
                    "Review the signed document viewer from the official JDE release on GitHub",
                    "Проверить подписанный просмотрщик документов из официального выпуска JDE на GitHub",
                )),
            );
        }
        rows.push(
            Row::new(
                "add",
                tr("Add a Module Source", "Добавить источник модулей"),
                Self::add_module_source,
            )
            .detail(tr(
                "A signed .jdemod.json file or HTTPS URL and the publisher’s public key",
                "Файл .jdemod.json или ссылка HTTPS и открытый ключ издателя",
            )),
        );
        if !sources.is_empty() {
            rows.push(Row::new(
                "list-unordered",
                tr("Manage Sources", "Настроить источники"),
                move |workbench, window, cx| workbench.module_sources(sources, window, cx),
            ));
        }
        let title = tr("JDE Modules", "Модули JDE");
        let profile = self
            .user_data_profiles
            .state
            .as_ref()
            .map(|state| state.current.name.as_str())
            .unwrap_or_default();
        self.pick_module_row(format!("{title} · {profile}"), rows, window, cx);
    }

    fn module_sources(
        &mut self,
        sources: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut rows = Vec::new();
        for (location, key) in sources {
            rows.push(
                Row::new("link", location.clone(), move |workbench, window, cx| {
                    workbench.remove_module_source(location, window, cx)
                })
                .detail(format!(
                    "{} · {key}",
                    tr("Remove Source", "Удалить источник")
                )),
            );
        }
        rows.push(Row::new(
            "add",
            tr("Add Source", "Добавить источник"),
            Self::add_module_source,
        ));
        rows.push(Row::back());
        self.pick_module_row(
            tr("Module Sources", "Источники модулей").into(),
            rows,
            window,
            cx,
        );
    }

    fn browse_modules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.module_job(
            Some((
                tr("Checking module sources…", "Проверка источников модулей…").into(),
                false,
            )),
            |manager, cancel, _| {
                if let Some(key) = orbit_key() {
                    manager.follow_orbit_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_relay_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_strata_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_nexus_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_pioneer_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_buran_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_mission_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_horizon_release(env!("CARGO_PKG_VERSION"), key)?;
                    manager.follow_cassini_release(env!("CARGO_PKG_VERSION"), key)?;
                }
                manager.catalog_with_errors(cancel)
            },
            |workbench, (catalog, errors), window, cx| {
                workbench.module_catalog(catalog, errors, window, cx)
            },
            window,
            cx,
        );
    }

    fn module_catalog(
        &mut self,
        catalog: Vec<Entry>,
        errors: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if errors != 0 {
            self.notify_warning(format!(
                "{} · {errors}",
                tr(
                    "Unavailable or invalid sources",
                    "Недоступные или недействительные источники"
                )
            ));
        }
        let ru = crate::nls::is_russian();
        let mut rows = Vec::new();
        let mut hidden = false;
        for entry in catalog {
            let manifest = &entry.manifest;
            let current = self
                .modules
                .installed
                .iter()
                .find(|module| module.manifest.id == manifest.id);
            if let Some(module) = current {
                if module.public_key != entry.public_key {
                    hidden = true;
                    continue;
                }
                if module.manifest != *manifest
                    && !newer(&manifest.version, &module.manifest.version)
                {
                    continue;
                }
            }
            let title = display_name(manifest, &entry.public_key, ru).to_owned();
            let detail = manifest.description.get(ru).to_owned();
            let id = manifest.id.clone();
            let version = &manifest.version;
            let row = if let Some(module) = current.filter(|module| module.manifest == *manifest) {
                let description = format!(
                    "{version} · {} · {}",
                    tr("Installed", "Установлен"),
                    module.manifest.id
                );
                Row::new("check", title, move |w, window, cx| {
                    w.module_actions(&id, window, cx)
                })
                .description(description)
            } else {
                let description = match current {
                    Some(old) => format!("{} → {version} · {id}", old.manifest.version),
                    None => format!("{version} · {id}"),
                };
                Row::new("cloud-download", title, move |w, window, cx| {
                    w.review_module(entry, window, cx)
                })
                .description(description)
            };
            rows.push(row.detail(detail));
        }
        if hidden {
            self.notify_warning(tr(
                "Some packages were hidden because their publisher key changed.",
                "Некоторые пакеты скрыты из-за изменения ключа издателя.",
            ));
        }
        if rows.is_empty() {
            rows.push(
                Row::new(
                    "refresh",
                    tr("Try Again", "Повторить"),
                    Self::browse_modules,
                )
                .detail(tr(
                    "No verified packages available",
                    "Доступных проверенных пакетов нет",
                )),
            );
        }
        rows.push(Row::back());
        self.pick_module_row(
            tr("Module Catalog", "Каталог модулей").into(),
            rows,
            window,
            cx,
        );
    }

    pub(super) fn module_actions(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(module) = self
            .modules
            .installed
            .iter()
            .find(|module| module.manifest.id == id)
        else {
            return;
        };
        let manifest = &module.manifest;
        let ru = crate::nls::is_russian();
        let mut rows = Vec::new();
        let compatible = supported(manifest);
        if !compatible {
            rows.push(
                Row::new(
                    "cloud-download",
                    tr("Find a Compatible Update…", "Найти совместимое обновление…"),
                    |w, window, cx| w.browse_modules(window, cx),
                )
                .description(format!("{} · JDE {}", manifest.version, manifest.jde)),
            );
        } else if module.enabled {
            for command in &manifest.commands {
                let id = id.to_owned();
                let action = command.id.clone();
                let mut row = Row::new("play", command.title.get(ru), move |w, window, cx| {
                    w.run_module(&id, &action, serde_json::json!({}), window, cx)
                });
                row.item.description = command.shortcut.clone();
                rows.push(row);
            }
            let id = id.to_owned();
            rows.push(Row::new(
                "json",
                tr("Run with JSON Arguments…", "Запустить с аргументами JSON…"),
                move |w, window, cx| w.module_arguments(&id, window, cx),
            ));
        }
        if !manifest.settings.is_empty() {
            let id = id.to_owned();
            rows.push(Row::new(
                "settings-gear",
                tr("Module Settings", "Настройки модуля"),
                move |w, window, cx| w.module_settings(&id, window, cx),
            ));
        }
        let info = module.clone();
        rows.push(Row::new(
            "shield",
            tr("Permissions and Requirements", "Разрешения и зависимости"),
            move |w, window, cx| w.module_info(info, window, cx),
        ));
        let enabled = module.enabled;
        if compatible || enabled {
            let toggle = id.to_owned();
            rows.push(Row::new(
                if enabled { "circle-slash" } else { "check" },
                if enabled {
                    tr("Disable", "Отключить")
                } else {
                    tr("Enable", "Включить")
                },
                move |w, window, cx| {
                    w.change_modules(
                        move |manager| manager.set_enabled(&toggle, !enabled),
                        window,
                        cx,
                    )
                },
            ));
        }
        if let Some(previous) = &module.previous
            && supported(previous)
        {
            let rollback = module.clone();
            rows.push(
                Row::new(
                    "history",
                    tr("Roll Back…", "Вернуть предыдущую версию…"),
                    move |w, window, cx| w.rollback_module(rollback, window, cx),
                )
                .description(previous.version.clone()),
            );
        }
        let remove = id.to_owned();
        rows.push(Row::new(
            "trash",
            tr("Uninstall…", "Удалить…"),
            move |w, window, cx| w.uninstall_module(remove, window, cx),
        ));
        rows.push(Row::back());
        self.pick_module_row(
            format!(
                "{} · {}",
                display_name(manifest, &module.public_key, ru),
                manifest.version
            ),
            rows,
            window,
            cx,
        );
    }

    fn module_arguments(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(module) = self
            .modules
            .installed
            .iter()
            .find(|module| module.enabled && module.manifest.id == id)
        else {
            return;
        };
        let ru = crate::nls::is_russian();
        let rows = module
            .manifest
            .commands
            .iter()
            .map(|command| {
                let id = id.to_owned();
                let action = command.id.clone();
                let title = command.title.get(ru).to_owned();
                Row::new("json", title.clone(), move |workbench, window, cx| {
                    let mut input = QuickInput::new(0, Kind::InputBox);
                    input.title = Some(title);
                    input.prompt = Some(
                        tr(
                            "Enter JSON arguments. Do not enter credentials.",
                            "Введите аргументы JSON без паролей и токенов.",
                        )
                        .into(),
                    );
                    input.set_value("{}".into());
                    let profile = workbench.modules.profile;
                    let value = workbench.ask_input(input, window, cx);
                    cx.spawn_in(window, async move |workbench, cx| {
                        let Ok(Ok(Value::String(value))) = value.await else {
                            return;
                        };
                        let _ = workbench.update_in(cx, |workbench, window, cx| {
                            if profile != workbench.modules.profile {
                                return;
                            }
                            match serde_json::from_str::<Value>(&value) {
                                Ok(args) => workbench.run_module(&id, &action, args, window, cx),
                                Err(_) => {
                                    workbench.notify_error(tr(
                                        "Invalid JSON arguments.",
                                        "Неверные аргументы JSON.",
                                    ));
                                    cx.notify();
                                }
                            }
                        });
                    })
                    .detach();
                })
                .description(command.id.clone())
            })
            .collect();
        self.pick_module_row(
            tr("Choose a Command", "Выберите команду").into(),
            rows,
            window,
            cx,
        );
    }

    pub(super) fn module_settings(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(module) = self
            .modules
            .installed
            .iter()
            .find(|module| module.manifest.id == id)
        else {
            return;
        };
        let settings = module.manifest.settings.clone();
        let id = id.to_owned();
        let worker_id = id.clone();
        self.module_job(
            None,
            move |manager, _, _| manager.settings(&worker_id),
            move |w, values, window, cx| {
                let ru = crate::nls::is_russian();
                let mut rows = Vec::new();
                for setting in settings {
                    let id = id.clone();
                    let title = setting.title.get(ru).to_owned();
                    let value = values.get(&setting.id).unwrap_or(&setting.default).clone();
                    let description = display(&value);
                    rows.push(
                        Row::new("settings", title, move |w, window, cx| {
                            w.edit_module_setting(id, setting, value, window, cx)
                        })
                        .description(description),
                    );
                }
                rows.push(Row::new(
                    "arrow-left",
                    tr("Back to Module", "Назад к модулю"),
                    move |w, window, cx| w.module_actions(&id, window, cx),
                ));
                w.pick_module_row(
                    tr("Module Settings", "Настройки модуля").into(),
                    rows,
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn save_module_setting(
        &mut self,
        id: String,
        setting: Setting,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let worker_id = id.clone();
        self.module_job(
            None,
            move |manager, _, _| manager.set_setting(&worker_id, &setting.id, value),
            move |w, (), window, cx| w.module_settings(&id, window, cx),
            window,
            cx,
        );
    }

    pub(super) fn change_modules(
        &mut self,
        change: impl FnOnce(Manager) -> Result<(), String> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.module_job(
            None,
            move |manager, _, _| change(manager),
            |w, (), window, cx| w.open_modules(window, cx),
            window,
            cx,
        );
    }
}
