//! The save conflict editor of textFileSaveErrorHandler.ts: Compare in the "content of the file is newer" message
//! opens the file on disk (`conflictResolution` scheme, TextFileContentProvider) against the model, with the
//! help message and the editor title actions that keep or discard the model's changes.

use std::path::{Path, PathBuf};

use files::encoding;
use gpui::{Context, Window};
use serde_json::{Value, json};

use super::Workbench;
use super::auto_save::SaveReason;
use super::host_requests::uri_parts;
use super::notifications_view::NEVER_SHOW_AGAIN_COMMAND;
use super::text_files::SaveOptions;
use crate::commands::Outcome;
use crate::editor::{TextDocument, uri_string, uri_value};
use crate::notifications::{Action, Notification, Run, Severity};

pub(super) const CONFLICT_RESOLUTION_SCHEME: &str = "conflictResolution";
/// `LEARN_MORE_DIRTY_WRITE_IGNORE_KEY`, the help message's `neverShowAgain` id.
const LEARN_MORE_IGNORE_KEY: &str = "learnMoreDirtyWriteError";
pub(super) const CONFLICT_EDITOR_HELP: &str = "Use the actions in the editor tool bar to either undo your changes or overwrite the content of the file with your changes.";
const LEARN_MORE_URL: &str = "https://go.microsoft.com/fwlink/?linkid=868264";

impl Workbench {
    /// Ask about the exact revision rejected at the atomic write boundary.
    /// The caller still receives a failed save, so a pending close cannot discard edits.
    #[cfg(feature = "jde-preview")]
    pub(super) fn prompt_disk_conflict(&mut self, scheme: String, path: PathBuf, revision: (u32, u32), disk: [u8; 32], cx: &mut Context<Self>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let (title, detail) = if crate::nls::is_russian() {
            ("Файл изменился на диске", format!("У файла «{name}» появилась другая версия. Сравните изменения перед сохранением."))
        } else {
            ("File Changed on Disk", format!("A different version of “{name}” is on disk. Compare the changes before saving."))
        };
        let buttons = ["Compare", "Overwrite", "Cancel"].map(|label| crate::nls::tr(label).to_owned());
        let answer = self.show_custom_message_box(gpui::PromptLevel::Warning, title.into(), Some(detail), buttons.into(), None, cx);
        self.guard_destructive_choice(1);
        cx.spawn(async move |entity, cx| {
            let Ok((button @ (0 | 1), _)) = answer.await else { return };
            let window = entity.update(cx, |w, _| w.auxiliary_windows.main_window).ok().flatten().and_then(|window| window.downcast::<Self>());
            let Some(window) = window else { return };
            let _ = window.update(cx, |w, window, cx| {
                if cx.entity_id() != entity.entity_id() || w.save_revision(&scheme, &path) != Some(revision)
                    || w.editors.active_diff().is_some() || !w.editors.active().is_some_and(|editor| editor.model_id == revision.0)
                {
                    return;
                }
                if button == 0 {
                    w.open_save_conflict_editor(&scheme, &path, window, cx);
                } else {
                    // Participants ran on the first attempt. Only replace the bytes the user confirmed.
                    let options = SaveOptions { force: true, skip_participants: true, destination: Some(Some(disk)), ..SaveOptions::default() };
                    drop(w.save_model_with(scheme, path, SaveReason::Explicit, options, cx));
                }
            });
        }).detach();
    }

    pub(super) fn register_save_conflict_commands(&mut self) {
        self.commands.register("workbench.files.action.resolveConflict", |workbench, args, window, cx| {
            let Some(Ok((scheme, path))) = args.first().map(uri_parts) else { return Outcome::done() };
            let (scheme, path) = (scheme.to_string(), path);
            workbench.open_save_conflict_editor(&scheme, &path, window, cx)
        });
        self.commands.register("workbench.files.action.resolveConflictLearnMore", |_, _, _, cx| {
            cx.open_url(LEARN_MORE_URL);
            Outcome::done()
        });
        self.commands.register("workbench.files.action.acceptLocalChanges", |workbench, args, window, cx| workbench.accept_or_revert_local_changes(args, true, window, cx));
        self.commands.register("workbench.files.action.revertLocalChanges", |workbench, args, window, cx| workbench.accept_or_revert_local_changes(args, false, window, cx));
    }

