//! JDE's offline variant of contrib/localization/common/localizationsActions.ts and
//! services/localization/electron-browser/localeService.ts. Both display languages ship with JDE.

#[cfg(any(not(feature = "jde-preview"), test))]
use std::ffi::OsString;
use std::path::PathBuf;

use exthost::language_packs;
use gpui::{Context, PromptLevel, Window};

use super::Workbench;
use crate::commands::Outcome;
use crate::dialog;
use crate::main_thread_quick_open::Owner;
use crate::quick_input::{Entry, Event, Item, Kind, QuickInput};

#[derive(Clone, Copy, Debug)]
pub struct LanguageItem {
    locale: &'static str,
    label: &'static str,
    translated_label: &'static str,
}

const LANGUAGES: [LanguageItem; 2] = [
    LanguageItem { locale: "en", label: "English", translated_label: "Английский" },
    LanguageItem { locale: "ru", label: "Русский", translated_label: "Russian" },
];

fn current_language() -> &'static str {
    if crate::nls::is_russian() { "ru" } else { "en" }
}

impl Workbench {
    pub(super) fn register_localization_commands(&mut self) {
        self.commands.register("workbench.action.configureLocale", |workbench, _, window, cx| {
            workbench.configure_display_language(window, cx);
            Outcome::done()
        });
        self.commands.register("workbench.action.clearLocalePreference", |workbench, _, window, cx| {
            if let Err(error) = workbench.set_locale(None, window, cx) {
                return Outcome::error(error.to_string());
            }
            Outcome::done()
        });
    }

    fn user_data(&self) -> PathBuf {
        self.settings.lock().unwrap().user_home().parent().expect("the user home is <user data>/User").to_path_buf()
    }

    /// `LanguagePacksCache.update` after an install or uninstall changed the installed extensions.
    pub(super) fn sync_language_packs(&self) {
        let user_data = self.user_data();
        let packs = language_packs::language_packs_from(&self.extensions_viewlet.installed);
        if packs != language_packs::read_language_packs(&user_data)
            && let Err(error) = language_packs::update_language_packs(&user_data, &self.extensions_viewlet.installed)
        {
            eprintln!("[localization] writing languagepacks.json: {error:#}");
        }
    }

