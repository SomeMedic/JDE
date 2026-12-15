//! JDE's offline variant of contrib/localization/common/localizationsActions.ts and
//! services/localization/electron-browser/localeService.ts. Both display languages ship with JDE.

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
        let input = language_picker(&language_packs::nls().language);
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

    /// Clearing the preference follows the system language. For either command, ask before
    /// writing a change that requires a restart so cancelling leaves argv.json untouched.
    fn set_locale(&mut self, locale: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        let target = locale.unwrap_or_else(crate::nls::system_language);
        if target == language_packs::nls().language {
            return self.write_locale(locale);
        }
        let (message, buttons) = if crate::nls::is_russian() {
            ("Перезапустить JDE и переключить интерфейс на английский язык?", ["Перезапустить", "Отмена"])
        } else {
            ("Restart JDE to switch to Russian?", ["Restart", "Cancel"])
        };
        let answer = dialog::show_message_box(window, dialog::InTests::Confirm, PromptLevel::Info, message, None, &buttons, None, cx);
        cx.spawn_in(window, async move |workbench, cx| {
            if answer.await.map(|(index, _)| index) != Ok(0) {
                return;
            }
            let _ = workbench.update_in(cx, |workbench, _, cx| match workbench.write_locale(locale) {
                Ok(()) => relaunch(cx),
                Err(error) => workbench.notify_error(error.to_string()),
            });
        })
        .detach();
        Ok(())
    }

    /// `writeLocaleValue` into argv.json.
    fn write_locale(&self, locale: Option<&str>) -> std::io::Result<()> {
        let argv_file = crate::output::log_levels::argv_file(&self.user_data());
        let configuration = self.settings.lock().unwrap().configuration.clone();
        crate::nls::write_argv_locale(&argv_file, locale, |content| config::service::formatting_options(content, &configuration, &argv_file))
    }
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
#[cfg(unix)]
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
#[cfg(windows)]
fn relaunch(cx: &mut Context<Workbench>) {
    let exe = std::env::current_exe().expect("the running binary");
    match std::process::Command::new(exe).args(restart_args(std::env::args_os().skip(1))).spawn() {
        Ok(_) => cx.quit(),
        Err(error) => eprintln!("[localization] restarting: {error}"),
    }
}

#[cfg(test)]
mod tests;