    /// `ResolveSaveConflictAction.run`: the diff of the file on disk and the model, pinned, then the help message.
    fn open_save_conflict_editor(&mut self, scheme: &str, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Outcome {
        if self.editors.model(scheme, path).is_none() {
            return Outcome::done();
        }
        if let Err(error) = self.read_conflict_resolution_model(path, cx) {
            return Outcome::Ready(Err(exthost::main_thread::serialized_error(&error)));
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let label = crate::nls::format("{0} (in file) ↔ {0} (in {1}) - Resolve save conflict", &[&name, crate::product::name_long()]);
        let original = uri_value(CONFLICT_RESOLUTION_SCHEME, path);
        let opened = self.execute_command("_workbench.diff", vec![original, uri_value(scheme, path), json!(label), json!([null, { "pinned": true }])], window, cx);
        self.show_conflict_editor_help(&uri_string(scheme, path), false);
        opened
    }

    /// TextFileContentProvider `resolveEditorModel`: the conflict model holds the file's text in the model's
    /// encoding and language, and follows the file while it is open.
    pub(super) fn read_conflict_resolution_model(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|error| crate::nls::format("Unable to read file '{0}' ({1})", &[&path.display().to_string(), &error.to_string()]))?;
        let model = self.editors.model("file", path).or_else(|| self.editors.model(files::user_data::SCHEME, path));
        let encoding = model.map_or_else(|| "utf8".to_string(), |model| model.document().encoding.clone());
        let language_id = model.map(|model| model.document().language_id.clone());
        let text = encoding::decode(&bytes, &encoding);
        if self.editors.model(CONFLICT_RESOLUTION_SCHEME, path).is_some() {
            self.update_model(CONFLICT_RESOLUTION_SCHEME, path, &text, true, cx);
        } else {
            let document = TextDocument::from_text(CONFLICT_RESOLUTION_SCHEME, path, &text, encoding, language_id.as_deref(), &self.languages, &self.settings.lock().unwrap());
            self.editors.open_model(document);
        }
        #[cfg(feature = "jde-preview")]
        if let Some(model) = self.editors.model_mut(CONFLICT_RESOLUTION_SCHEME, path) {
            model.document_mut().disk_version = Some(crate::editor::disk_version(&bytes));
        }
        Ok(())
    }

    /// The conflict editor's help (`conflictEditorHelp`): Learn More, and Don't Show Again as `neverShowAgain`;
    /// `in_editor` is the message of a save from the conflict editor that failed again.
    pub(super) fn show_conflict_editor_help(&mut self, uri: &str, in_editor: bool) {
        if self.profile_storage.lock().unwrap().get(LEARN_MORE_IGNORE_KEY) == Some("true") {
            return;
        }
        let mut notification = Notification::new(if in_editor { Severity::Error } else { Severity::Info }, crate::nls::tr(CONFLICT_EDITOR_HELP));
        notification.id = Some(uri.to_string());
        let learn_more = "workbench.files.action.resolveConflictLearnMore";
        notification.primary = vec![Action { id: learn_more.into(), label: crate::nls::tr("Learn More").into(), run: Run::Command(learn_more.into(), Vec::new()) }];
        notification.secondary = vec![Action { id: NEVER_SHOW_AGAIN_COMMAND.into(), label: crate::nls::tr("Don't Show Again").into(), run: Run::Command(NEVER_SHOW_AGAIN_COMMAND.into(), vec![json!(LEARN_MORE_IGNORE_KEY)]) }];
        if let Some(key) = self.notify(notification) {
            self.text_files.conflict_messages.push(key);
        }
    }

    /// `acceptOrRevertLocalChangesCommand`: the help messages close, the model is saved over the file or reverted,
    /// then the file's own editor opens and the conflict editor closes.
    fn accept_or_revert_local_changes(&mut self, args: Vec<Value>, accept: bool, window: &mut Window, cx: &mut Context<Self>) -> Outcome {
        let Some(Ok((scheme, path))) = args.first().map(uri_parts) else { return Outcome::done() };
        let (scheme, path) = (scheme.to_string(), path);
        let Some(conflict_editor) = self.editors.active_tab().map(|editor| editor.model_id) else { return Outcome::done() };
        #[cfg(feature = "jde-preview")]
        if !self.skip_dialogs {
            let Some(diff) = self.editors.active_diff() else { return Outcome::done() };
            if self.active_conflict_resolution_path() != Some(path.as_path()) || diff.modified.scheme != scheme || !self.dialogs.is_empty() {
                return Outcome::done();
            }
            let Some(disk) = self.editors.model(CONFLICT_RESOLUTION_SCHEME, &path).and_then(|original| original.document().disk_version) else { return Outcome::done() };
            if !accept {
                let Some(revision) = self.save_revision(&scheme, &path) else { return Outcome::done() };
                let (title, detail, load) = if crate::nls::is_russian() {
                    ("Загрузить версию с диска?", "Несохранённые изменения в JDE будут потеряны.", "Загрузить с диска")
                } else {
                    ("Load the Version From Disk?", "Unsaved changes in JDE will be lost.", "Load From Disk")
                };
                let buttons = vec![load.into(), crate::nls::tr("Cancel").into()];
                let answer = self.show_custom_message_box(gpui::PromptLevel::Warning, title.into(), Some(detail.into()), buttons, None, cx);
                self.guard_destructive_choice(0);
                cx.spawn_in(window, async move |workbench, cx| {
                    if !matches!(answer.await, Ok((0, _))) {
                        return;
                    }
                    let _ = workbench.update_in(cx, |w, window, cx| {
                        if w.editors.active_tab().map(|editor| editor.model_id) != Some(conflict_editor)
                            || w.active_conflict_resolution_path() != Some(path.as_path()) || w.save_revision(&scheme, &path) != Some(revision) {
                            return;
                        }
                        if let Err(error) = w.revert_text_file_checked(&scheme, &path, Some(disk), cx) {
                            w.notify_error(error);
                            return;
                        }
                        for key in std::mem::take(&mut w.text_files.conflict_messages) {
                            w.close_notification(key, window, cx);
                        }
                        w.reopen_after_conflict(&scheme, path, conflict_editor, window, cx);
                    });
                }).detach();
                return Outcome::done();
            }
        }
        for key in std::mem::take(&mut self.text_files.conflict_messages) {
            self.close_notification(key, window, cx);
        }
        if !accept {
            if let Err(error) = self.revert_text_file(&scheme, &path, cx) {
                self.notify_error(error);
            }
            self.reopen_after_conflict(&scheme, path, conflict_editor, window, cx);
            return Outcome::done();
        }
        let mut options = SaveOptions { force: true, ignore_modified_since: true, ..SaveOptions::default() };
        if cfg!(feature = "jde-preview") && !self.skip_dialogs {
            options.destination = self.editors.model(CONFLICT_RESOLUTION_SCHEME, &path).map(|original| original.document().disk_version);
        }
        let saved = self.save_model_with(scheme.clone(), path.clone(), SaveReason::Explicit, options, cx);
        cx.spawn_in(window, async move |workbench, cx| {
            if !saved.await.unwrap_or(false) && cfg!(feature = "jde-preview") {
                return;
            }
            let _ = workbench.update_in(cx, |workbench, window, cx| workbench.reopen_after_conflict(&scheme, path, conflict_editor, window, cx));
        })
        .detach();
        Outcome::done()
    }

    /// `activeConflictResolutionResource`: the file of the active conflict editor, which is also the
    /// `saveConflictResolutionContext` context key.
    pub(super) fn active_conflict_resolution_path(&self) -> Option<&Path> {
        self.editors.active_diff().filter(|diff| diff.original.scheme == CONFLICT_RESOLUTION_SCHEME).map(|diff| diff.modified.path.as_path())
    }

    fn reopen_after_conflict(&mut self, scheme: &str, path: PathBuf, conflict_editor: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.open_disk_resource(scheme, path, true, window, cx);
        if let Some(index) = self.editors.editors.iter().position(|editor| editor.model_id == conflict_editor) {
            drop(self.close_editors(vec![index], window, cx));
        }
    }
}