    fn configure_display_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = language_picker(current_language());
        let id = self.quick_inputs.add(input, Owner::DisplayLanguage(LANGUAGES.to_vec()));
        self.show_quick_input(id, window, cx);
        self.flush_quick_input_events(window, cx);
    }

    pub fn display_language_pick_event(&mut self, id: i64, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Owner::DisplayLanguage(items)) = self.quick_inputs.owner(id) else { return };
        match event {
            Event::Accept(_) => {
                let Some(handle) = self.quick_inputs.get(id).and_then(|input| input.active_handles().first().copied()) else { return };
                let Some(item) = items.get(handle as usize).copied() else { return };
                self.hide_quick_input_by_id(id, window, cx);
                if let Err(error) = self.set_locale(Some(item.locale), window, cx) {
                    self.notify_error(error.to_string());
                }
            }
            Event::Hide => self.quick_inputs.remove(id),
            _ => {}
        }
    }

    /// Ask before writing the preference. Cancel leaves both the UI and argv.json untouched.
    fn set_locale(&mut self, locale: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        let target = locale.unwrap_or_else(crate::nls::system_language);
        if target == current_language() {
            return self.write_locale(locale);
        }
        #[cfg(feature = "jde-preview")]
        let (message, detail, buttons) = if crate::nls::is_russian() {
            ("Переключить интерфейс JDE на английский язык?", Some("Уже загруженные расширения сменят язык при следующем запуске JDE."), ["Переключить", "Отмена"])
        } else {
            ("Switch JDE to Russian?", Some("Already loaded extensions will switch languages the next time JDE starts."), ["Switch", "Cancel"])
        };
        #[cfg(not(feature = "jde-preview"))]
        let (message, detail, buttons) = if crate::nls::is_russian() {
            ("Перезапустить JDE и переключить интерфейс на английский язык?", None, ["Перезапустить", "Отмена"])
        } else {
            ("Restart JDE to switch to Russian?", None, ["Restart", "Cancel"])
        };
        let answer = dialog::show_message_box(window, dialog::InTests::Confirm, PromptLevel::Info, message, detail, &buttons, None, cx);
        cx.spawn_in(window, async move |workbench, cx| {
            if answer.await.map(|(index, _)| index) != Ok(0) {
                return;
            }
            let _ = workbench.update_in(cx, |workbench, _window, cx| {
                #[cfg(feature = "jde-preview")]
                let result = workbench.apply_preview_locale(locale, _window, cx);
                #[cfg(not(feature = "jde-preview"))]
                let result = workbench.write_locale(locale).map(|()| relaunch(cx));
                if let Err(error) = result {
                    workbench.notify_error(error.to_string());
                }
            });
        })
        .detach();
        Ok(())
    }

    /// Only the presentation changes. Keep the workbench, extension host, editors and PTYs alive.
    #[cfg(feature = "jde-preview")]
    pub(super) fn apply_preview_locale(&mut self, locale: Option<&'static str>, window: &Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        self.write_locale(locale)?;
        let target = locale.unwrap_or_else(crate::nls::system_language);
        if current_language() == target {
            return Ok(());
        }
        crate::nls::set_ui_russian(target == "ru");
        self.refresh_native_labels(cx);
        for other in cx.windows().into_iter().filter_map(|handle| handle.downcast::<Workbench>()) {
            if other.window_id() != window.window_handle().window_id() {
                cx.defer(move |cx| _ = other.update(cx, |workbench, _, cx| workbench.refresh_native_labels(cx)));
            }
        }
        Ok(())
    }

    #[cfg(feature = "jde-preview")]
    fn refresh_native_labels(&mut self, cx: &mut Context<Self>) {
        self.settings.lock().unwrap().set_russian_messages(crate::nls::is_russian());
        // Workbench::new and set_running_extensions install the built-ins first, followed by
        // extension contributions and dynamic items (profiles, paths and repositories).
        for (item, translated) in self.menus.iter_mut().zip(crate::menus::workbench_menus()) {
            *item = translated;
        }
        // Keep resource conditions, keybindings and dynamically registered commands intact.
        // The same command ID can have different labels in different contexts. Match in
        // registration order, skipping built-ins removed by the current profile.
        let mut live = self.quick_access.menu.iter_mut().peekable();
        for translated in crate::command_palette::menu(&[]) {
            if let Some(item) = live.next_if(|item| item.source.is_none() && item.id == translated.id) {
                item.title = translated.title;
                item.category = translated.category;
                item.description = translated.description;
            }
        }
        // Invalidate the Keyboard Shortcuts editor's cached command labels on its next draw.
        self.keybindings.generation += 1;
        self.installed_menubar = None;
        self.settings_editor_configuration_changed(cx);
        cx.notify();
    }

    /// `writeLocaleValue` into argv.json.
    fn write_locale(&self, locale: Option<&str>) -> std::io::Result<()> {
        let argv_file = crate::output::log_levels::argv_file(&self.user_data());
        #[cfg(feature = "jde-preview")]
        if ["file", files::user_data::SCHEME].iter().any(|scheme| self.editors.model(scheme, &argv_file).is_some_and(|model| model.is_dirty())) {
            let message = if crate::nls::is_russian() { "Сначала сохраните изменения в argv.json." } else { "Save your changes to argv.json first." };
            return Err(std::io::Error::other(message));
        }
        let configuration = self.settings.lock().unwrap().configuration.clone();
        crate::nls::write_argv_locale(&argv_file, locale, |content| config::service::formatting_options(content, &configuration, &argv_file))
    }
}

/// Stage the update beside argv.json and refuse a concurrent edit just as for editor saves.
#[cfg(feature = "jde-preview")]
pub(crate) fn write_preview_argv(path: &std::path::Path, original: Option<&str>, updated: &str) -> std::io::Result<()> {
    use super::text_files::{SaveError, atomic};
    use sha2::{Digest, Sha256};

    let expected = original.map(|text| Sha256::digest(text.as_bytes()).into());
    atomic::write(path, updated.as_bytes(), |target| atomic::check_version(target, expected), false).map_err(|error| {
        std::io::Error::other(match error {
            SaveError::ModifiedSince => crate::nls::tr("The file changed on disk. Save a copy or reopen the file.").to_owned(),
            SaveError::WriteLocked { .. } | SaveError::PermissionDenied => crate::nls::tr("Cannot write to a read-only file or a file without write permission.").to_owned(),
            SaveError::Other(message) => message,
        })
    })
}

/// Keep both languages searchable by native name, translated name and locale code.
fn language_picker(current: &str) -> QuickInput {
    let russian = current == "ru";
    let mut input = QuickInput::new(0, Kind::QuickPick);
    input.placeholder = Some(if russian { "Выберите язык интерфейса" } else { "Select Display Language" }.into());
    input.match_on_description = true;
    let entries = LANGUAGES.iter().enumerate().map(|(index, item)| {
        let detail = if item.locale == current {
            if russian { "(Текущий)" } else { "(Current)" }
        } else {
            item.translated_label
        };
        Entry::Item(Item {
            handle: index as i64,
            label: item.label.into(),
            description: Some(format!("({}) {detail}", item.locale)),
            ..Item::default()
        })
    }).collect();
    input.set_items(entries);
    if let Some(active) = LANGUAGES.iter().position(|item| item.locale == current) {
        input.set_active_items(&[active as i64]);
    }
    input
}

/// An old command-line locale would override the new setting in argv.json. Everything
/// following the end-of-options marker is a path, even if it looks like a locale flag.
#[cfg(any(not(feature = "jde-preview"), test))]
fn restart_args(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut args = args.into_iter().peekable();
    let mut kept = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--" {
            kept.push(arg);
            kept.extend(args);
            break;
        }
        if arg == "--locale" {
            args.next_if(|next| !next.as_encoded_bytes().starts_with(b"-"));
        } else if !arg.as_encoded_bytes().starts_with(b"--locale=") {
            kept.push(arg);
        }
    }
    kept
}

/// `hostService.restart`: preserve the binary, working folder and non-locale arguments.
// Not gpui's `App::restart`: it relaunches with `open`, which loses the working folder of an unbundled binary.
#[cfg(all(unix, not(feature = "jde-preview")))]
fn relaunch(cx: &mut Context<Workbench>) {
    use std::os::unix::process::CommandExt as _;
    let script = r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; cd "$1"; shift; exec "$@""#;
    let exe = std::env::current_exe().expect("the running binary");
    let cwd = std::env::current_dir().expect("the working folder");
    let spawned = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(std::process::id().to_string())
        .arg(cwd)
        .arg(exe)
        .args(restart_args(std::env::args_os().skip(1)))
        .process_group(0)
        .spawn();
    match spawned {
        Ok(_) => cx.quit(),
        Err(error) => eprintln!("[localization] restarting: {error}"),
    }
}

// shortcut: the new process starts before this one exits; wait for it once single instance runs on Windows (port/ledger.md M24 row app/src/launch.rs:5).
#[cfg(all(windows, not(feature = "jde-preview")))]
fn relaunch(cx: &mut Context<Workbench>) {
    let exe = std::env::current_exe().expect("the running binary");
    match std::process::Command::new(exe).args(restart_args(std::env::args_os().skip(1))).spawn() {
        Ok(_) => cx.quit(),
        Err(error) => eprintln!("[localization] restarting: {error}"),
    }
}

#[cfg(test)]
mod tests;
