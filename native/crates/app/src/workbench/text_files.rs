//! textFileService.ts with the text file and untitled model behavior the workbench runs: New Untitled Text File,
//! save with its conflict check and error message (textFileSaveErrorHandler.ts), Save As (`saveAs`,
//! `suggestSavePath`), Save without Formatting, revert, and models following their file on disk
//! (textFileEditorModelManager.ts and textFileEditorModel.ts `onDidFilesChange`, editorService.ts watchers).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use config::configuration::Overrides;
use exthost::main_thread_files::resource;
use files::encoding;
use files::watcher::{Change, ChangeType, Watcher};
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::{Context, PromptLevel, Window};
use serde_json::{Value, json};

use super::Workbench;
use super::actions::when_saved;
use super::auto_save::SaveReason;
use super::host_requests::uri_parts;
use super::search_editor_view::SEARCH_EDITOR_SCHEME;
use super::text_input::SavePhase;
use crate::commands::Outcome;
use crate::editor::model_service::compute_edits;
use crate::editor::view_state::{self, ViewStates};
use crate::editor::{EditReason, OpenEditor, OpenError, TextDocument, disk_version, on_disk, uri_string};
use crate::host_sync::FileJob;
use crate::languages::{BINARY_TEXT_FILE_MODE, PLAINTEXT};
use crate::notifications::{Action, Notification, Run, Severity};

pub(super) mod atomic;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod untitled_tests;

/// `ITextFileSaveOptions`: `force` writes a clean model too; `unlock` makes a write locked file writable first;
/// `elevated` writes as the superuser.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SaveOptions {
    pub force: bool,
    pub skip_participants: bool,
    /// The code actions on save ran already.
    pub skip_code_actions: bool,
    pub ignore_modified_since: bool,
    pub unlock: bool,
    pub elevated: bool,
    /// Explicit conversion chosen in the encoding warning, only for the destination.
    pub utf8_copy: bool,
    /// Only this save may write the temporary target while its participants are running.
    pub save_as_target: Option<u32>,
    /// Disk state before an asynchronous Save As or overwrite confirmation.
    pub destination: Option<Option<[u8; 32]>>,
}

/// Why a write failed: the `FileOperationResult` the save error message depends on, or another error's message.
#[derive(Debug)]
pub(super) enum SaveError {
    ModifiedSince,
    /// `FILE_WRITE_LOCKED`, after a write with `unlock` when it is true.
    WriteLocked { tried_unlock: bool },
    PermissionDenied,
    Other(String),
}

/// Only a confirmed write of the requested revision can signal success.
/// A clean no-op is still safe for callers that only need to close the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveOutcome {
    Written,
    Unchanged,
    Rejected,
    Cancelled,
    Conflict,
    Superseded,
}

#[derive(Debug, PartialEq, Eq)]
enum SaveDocument {
    Text(u32),
    Notebook(String),
}

#[derive(Debug, PartialEq, Eq)]
struct SaveReceipt {
    document: SaveDocument,
    version: u64,
    reason: SaveReason,
    save_as: bool,
    outcome: SaveOutcome,
}

#[derive(Clone, Copy)]
struct WriteStamp {
    revision: (u32, u32),
    alternative: u32,
    reason: SaveReason,
}

#[derive(Default)]
pub(super) struct TextFiles {
    last_save: Option<SaveReceipt>,
    pending_writes: HashSet<(String, PathBuf)>,
    /// Target model -> source model and version. Do not auto-save a partially formatted copy.
    pub(super) save_as_targets: HashMap<u32, (u32, u32)>,
    /// textFileEditorModel.ts `preferredLanguageId`: models whose language was picked, which `files.associations`
    /// leaves alone.
    pub preferred_languages: HashSet<(String, PathBuf)>,
    /// `TextFileEditorModelState.ORPHAN`: models whose file is gone.
    pub orphaned: HashSet<PathBuf>,
    /// textFileSaveErrorHandler.ts `messages`: the save error notification of each model by URI.
    save_errors: HashMap<String, u64>,
    /// `pendingResolveSaveConflictMessages`: the conflict editor's help messages.
    pub conflict_messages: Vec<u64>,
    pub(super) watcher: Option<Watcher>,
    /// editorService.ts `activeOutOfWorkspaceWatchers`, by watch id.
    pub(super) watched_files: HashMap<PathBuf, u64>,
    next_watch: u64,
    /// The model the group's code editor showed at the last editors change (`onDidChangeModel`).
    shown_model: Option<u32>,
}

impl Workbench {
    pub(super) fn has_save_conflict(&self) -> bool {
        self.text_files.save_errors.values().any(|key| self.notifications.model.item(*key).is_some())
    }

    /// The receipt identifies the request. Save As replaces its model, so paint
    /// the signature on the confirmed destination rather than on the old tab.
    fn record_save(&mut self, receipt: SaveReceipt, target: Option<(u32, u32)>) {
        if receipt.outcome == SaveOutcome::Written {
            self.save_signal(true, receipt.reason);
        }
        if cfg!(feature = "jde-preview") {
            match receipt.outcome {
                SaveOutcome::Written if !self.has_save_conflict() && !self.is_motion_reduced() => {
                    if let Some((id, version)) = target {
                        self.reactions.written(id, version);
                    }
                }
                SaveOutcome::Conflict | SaveOutcome::Rejected => self.reactions.clear(),
                _ => {}
            }
        }
        self.text_files.last_save = Some(receipt);
    }

    pub(super) fn notebook_save_outcome(&mut self, key: &str, version: u64, save_as: bool, outcome: SaveOutcome) {
        let target = if cfg!(feature = "jde-preview") && outcome == SaveOutcome::Written {
            self.save_revision(crate::notebook::NOTEBOOK_EDITOR_SCHEME, Path::new(key))
        } else {
            None
        };
        self.record_save(SaveReceipt { document: SaveDocument::Notebook(key.to_owned()), version, reason: SaveReason::Explicit, save_as, outcome }, target);
    }

    pub(super) fn save_revision(&self, scheme: &str, path: &Path) -> Option<(u32, u32)> {
        self.editors.model(scheme, path).map(|editor| (editor.model_id, editor.text_model().version_id))
    }

    pub(super) fn text_save_outcome(&mut self, revision: (u32, u32), reason: SaveReason, save_as: bool, outcome: SaveOutcome) {
        let (revision, save_as) = match self.text_files.save_as_targets.get(&revision.0) {
            // The final receipt belongs to the source, after the editor transition.
            Some(_) if outcome == SaveOutcome::Written => return,
            Some(&source) => (source, true),
            None => (revision, save_as),
        };
        let (id, version) = revision;
        self.record_save(SaveReceipt { document: SaveDocument::Text(id), version: version.into(), reason, save_as, outcome }, Some(revision));
    }

    pub(super) fn register_text_file_commands(&mut self) {
        // fileCommands.ts NEW_UNTITLED_FILE_COMMAND_ID.
        self.commands.register("workbench.action.files.newUntitledFile", |workbench, args, window, cx| {
            let language = args.first().and_then(|args| args["languageId"].as_str()).map(str::to_string);
            workbench.open_untitled(language, window, cx);
            Outcome::done()
        });
        self.commands.register("workbench.action.files.saveAs", |workbench, args, _, cx| {
            // The editor a tab menu passes, else the active one.
            let Some(editor) = workbench.context_editor(&args).map(|index| workbench.editors.tab_model(index)) else { return Outcome::done() };
            let (scheme, path) = (editor.document().scheme.clone(), editor.document().path.clone());
            if scheme == crate::notebook::NOTEBOOK_EDITOR_SCHEME {
                let saved = workbench.save_notebook_as(&path.to_string_lossy(), cx);
                return when_saved(vec![saved], |_| Value::Null, cx);
            }
            let saved = workbench.save_as(scheme, path, SaveOptions { force: true, ..SaveOptions::default() }, cx);
            when_saved(vec![saved], |_| Value::Null, cx)
        });
        self.commands.register("workbench.action.files.saveWithoutFormatting", |workbench, _, _, cx| {
            let Some(editor) = workbench.editors.active() else { return Outcome::done() };
            let (scheme, path) = (editor.document().scheme.clone(), editor.document().path.clone());
            if scheme == crate::notebook::NOTEBOOK_EDITOR_SCHEME {
                let saved = workbench.save_notebook_editor(&path.to_string_lossy(), cx);
                return when_saved(vec![saved], |_| Value::Null, cx);
            }
            let saved = workbench.save_model_with(scheme, path, SaveReason::Explicit, SaveOptions { force: true, skip_participants: true, ..SaveOptions::default() }, cx);
            when_saved(vec![saved], |_| Value::Null, cx)
        });
        // The actions of the save error message, on the model of the URI they carry.
        self.commands.register("workbench.files.action.saveModel", |workbench, args, _, cx| {
            workbench.run_on_model(&args, cx, |workbench, scheme, path, cx| workbench.save_model_with(scheme, path, SaveReason::Explicit, SaveOptions { force: true, ..SaveOptions::default() }, cx))
        });
        self.commands.register("workbench.files.action.saveUtf8", |workbench, args, _, cx| {
            workbench.run_on_model(&args, cx, |workbench, scheme, path, cx| {
                let model = workbench.editors.model_mut(&scheme, &path).expect("run_on_model");
                model.document_mut().encoding = encoding::UTF8.into();
                workbench.host.send("ExtHostDocuments", "$acceptEncodingChanged", vec![model.document().uri(), json!(encoding::UTF8)]);
                workbench.save_model_with(scheme, path, SaveReason::Explicit, SaveOptions { force: true, ..SaveOptions::default() }, cx)
            })
        });
        self.commands.register("workbench.files.action.saveUtf8Copy", |workbench, args, _, cx| {
            workbench.run_on_model(&args, cx, |workbench, scheme, path, cx| {
                workbench.save_as(scheme, path, SaveOptions { force: true, utf8_copy: true, ..SaveOptions::default() }, cx)
            })
        });
        self.commands.register("workbench.files.action.cancelEncodingSave", |workbench, args, _, cx| {
            if let Some((scheme, path)) = args.first().and_then(|uri| uri_parts(uri).ok()) {
                workbench.close_save_error(&uri_string(scheme, &path), cx);
            }
            Outcome::done()
        });
        self.commands.register("workbench.files.action.saveIgnoreModifiedSince", |workbench, args, _, cx| {
            let options = SaveOptions { force: true, ignore_modified_since: true, ..SaveOptions::default() };
            workbench.run_on_model(&args, cx, move |workbench, scheme, path, cx| workbench.save_model_with(scheme, path, SaveReason::Explicit, options, cx))
        });
        self.commands.register("workbench.files.action.unlock", |workbench, args, _, cx| {
            let options = SaveOptions { force: true, unlock: true, ..SaveOptions::default() };
            workbench.run_on_model(&args, cx, move |workbench, scheme, path, cx| workbench.save_model_with(scheme, path, SaveReason::Explicit, options, cx))
        });
        self.commands.register("workbench.files.action.saveModelElevated", |workbench, args, _, cx| {
            let options = SaveOptions { force: true, elevated: true, unlock: args.get(1) == Some(&json!(true)), ..SaveOptions::default() };
            workbench.run_on_model(&args, cx, move |workbench, scheme, path, cx| workbench.save_model_with(scheme, path, SaveReason::Explicit, options, cx))
        });
        self.commands.register("workbench.files.action.saveModelAs", |workbench, args, _, cx| {
            workbench.run_on_model(&args, cx, |workbench, scheme, path, cx| workbench.save_as(scheme, path, SaveOptions { force: true, ..SaveOptions::default() }, cx))
        });
        self.commands.register("workbench.files.action.revertModel", |workbench, args, _, cx| {
            let Some((scheme, path)) = args.first().and_then(|uri| uri_parts(uri).ok()).map(|(scheme, path)| (scheme.to_string(), path)) else { return Outcome::done() };
            if let Err(error) = workbench.revert_text_file(&scheme, &path, cx) {
                workbench.notify_error(error);
            }
            Outcome::done()
        });
    }

    fn run_on_model(&mut self, args: &[Value], cx: &mut Context<Self>, run: impl FnOnce(&mut Self, String, PathBuf, &mut Context<Self>) -> oneshot::Receiver<bool>) -> Outcome {
        let Some((scheme, path)) = args.first().and_then(|uri| uri_parts(uri).ok()).map(|(scheme, path)| (scheme.to_string(), path)) else { return Outcome::done() };
        if self.editors.model(&scheme, &path).is_none() {
            return Outcome::done();
        }
        let saved = run(self, scheme, path, cx);
        when_saved(vec![saved], |_| Value::Null, cx)
    }

    /// `editorService.openEditor({ resource: undefined, options: { pinned: true }, languageId })`: a new untitled model.
    pub(super) fn open_untitled(&mut self, language: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let path = (1..).map(|n| PathBuf::from(format!("Untitled-{n}"))).find(|path| self.editors.model("untitled", path).is_none()).expect("a free name");
        let language = self.untitled_language(language);
        let document = TextDocument::untitled(&path, "", language.as_deref(), &self.languages, &self.settings.lock().unwrap());
        self.leave_locked_group("untitled", &path);
        self.editors.open(document, false);
        window.focus(&self.editor_focus, cx);
        self.editors_changed(cx);
    }

    /// untitledTextEditorService.ts `massageOptions` for a model without an associated file: `language`, else
    /// `files.defaultLanguage` (`${activeEditorLanguage}` the active editor's language); unknown ids are plain text.
    pub(super) fn untitled_language(&self, language: Option<String>) -> Option<String> {
        let configured = || self.settings.lock().unwrap().get_value(Some("files.defaultLanguage"), &Overrides::default()).and_then(|value| value.as_str().map(str::to_string));
        let language = language.or_else(configured).filter(|language| !language.is_empty());
        let language = match language.as_deref() {
            Some("${activeEditorLanguage}") => self.editors.active().map(|editor| editor.document().language_id.clone()),
            _ => language,
        };
        language.filter(|id| self.languages.is_registered(id))
    }

    /// A model of a disk provider's resource (`on_disk`), its stat kept for the save conflict check.
    pub(super) fn read_document(&mut self, scheme: &str, path: &Path) -> std::io::Result<TextDocument> {
        files::unc::check_unc_access(path)?;
        let bytes = std::fs::read(path)?;
        Ok(TextDocument::from_bytes(scheme, path, &bytes, None, &self.languages, &self.settings.lock().unwrap()))
    }

    /// A file editor's model as `TextFileEditor.setInput` resolves it: a file over `workbench.editorLargeFileConfirmation`
    /// (unless `unlimited`, Open Anyway), one that seems binary (unless `as_text`) or one that does not read is an
    /// empty model with its `OpenError`, which the editor placeholder shows.
    pub(super) fn read_file_editor_document(&mut self, scheme: &str, path: &Path, unlimited: bool, as_text: bool) -> TextDocument {
        let settings = self.settings.clone();
        let settings = settings.lock().unwrap();
        let empty = |error| TextDocument { open_error: Some(error), ..TextDocument::from_text(scheme, path, "", "utf8".into(), None, &self.languages, &settings) };
        let overrides = Overrides { resource: Some(path), ..Overrides::default() };
        let limit_mb = settings.get_value(Some("workbench.editorLargeFileConfirmation"), &overrides).and_then(|value| value.as_f64()).unwrap_or(1024.);
        if files::unc::check_unc_access(path).is_err() {
            return empty(OpenError::Failed);
        }
        if let Ok(metadata) = std::fs::metadata(path)
            && !unlimited
            && metadata.len() as f64 > limit_mb * 1024. * 1024.
        {
            return empty(OpenError::TooLarge(metadata.len()));
        }
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return empty(OpenError::NotFound),
            Err(_) => return empty(OpenError::Failed),
        };
        if !as_text && encoding::detect(&bytes).seems_binary {
            return empty(OpenError::Binary(bytes.len() as u64));
        }
        let document = TextDocument::from_bytes(scheme, path, &bytes, None, &self.languages, &settings);
        match as_text {
            // binaryFileEditor.ts `setPreferredLanguageId(BINARY_TEXT_FILE_MODE)`.
            true => TextDocument { disk_version: document.disk_version, ..TextDocument::from_text(scheme, path, &encoding::decode(&bytes, &document.encoding), document.encoding, Some(BINARY_TEXT_FILE_MODE), &self.languages, &settings) },
            false => document,
        }
    }

    /// Like textFileEditorModel.ts save() for an unresolved model. A placeholder's
    /// empty text never represents the contents of the underlying resource.
    fn reject_unresolved_save(&mut self, scheme: &str, path: &Path) -> bool {
        if !self.editors.model(scheme, path).is_some_and(|model| model.document().open_error.is_some()) {
            return false;
        }
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        self.notify(Notification::new(Severity::Warning, crate::nls::format("Cannot save '{0}' because it was not opened successfully. No file was written.", &[&name])));
        true
    }

    /// `textFileService.save` of a model: an untitled one asks for a path (Save As), a read-only one is not saved, a
    /// clean one is written only with `force`; save participants run first unless skipped. The receiver answers
    /// whether the model was saved.
    pub(super) fn save_model_with(&mut self, scheme: String, path: PathBuf, reason: SaveReason, options: SaveOptions, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        if self.reject_unresolved_save(&scheme, &path) {
            if let Some(key) = self.save_revision(&scheme, &path) {
                self.text_save_outcome(key, reason, false, SaveOutcome::Rejected);
            }
            let (sender, receiver) = oneshot::channel();
            let _ = sender.send(false);
            return receiver;
        }
        if scheme == SEARCH_EDITOR_SCHEME {
            return match reason {
                SaveReason::Explicit => self.save_search_editor(path, cx),
                _ => self.save_search_editor_with(path, reason, false, cx),
            };
        }
        if scheme == "untitled" {
            return self.save_untitled(path, options, cx);
        }
        if scheme == super::url_actions::TRUSTED_DOMAINS_SCHEME {
            return self.save_trusted_domains(&path, cx);
        }
        if scheme == super::webview_panels::WEBVIEW_PANEL_SCHEME {
            return self.save_custom_document(&path, cx);
        }
        let (sender, receiver) = oneshot::channel();
        if let Some(target) = self.editors.model(&scheme, &path) {
            let key = (target.model_id, target.text_model().version_id);
            let staged = self.text_files.save_as_targets.get(&target.model_id);
            let valid = match (staged, options.save_as_target) {
                (Some(&(source, version)), Some(id)) if target.model_id == id => self.editors.all_editors().any(|m| m.model_id == source && m.text_model().version_id == version),
                (None, None) => true,
                _ => false,
            };
            if !valid || (!self.text_files.pending_writes.is_empty() && self.text_files.pending_writes.contains(&(scheme.clone(), path.clone()))) {
                self.text_save_outcome(key, reason, false, SaveOutcome::Superseded);
                let _ = sender.send(false);
                return receiver;
            }
        }
        let Some(model) = self.editors.model_mut(&scheme, &path) else {
            let _ = sender.send(false);
            return receiver;
        };
        let key = (model.model_id, model.text_model().version_id);
        if !options.force && !model.is_dirty() {
            self.text_save_outcome(key, reason, false, SaveOutcome::Unchanged);
            let _ = sender.send(true);
            return receiver;
        }
        // textFileEditorModel.ts `doSave`: the edits so far undo as one step back to the saved text.
        model.push_undo_stop();
        if self.readonly(&scheme, &path).is_some() {
            self.text_save_outcome(key, reason, false, SaveOutcome::Rejected);
            let _ = sender.send(false);
            return receiver;
        }
        if !options.skip_participants && !options.skip_code_actions
            && let Some(actions) = self.code_actions_on_save(&scheme, &path, reason, cx)
        {
            return self.save_after_participant(scheme, path, reason, SaveOptions { skip_code_actions: true, ..options }, actions, cx);
        }
        if !options.skip_participants {
            if let Some(format) = self.format_on_save(&scheme, &path, reason, cx) {
                return self.save_after_participant(scheme, path, reason, SaveOptions { skip_participants: true, ..options }, format, cx);
            }
            self.run_save_participants(&scheme, &path, reason, SavePhase::All, cx);
        }
        let editor = self.editors.model(&scheme, &path).expect("participants keep the model");
        let stamp = WriteStamp { revision: (editor.model_id, editor.text_model().version_id), alternative: editor.alternative_version_id(), reason };
        let Some(bytes) = editor.saved_bytes() else {
            self.text_save_outcome(stamp.revision, reason, false, SaveOutcome::Rejected);
            self.warn_lossy_save(&scheme, &path, false);
            cx.notify();
            let _ = sender.send(false);
            return receiver;
        };
        if scheme == "file" && options.elevated {
            let version_written = disk_version(&bytes);
            let expected = editor.document().disk_version;
            self.text_files.pending_writes.insert((scheme.clone(), path.clone()));
            let write = cx.background_executor().spawn({
                let path = path.clone();
                async move {
                    if !options.ignore_modified_since {
                        atomic::check_version(&path, expected)?;
                    }
                    write_elevated(&path, &bytes, options.unlock, expected)
                }
            });
            cx.spawn(async move |workbench, cx| {
                let written = write.await;
                let saved = workbench.update(cx, |workbench, cx| {
                    workbench.text_files.pending_writes.remove(&(scheme.clone(), path.clone()));
                    if written.is_ok() && let Some(model) = workbench.editors.model_mut(&scheme, &path).filter(|model| model.model_id == stamp.revision.0) {
                        model.document_mut().disk_version = Some(version_written);
                    }
                    workbench.finish_write(&scheme, &path, stamp, written, cx)
                });
                let _ = sender.send(saved.unwrap_or(false));
            })
            .detach();
            return receiver;
        }
        if on_disk(&scheme) {
            let language_id = editor.document().language_id.clone();
            let mut conflict = None;
            let written = self.write_text_file(&scheme, &path, &language_id, &bytes, options, &mut conflict);
            #[cfg(feature = "jde-preview")]
            if let Some(disk) = conflict
                && matches!(written, Err(SaveError::ModifiedSince))
                && reason == SaveReason::Explicit && options.save_as_target.is_none()
                && !self.skip_dialogs && self.dialogs.is_empty()
                && self.editors.active_diff().is_none()
                && self.editors.active().is_some_and(|editor| editor.model_id == stamp.revision.0)
            {
                self.text_save_outcome(stamp.revision, reason, false, SaveOutcome::Conflict);
                self.prompt_disk_conflict(scheme, path, stamp.revision, disk, cx);
                let _ = sender.send(false);
                return receiver;
            }
            let saved = self.finish_write(&scheme, &path, stamp, written, cx);
            let _ = sender.send(saved);
            return receiver;
        }
        self.text_files.pending_writes.insert((scheme.clone(), path.clone()));
        let write = self.host.run_files(FileJob::Write(resource(&editor.document().uri()), bytes));
        cx.spawn(async move |workbench, cx| {
            let written = match write.await {
                Ok(result) => result.map(drop).map_err(|error| SaveError::Other(error.to_string())),
                Err(_) => Err(SaveError::Other(crate::nls::tr("Canceled").to_string())),
            };
            let saved = workbench.update(cx, |workbench, cx| {
                workbench.text_files.pending_writes.remove(&(scheme.clone(), path.clone()));
                workbench.finish_write(&scheme, &path, stamp, written, cx)
            });
            let _ = sender.send(saved.unwrap_or(false));
        })
        .detach();
        receiver
    }

    /// The caller can close a tab only if the answer belongs to this exact revision.
    fn finish_write(&mut self, scheme: &str, path: &Path, stamp: WriteStamp, written: Result<(), SaveError>, cx: &mut Context<Self>) -> bool {
        if self.save_revision(scheme, path) != Some(stamp.revision) {
            // Preserve the undo baseline for a completed older write, never for a reopened model.
            if written.is_ok() && let Some(model) = self.editors.model_mut(scheme, path).filter(|m| m.model_id == stamp.revision.0) {
                model.mark_saved_at(stamp.alternative);
                cx.notify();
            }
            self.text_save_outcome(stamp.revision, stamp.reason, false, SaveOutcome::Superseded);
            return false;
        }
        let outcome = match written {
            Ok(()) => SaveOutcome::Written,
            Err(SaveError::ModifiedSince) => SaveOutcome::Conflict,
            Err(_) => SaveOutcome::Rejected,
        };
        let saved = self.finish_save(scheme, path, stamp.alternative, written, cx);
        self.text_save_outcome(stamp.revision, stamp.reason, false, outcome);
        saved
    }

    /// fileService.ts `validateWriteFile`: compare actual bytes even when size and mtime match.
    fn write_text_file(&mut self, scheme: &str, path: &Path, language_id: &str, bytes: &[u8], options: SaveOptions, conflict: &mut Option<[u8; 32]>) -> Result<(), SaveError> {
        files::unc::check_unc_access(path).map_err(|error| SaveError::Other(files::unc::provider_message(&error)))?;
        let overrides = Overrides { resource: Some(path), override_identifier: Some(language_id) };
        let resolution = self.settings.lock().unwrap().get_value(Some("files.saveConflictResolution"), &overrides);
        let confirmed = options.destination.filter(|_| cfg!(feature = "jde-preview") && options.save_as_target.is_none());
        let protect = confirmed.is_some() || options.save_as_target.is_some() || (!options.ignore_modified_since && resolution != Some(json!("overwriteFileOnDisk")));
        let expected = confirmed.unwrap_or_else(|| self.editors.model(scheme, path).and_then(|model| model.document().disk_version));
        if options.unlock {
            if protect {
                atomic::check_version(path, expected)?;
            }
            unlock(path).map_err(|error| write_error(path, error, true))?;
        }
        if scheme == files::user_data::SCHEME && let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| write_error(path, error, options.unlock))?;
        }
        atomic::write(path, bytes, |target| {
            if protect {
                // Reuse the digest at the atomic write boundary for the confirmation.
                let current = atomic::current_version(target)?;
                if current != expected {
                    *conflict = current;
                    return Err(SaveError::ModifiedSince);
                }
            }
            Ok(())
        }, options.unlock)?;
        self.editors.model_mut(scheme, path).expect("the model being saved").document_mut().disk_version = Some(disk_version(bytes));
        Ok(())
    }

    /// The model is clean up to the version that was written, and the host hears it was saved; a failed save shows
    /// the save error message.
    pub(super) fn finish_save(&mut self, scheme: &str, path: &Path, version: u32, written: Result<(), SaveError>, cx: &mut Context<Self>) -> bool {
        let uri = uri_string(scheme, path);
        if let Err(error) = written {
            self.show_save_error(scheme, path, error);
            cx.notify();
            return false;
        }
        self.close_save_error(&uri, cx);
        self.text_files.orphaned.remove(path);
        // An editor closed while its model was written has nothing left to mark.
        let Some(model) = self.editors.model_mut(scheme, path) else { return true };
        let was_dirty = model.is_dirty();
        model.mark_saved_at(version);
        let became_clean = was_dirty && !model.is_dirty();
        let model = self.editors.model(scheme, path).expect("found above");
        self.host.send_saved(&self.editors, model, became_clean);
        // storedFileWorkingCopy.ts saves only a dirty model, and only those saves reach the history tracker.
        if on_disk(scheme) && was_dirty {
            self.add_local_history_entry(scheme, path, cx);
        }
        cx.notify();
        true
    }

    /// Keep a failed save dirty. A Save As retry picks the destination again, so a delayed
    /// response cannot silently replace a file changed since the original dialog.
    pub(super) fn warn_lossy_save(&mut self, scheme: &str, path: &Path, copy: bool) {
        let Some(editor) = self.editors.model(scheme, path) else { return };
        let document = editor.document();
        let uri = document.uri_string();
        let args = vec![document.uri()];
        let action = |id: &str, label: &str| Action { id: id.into(), label: label.into(), run: Run::Command(id.into(), args.clone()) };
        let mut notification = Notification::new(Severity::Warning, crate::nls::format("Some characters in '{0}' cannot be represented in {1}. No file was written.", &[&document.name(), &document.encoding]));
        notification.primary = vec![
            if copy { action("workbench.files.action.saveUtf8Copy", crate::nls::tr("Save a UTF-8 Copy...")) } else { action("workbench.files.action.saveUtf8", crate::nls::tr("Save as UTF-8")) },
            action("workbench.files.action.cancelEncodingSave", crate::nls::tr("Cancel")),
        ];
        notification.id = Some(uri.clone());
        drop(document);
        if let Some(key) = self.notify(notification) {
            self.text_files.save_errors.insert(uri, key);
        }
    }

    /// textFileSaveErrorHandler.ts `onSaveError`: one message per model, with the actions that resolve it.
    fn show_save_error(&mut self, scheme: &str, path: &Path, error: SaveError) {
        let uri = uri_string(scheme, path);
        let uri_value = match self.editors.model(scheme, path) {
            Some(model) => model.document().uri(),
            None => json!({ "$mid": 1, "scheme": scheme, "authority": "", "path": path, "query": "", "fragment": "" }),
        };
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let action = |id: &str, label: &str| Action { id: id.into(), label: label.into(), run: Run::Command(id.into(), vec![uri_value.clone()]) };
        let mut notification = match error {
            // A save from the opened conflict editor shows its help again (`activeConflictResolutionResource`).
            SaveError::ModifiedSince if self.active_conflict_resolution_path().is_some_and(|conflict| conflict == path) => {
                return self.show_conflict_editor_help(&uri, true);
            }
            SaveError::ModifiedSince => {
                let message = crate::nls::format("Failed to save '{0}': The content of the file is newer. Please compare your version with the file contents or overwrite the content of the file with your changes.", &[&name]);
                let mut notification = Notification::new(Severity::Error, message);
                notification.primary = vec![action("workbench.files.action.resolveConflict", crate::nls::tr("Compare")), action("workbench.files.action.saveIgnoreModifiedSince", crate::nls::tr("Overwrite"))];
                let configure = Run::Command("workbench.action.openSettings".into(), vec![json!("files.saveConflictResolution")]);
                notification.secondary = vec![Action { id: "workbench.files.action.configureSaveConflict".into(), label: crate::nls::tr("Configure").into(), run: configure }];
                notification
            }
            error => {
                let elevated = |label: &str, unlock: bool| Action {
                    id: "workbench.files.action.saveModelElevated".into(),
                    label: label.into(),
                    run: Run::Command("workbench.files.action.saveModelElevated".into(), vec![uri_value.clone(), json!(unlock)]),
                };
                let (message, first) = match error {
                    SaveError::WriteLocked { tried_unlock: true } => {
                        (crate::nls::format("Failed to save '{0}': File is read-only. Select 'Overwrite as Sudo' to retry as superuser.", &[&name]), elevated(crate::nls::tr("Overwrite as Sudo..."), true))
                    }
                    SaveError::WriteLocked { tried_unlock: false } => {
                        (crate::nls::format("Failed to save '{0}': File is read-only. Select 'Overwrite' to attempt to make it writeable.", &[&name]), action("workbench.files.action.unlock", crate::nls::tr("Overwrite")))
                    }
                    SaveError::PermissionDenied => {
                        (crate::nls::format("Failed to save '{0}': Insufficient permissions. Select 'Retry as Sudo' to retry as superuser.", &[&name]), elevated(crate::nls::tr("Retry as Sudo..."), false))
                    }
                    SaveError::Other(message) => (crate::nls::format("Failed to save '{0}': {1}", &[&name, &message]), action("workbench.files.action.saveModel", crate::nls::tr("Retry"))),
                    SaveError::ModifiedSince => unreachable!("matched above"),
                };
                let mut notification = Notification::new(Severity::Error, message);
                notification.primary = vec![first, action("workbench.files.action.saveModelAs", crate::nls::tr("Save As...")), action("workbench.files.action.revertModel", crate::nls::tr("Revert"))];
                notification
            }
        };
        // `id: hash(model.resource)`: a new error replaces the model's last message (#121539).
        notification.id = Some(uri.clone());
        if let Some(key) = self.notify(notification) {
            self.text_files.save_errors.insert(uri, key);
        }
    }

    /// `onFileSavedOrReverted`: the model's save error message closes.
    fn close_save_error(&mut self, uri: &str, cx: &mut Context<Self>) {
        let Some(key) = self.text_files.save_errors.remove(uri) else { return };
        self.in_window(cx, move |workbench, window, cx| workbench.close_notification(key, window, cx));
    }

    /// Runs `run` with the workbench's window, for work a caller without one must do there.
    pub(super) fn in_window(&self, cx: &mut Context<Self>, run: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static) {
        cx.spawn(async move |_, cx| {
            let window = cx.update(|cx| cx.windows().into_iter().find_map(|window| window.downcast::<Workbench>()));
            if let Some(window) = window {
                let _ = window.update(cx, |workbench, window, cx| run(workbench, window, cx));
            }
        })
        .detach();
    }

    /// `textFileService.save` of an untitled model: to its associated file, else to the path picked in the save dialog.
    fn save_untitled(&mut self, path: PathBuf, options: SaveOptions, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let associated_file = self.editors.model("untitled", &path).expect("saving an open model").text_model().associated_file;
        match associated_file {
            true => self.save_as_to("untitled".into(), path.clone(), path, options, cx),
            false => self.save_as("untitled".into(), path, options, cx),
        }
    }

    /// `saveAs` without a target: the save dialog at `suggestSavePath`, then the save to the picked path.
    pub(super) fn save_as(&mut self, scheme: String, path: PathBuf, options: SaveOptions, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let revision = self.save_revision(&scheme, &path);
        if self.reject_unresolved_save(&scheme, &path) {
            if let Some(key) = revision {
                self.text_save_outcome(key, SaveReason::Explicit, true, SaveOutcome::Rejected);
            }
            let (sender, receiver) = oneshot::channel();
            let _ = sender.send(false);
            return receiver;
        }
        if scheme == super::webview_panels::WEBVIEW_PANEL_SCHEME {
            return self.save_custom_document_as(&path, cx);
        }
        if scheme == SEARCH_EDITOR_SCHEME {
            return self.save_search_editor_with(path, SaveReason::Explicit, true, cx);
        }
        let (sender, receiver) = oneshot::channel();
        let suggested = self.suggest_save_path(&scheme, &path);
        let picked = self.pick_file_to_save(suggested, cx);
        cx.spawn(async move |workbench, cx| {
            let target = picked.await.ok().flatten();
            let saved = workbench.update(cx, |workbench, cx| {
                let revision = revision?;
                let Some(target) = target else {
                    workbench.text_save_outcome(revision, SaveReason::Explicit, true, SaveOutcome::Cancelled);
                    return None;
                };
                if workbench.save_revision(&scheme, &path) != Some(revision) {
                    workbench.text_save_outcome(revision, SaveReason::Explicit, true, SaveOutcome::Superseded);
                    return None;
                }
                Some(workbench.save_as_to(scheme, path, target, options, cx))
            });
            let saved = match saved {
                Ok(Some(saved)) => saved.await.unwrap_or(false),
                _ => false,
            };
            let _ = sender.send(saved);
        })
        .detach();
        receiver
    }

    /// `saveAs(source, target)`: a read-only target asks to save anyway, an untitled model's associated file that
    /// exists asks to be replaced (#67946); the source's own file saves in place.
    fn save_as_to(&mut self, scheme: String, path: PathBuf, target: PathBuf, options: SaveOptions, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let same_file = on_disk(&scheme) && (path == target || (files::unc::check_unc_access(&target).is_ok()
            && files::unc::check_unc_access(&path).is_ok()
            && std::fs::canonicalize(&target).is_ok_and(|to| std::fs::canonicalize(&path).is_ok_and(|from| to == from))));
        if same_file {
            if options.utf8_copy && let Some(model) = self.editors.model_mut(&scheme, &path) {
                model.document_mut().encoding = encoding::UTF8.into();
            }
            return self.save_model_with(scheme, path, SaveReason::Explicit, SaveOptions { force: true, ..options }, cx);
        }
        let readonly = self.readonly("file", &target).is_some();
        let associated = scheme == "untitled" && self.editors.model(&scheme, &path).is_some_and(|model| model.text_model().associated_file);
        let replace = associated && target == path && target.exists();
        let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let folder = target.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
        let (sender, receiver) = oneshot::channel();
        let Some(source) = self.save_revision(&scheme, &path) else {
            let _ = sender.send(false);
            return receiver;
        };
        let version = files::unc::check_unc_access(&target)
            .map_err(|error| SaveError::Other(files::unc::provider_message(&error)))
            .and_then(|_| atomic::current_version(&target));
        let destination = match version {
            Ok(hash) => hash,
            Err(error) => {
                self.show_save_error("file", &target, error);
                self.text_save_outcome(source, SaveReason::Explicit, true, SaveOutcome::Rejected);
                let _ = sender.send(false);
                return receiver;
            }
        };
        let options = SaveOptions { destination: Some(destination), ..options };
        let skip_dialogs = self.skip_dialogs;
        let this = cx.entity().downgrade();
        self.in_window(cx, move |_, window, cx| {
            let readonly_message = (readonly && !skip_dialogs).then(|| (crate::nls::format("'{0}' is marked as read-only. Do you want to save anyway?", &[&name]), crate::nls::tr("Paths can be configured as read-only via settings.").to_owned(), crate::nls::tr("Save Anyway")));
            let replace_message = (replace && !skip_dialogs).then(|| {
                let detail = crate::nls::format("A file or folder with the name '{0}' already exists in the folder '{1}'. Replacing it will overwrite its current contents.", &[&name, &folder]);
                (crate::nls::format("'{0}' already exists. Do you want to replace it?", &[&name]), detail, crate::nls::tr("Replace"))
            });
            window
                .spawn(cx, async move |cx| {
                    // textFileService.ts `saveAs`: `confirmMakeWriteable` is answered before `confirmOverwrite` asks.
                    for (message, detail, primary) in [readonly_message, replace_message].into_iter().flatten() {
                        let answer = cx.update(|window, cx| crate::dialog::show_message_box(window, crate::dialog::InTests::Confirm, PromptLevel::Warning, &message, Some(&detail), &[primary, crate::nls::tr("Cancel")], None, cx));
                        let confirmed = match answer {
                            Ok(answer) => matches!(answer.await, Ok((0, _))),
                            Err(_) => false,
                        };
                        if !confirmed {
                            let _ = this.update(cx, |workbench, _| workbench.text_save_outcome(source, SaveReason::Explicit, true, SaveOutcome::Cancelled));
                            let _ = sender.send(false);
                            return;
                        }
                    }
                    let saved = this.update(cx, |workbench, cx| {
                        if workbench.save_revision(&scheme, &path) != Some(source) {
                            workbench.text_save_outcome(source, SaveReason::Explicit, true, SaveOutcome::Superseded);
                            return None;
                        }
                        if readonly {
                            workbench.readonly_overrides.insert(("file".into(), target.clone()), false);
                        }
                        Some(workbench.do_save_as(&scheme, &path, target, options, cx))
                    });
                    let result = match saved {
                        Ok(Some(saved)) => saved.await.unwrap_or(false),
                        _ => false,
                    };
                    let _ = sender.send(result);
                })
                .detach();
        });
        receiver
    }

    /// `doSaveAsTextFile` and `editorService.saveAs`: the target's model takes the source's text, encoding, more
    /// specific language, indentation and EOL and is saved; then the source reverts and the target's editor
    /// takes the source editor's place with its cursors and scroll.
    pub(super) fn do_save_as(&mut self, scheme: &str, path: &Path, target: PathBuf, options: SaveOptions, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let (sender, receiver) = oneshot::channel();
        let revision = self.save_revision(scheme, path);
        let reject = |workbench: &mut Self, sender: oneshot::Sender<bool>, receiver, outcome| {
            if let Some(revision) = revision {
                workbench.text_save_outcome(revision, SaveReason::Explicit, true, outcome);
            }
            let _ = sender.send(false);
            receiver
        };
        if self.reject_unresolved_save(scheme, path) || self.reject_unresolved_save("file", &target) {
            return reject(self, sender, receiver, SaveOutcome::Rejected);
        }
        let Some(source) = self.editors.model(scheme, path) else { return reject(self, sender, receiver, SaveOutcome::Rejected) };
        let source_key = (source.model_id, source.text_model().version_id);
        let text = source.document().lines.join(source.document().eol);
        let encoding = if options.utf8_copy { encoding::UTF8.to_owned() } else { source.document().encoding.clone() };
        if !matches!(encoding.as_str(), encoding::UTF8 | encoding::UTF8_WITH_BOM | encoding::UTF16LE | encoding::UTF16BE)
            && encoding::encode_lossless(&text, &encoding, false).is_none()
        {
            self.warn_lossy_save(scheme, path, true);
            return reject(self, sender, receiver, SaveOutcome::Rejected);
        }
        let (language, indentation, eol) = (source.document().language_id.clone(), source.document().indentation, source.document().eol);
        let (selections, scroll) = (source.selections.clone(), source.scroll);
        let previous = if let Some(existing) = self.editors.model("file", &target) {
            if existing.is_dirty() || self.text_files.save_as_targets.contains_key(&existing.model_id) {
                self.notify_error(crate::nls::tr("The destination has unsaved changes. Save it first or choose another name."));
                return reject(self, sender, receiver, SaveOutcome::Rejected);
            }
            if self.editors.all_tabs().any(|editor| editor.model_id == existing.model_id)
                && !self.editors.editors.iter().any(|editor| editor.model_id == existing.model_id)
            {
                self.notify_error(crate::nls::tr("The destination is open in another group. Close that tab or choose a different name."));
                return reject(self, sender, receiver, SaveOutcome::Rejected);
            }
            let doc = existing.document();
            Some((doc.lines.join(doc.eol), doc.encoding.clone(), doc.eol, doc.indentation, doc.language_id.clone()))
        } else {
            let document = match target.try_exists() {
                Ok(true) => self.read_document("file", &target),
                Ok(false) => Ok(TextDocument::from_text("file", &target, "", encoding.clone(), None, &self.languages, &self.settings.lock().unwrap())),
                Err(error) => Err(error),
            };
            match document {
                Ok(document) => {
                    self.editors.open_model(document);
                }
                Err(error) => {
                    self.show_save_error("file", &target, SaveError::Other(error.to_string()));
                    return reject(self, sender, receiver, SaveOutcome::Rejected);
                }
            }
            self.editors_changed(cx);
            None
        };
        let destination = self.editors.model("file", &target).expect("opened above");
        let target_id = destination.model_id;
        if options.destination.is_some_and(|expected| expected != destination.document().disk_version) {
            if previous.is_none() {
                self.editors.models.retain(|model| model.model_id != target_id);
                self.editors_changed(cx);
            }
            self.show_save_error("file", &target, SaveError::ModifiedSince);
            return reject(self, sender, receiver, SaveOutcome::Conflict);
        }
        self.text_files.save_as_targets.insert(target_id, source_key);
        self.update_model("file", &target, &text, false, cx);
        let target_model = self.editors.model_mut("file", &target).expect("opened above");
        target_model.document_mut().encoding = encoding;
        target_model.document_mut().eol = eol;
        target_model.set_indentation(indentation);
        let target_language = target_model.document().language_id.clone();
        if language != PLAINTEXT && target_language == PLAINTEXT {
            self.set_model_language("file", &target, &language, cx);
        }
        let options = SaveOptions { force: true, save_as_target: Some(target_id), ..options };
        let mut saved = self.save_model_with("file".into(), target.clone(), SaveReason::Explicit, options, cx);
        let target_version = self.editors.model("file", &target).map(|editor| editor.text_model().version_id);
        let (scheme, path) = (scheme.to_owned(), path.to_owned());
        let finish = move |workbench: &mut Self, success: bool, cx: &mut Context<Self>| {
            workbench.text_files.save_as_targets.remove(&target_id);
            let Some(dest) = workbench.editors.model("file", &target).filter(|m| m.model_id == target_id) else {
                workbench.text_save_outcome(source_key, SaveReason::Explicit, true, SaveOutcome::Superseded);
                return false;
            };
            let current_target_version = dest.text_model().version_id;
            if !success {
                if previous.is_none() && !workbench.editors.all_tabs().any(|m| m.model_id == target_id) {
                    workbench.editors.models.retain(|model| model.model_id != target_id);
                    workbench.editors_changed(cx);
                } else if Some(current_target_version) == target_version
                    && let Some((text, encoding, eol, indentation, language)) = previous
                {
                    workbench.update_model("file", &target, &text, true, cx);
                    let dest = workbench.editors.model_mut("file", &target).expect("same target");
                    dest.document_mut().encoding = encoding;
                    dest.document_mut().eol = eol;
                    dest.set_indentation(indentation);
                    workbench.set_model_language("file", &target, &language, cx);
                }
                return false;
            }
            if dest.is_dirty() || workbench.save_revision(&scheme, &path) != Some(source_key) {
                workbench.text_save_outcome(source_key, SaveReason::Explicit, true, SaveOutcome::Superseded);
                return false;
            }
            let source_tab = workbench.editors.group_ids_mru().into_iter().find_map(|group| {
                workbench.group_editors(group).iter().position(|editor| editor.model_id == source_key.0).map(|index| (group, index))
            });
            if scheme == "untitled" {
                workbench.revert_untitled(&path, cx);
                workbench.editors.models.retain(|model| !model.document().is("untitled", &path));
            } else if let Err(error) = workbench.revert_text_file(&scheme, &path, cx) {
                workbench.notify_error(error);
                workbench.text_save_outcome(source_key, SaveReason::Explicit, true, SaveOutcome::Rejected);
                return false;
            }
            if let Some((group, source_index)) = source_tab {
                workbench.with_group(group, |workbench| {
                    // A formatter may outlive a tab or group switch. Keep that newer focus.
                    let focused = workbench.editors.active().map(|editor| editor.model_id).filter(|id| *id != source_key.0);
                    workbench.replace_editor_with_model(source_index, &target);
                    let editor = workbench.editors.active_mut().expect("just shown");
                    editor.set_selections(selections);
                    editor.scroll = scroll;
                    if let Some(index) = focused.and_then(|id| workbench.editors.editors.iter().position(|editor| editor.model_id == id)) {
                        workbench.editors.activate(index);
                    }
                });
            }
            workbench.editors_changed(cx);
            let receipt = SaveReceipt {
                document: SaveDocument::Text(source_key.0), version: source_key.1.into(), reason: SaveReason::Explicit, save_as: true, outcome: SaveOutcome::Written,
            };
            workbench.record_save(receipt, Some((target_id, current_target_version)));
            true
        };
        match saved.try_recv() {
            Ok(None) => cx.spawn(async move |workbench, cx| {
                let success = saved.await.unwrap_or(false);
                let result = workbench.update(cx, |workbench, cx| finish(workbench, success, cx));
                let _ = sender.send(result.unwrap_or(false));
            }).detach(),
            result => {
                let _ = sender.send(finish(self, matches!(result, Ok(Some(true))), cx));
            }
        }
        receiver
    }

    /// `replaceEditors`: the editor at `index` closes and `target`'s editor shows in its place, the one already open
    /// moved there.
    fn replace_editor_with_model(&mut self, index: usize, target: &Path) {
        let pinned_target = self.editors.editors.iter().position(|editor| editor.document().is("file", target));
        match pinned_target {
            Some(open) => {
                self.editors.activate(open);
                self.editors.pin(open);
                self.editors.close(index);
            }
            None => {
                self.editors.activate(index);
                let model = self.editors.models.iter().position(|model| model.document().is("file", target)).expect("opened by the save");
                self.editors.show_model(model, false);
                self.editors.close(index);
            }
        }
    }

    /// `suggestSavePath`: an untitled model's associated file; else its name, with the language's extension when
    /// it has none of its own (`suggestFilename`), in the dialog's default folder; a file's own path.
    fn suggest_save_path(&self, scheme: &str, path: &Path) -> PathBuf {
        let Some(model) = self.editors.model(scheme, path) else { return path.to_path_buf() };
        if on_disk(scheme) || model.text_model().associated_file {
            return path.to_path_buf();
        }
        let mut name = crate::untitled::name(model, self.untitled_names_from_content());
        if name.contains('/') || name.starts_with('.') && name.chars().all(|char| char == '.') {
            name = model.document().name();
        }
        let language = &model.document().language_id;
        let name = match language != PLAINTEXT {
            true => self.languages.suggest_file_name(language, &name),
            false => name,
        };
        self.default_file_path().join(name)
    }

    /// textFileEditorModel.ts `onDidChangeFilesAssociation`: a file model without a picked language takes the one
    /// its name and first line give now.
    pub(super) fn files_associations_changed(&mut self, cx: &mut Context<Self>) {
        let associations = self.settings.lock().unwrap().get_value(Some("files.associations"), &Overrides::default()).unwrap_or_default();
        let mut changed = Vec::new();
        for model in self.editors.all_editors().filter(|model| on_disk(&model.document().scheme)) {
            let document = &model.document();
            if self.text_files.preferred_languages.contains(&(document.scheme.clone(), document.path.clone())) {
                continue;
            }
            let configured = crate::languages::Languages::configured_language(&associations, &document.path);
            let language = configured.unwrap_or_else(|| self.languages.language_of(&document.path, &document.lines[0]).to_string());
            if language != document.language_id {
                changed.push((document.scheme.clone(), document.path.clone(), language));
            }
        }
        for (scheme, path, language) in changed {
            self.set_model_language(&scheme, &path, &language, cx);
        }
    }

    /// labels.ts: an untitled model named by its content has its resource path as its label's description.
    pub(super) fn untitled_description(&self, editor: &OpenEditor) -> Option<String> {
        if editor.document().scheme != "untitled" || editor.text_model().associated_file {
            return None;
        }
        let path = editor.document().path.to_string_lossy().into_owned();
        (crate::untitled::name(editor, self.untitled_names_from_content()) != path).then_some(path)
    }

    /// `workbench.editor.untitled.labelFormat` is `content`.
    pub(super) fn untitled_names_from_content(&self) -> bool {
        self.settings.lock().unwrap().get_value(Some("workbench.editor.untitled.labelFormat"), &Overrides::default()) != Some(json!("name"))
    }

    /// `textFileService.revert` of a file's model: read again in its encoding (`forceResolveFromFile`) and clean; a
    /// file that is gone leaves the text and only cleans the model.
    pub(super) fn revert_text_file(&mut self, scheme: &str, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        self.revert_text_file_checked(scheme, path, None, cx)
    }

    pub(super) fn revert_text_file_checked(&mut self, scheme: &str, path: &Path, expected: Option<[u8; 32]>, cx: &mut Context<Self>) -> Result<(), String> {
        if !on_disk(scheme) {
            if let Some(model) = self.editors.model_mut(scheme, path) {
                model.mark_saved();
            }
            return Ok(());
        }
        let Some(model) = self.editors.model(scheme, path) else { return Ok(()) };
        let (was_dirty, encoding) = (model.is_dirty(), model.document().encoding.clone());
        let sent = match files::unc::check_unc_access(path).and_then(|()| std::fs::read(path)) {
            Ok(bytes) => {
                let disk = disk_version(&bytes);
                if expected.is_some_and(|version| disk != version) {
                    return Err(if crate::nls::is_russian() { "Файл снова изменился на диске. Сравните версии ещё раз." } else { "The file changed on disk again. Compare the versions again." }.into());
                }
                let sent = self.update_model(scheme, path, &encoding::decode(&bytes, &encoding), true, cx);
                self.editors.model_mut(scheme, path).expect("found above").document_mut().disk_version = Some(disk);
                sent
            }
            Err(error) if expected.is_none() && error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(crate::nls::format("Unable to read file '{0}' ({1})", &[&path.display().to_string(), &error.to_string()])),
        };
        let model = self.editors.model_mut(scheme, path).expect("found above");
        model.mark_saved();
        if was_dirty && !sent {
            let model = self.editors.model(scheme, path).expect("found above");
            self.host.send_dirty_state(&self.editors, model, false);
        }
        self.close_save_error(&uri_string(scheme, path), cx);
        cx.notify();
        Ok(())
    }

    /// untitledTextEditorModel.ts `revert`: the text is emptied and the model disposed, also for the extension host;
    /// the caller closes its editor.
    pub(super) fn revert_untitled(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.update_model("untitled", path, "", false, cx);
        let model = self.editors.model_mut("untitled", path).expect("still open");
        let dirty = model.is_dirty();
        model.text_model_mut().associated_file = false;
        model.text_model_mut().host_reference = None;
        if dirty {
            let model = self.editors.model("untitled", path).expect("found above");
            self.host.send_dirty_state(&self.editors, model, false);
        }
    }

    /// `modelService.updateModel`: between undo stops, the model takes the text's EOL and one edit over the lines
    /// that differ (`_computeEdits`); the same text changes nothing. With `clean` the model is clean after it, before
    /// the host hears the change (textFileEditorModel.ts `ignoreDirtyOnModelContentChange`). Answers whether the
    /// host heard a change.
    pub(super) fn update_model(&mut self, scheme: &str, path: &Path, text: &str, clean: bool, cx: &mut Context<Self>) -> bool {
        let model = self.editors.model_mut(scheme, path).expect("the caller found the model");
        let (lines, eol) = crate::editor::split_lines(text);
        let new_eol = eol.unwrap_or(model.document().eol);
        let edit = compute_edits(&model.document().lines, &lines, new_eol);
        let differs = edit.is_some() || new_eol != model.document().eol;
        if differs {
            model.push_undo_stop();
        }
        let eol_change = eol.and_then(|eol| model.push_eol(if eol == "\r\n" { 1 } else { 0 }));
        let change = edit.and_then(|edit| model.execute_edits(vec![(edit.start, edit.end, edit.text, true)], None, EditReason::Unknown("updateModel")));
        if differs {
            model.push_undo_stop();
        }
        if clean {
            model.mark_saved();
        }
        let Some(change) = change.or(eol_change) else { return false };
        self.model_content_changed(Some(change), crate::workbench::model_events::Cursor::model_change(), cx);
        true
    }

    /// The text file part of `editors_changed`: the host's untitled tab names, the watched folders and visible files
    /// outside them, and the stats of models that are gone.
    pub(super) fn text_files_editors_changed(&mut self) {
        self.host.untitled_names_from_content = self.untitled_names_from_content();
        let models: HashSet<(String, PathBuf)> = self.editors.all_editors().map(|model| (model.document().scheme.clone(), model.document().path.clone())).collect();
        self.text_files.orphaned.retain(|path| models.iter().any(|(scheme, open)| on_disk(scheme) && open == path));
        self.text_files.preferred_languages.retain(|key| models.contains(key));
        self.watch_visible_file();
        let shown = self.editors.active().map(|editor| editor.model_id);
        if shown != std::mem::replace(&mut self.text_files.shown_model, shown) {
            self.warn_large_file();
        }
    }

    /// `WorkspaceWatcher.watchWorkspace`: the folders recursively, minus `files.watcherExclude`; the changes reach
    /// `files_changed`.
    pub fn start_file_watcher(&mut self, cx: &mut Context<Self>) {
        let (sender, mut receiver) = mpsc::unbounded::<Vec<Change>>();
        let mut watcher = match Watcher::new(move |changes| drop(sender.unbounded_send(changes))) {
            Ok(watcher) => watcher,
            Err(error) => return eprintln!("[File Watcher] {error}"),
        };
        watcher.on_error(self.watch_errors.clone());
        let folders = self.workspace().map(|workspace| workspace.folders.as_slice()).unwrap_or_default();
        let watched = crate::extension_host_start::workspace_watches(folders, &self.settings.lock().unwrap());
        for (folder, excludes) in watched {
            self.text_files.next_watch += 1;
            if let Err(error) = watcher.watch(self.text_files.next_watch, &folder, true, &excludes) {
                eprintln!("[File Watcher] {}: {error}", folder.display());
            }
        }
        self.text_files.watcher = Some(watcher);
        self.watch_visible_file();
        cx.spawn(async move |workbench, cx| {
            while let Some(changes) = receiver.next().await {
                if workbench.update(cx, |workbench, cx| workbench.files_changed(changes, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// editorService.ts `handleVisibleEditorsChange`: the visible file outside the folders is watched alone. A file is
    /// inside a folder by URI, so a folder of another scheme, which no disk watcher covers, holds none.
    fn watch_visible_file(&mut self) {
        if self.text_files.watcher.is_none() {
            return;
        }
        let inside = |path: &Path| self.workspace().is_some_and(|workspace| workspace.folders.iter().filter_map(|folder| folder.local_path()).any(|folder| path.starts_with(folder)));
        // A search editor's resource is its backing file (`SearchEditorInput.resource`).
        let visible = self.editors.active().and_then(|editor| match editor.document().scheme.as_str() {
            super::search_editor_view::SEARCH_EDITOR_SCHEME => self.search_editors.get(&editor.document().path).and_then(|search_editor| search_editor.backing_file.clone()),
            scheme if on_disk(scheme) => Some(editor.document().path.clone()),
            _ => None,
        });
        let visible = visible.filter(|path| !inside(path));
        let text_files = &mut self.text_files;
        let watcher = text_files.watcher.as_mut().expect("started above");
        text_files.watched_files.retain(|path, id| {
            let keep = Some(path) == visible.as_ref();
            if !keep {
                watcher.unwatch(*id);
            }
            keep
        });
        if let Some(path) = visible.filter(|path| !text_files.watched_files.contains_key(path)) {
            text_files.next_watch += 1;
            match watcher.watch(text_files.next_watch, &path, false, &[]) {
                Ok(()) => drop(text_files.watched_files.insert(path, text_files.next_watch)),
                Err(error) => eprintln!("[File Watcher] {}: {error}", path.display()),
            }
        }
    }

    /// `onDidFilesChange`: a clean model whose file was updated or added reads it again; a deleted file orphans
    /// its model once it is still gone 100 ms later (#13665), or closes its clean editors with
    /// `workbench.editor.closeOnFileDelete`; a file added back ends the orphan state.
    pub(super) fn files_changed(&mut self, changes: Vec<Change>, cx: &mut Context<Self>) {
        self.search_editor_files_changed(&changes, cx);
        // explorerService.ts `onDidChangeFiles`: the tree reads the disk as it draws, so a file added to or deleted
        // from a folder it shows draws it again.
        if let Some(tree) = self.folder.as_ref() {
            let shown = |folder: &Path| tree.is_expanded(folder) || tree.workspace.folders.iter().any(|root| root.fs_path() == folder);
            if changes.iter().any(|change| change.kind != ChangeType::Updated && change.path.parent().is_some_and(shown)) {
                cx.notify();
            }
        }
        // FileUserDataProvider.handleFileChanges: a disk change reaches the `vscode-userdata` model of the path too.
        let resources = changes.into_iter().flat_map(|change| ["file", files::user_data::SCHEME].map(|scheme| (scheme, change.clone())));
        for (scheme, change) in resources {
            let Some(model) = self.editors.model(scheme, &change.path) else { continue };
            // editorPlaceholder.ts: a missing file's placeholder reopens once the file is there; other placeholders keep no model.
            let open_error = model.document().open_error.clone();
            if let Some(error) = open_error {
                if error == OpenError::NotFound && matches!(change.kind, ChangeType::Added | ChangeType::Updated) {
                    self.reopen_file_editor(scheme, &change.path, false, false, cx);
                }
                continue;
            }
            let dirty = model.is_dirty();
            match change.kind {
                ChangeType::Updated | ChangeType::Added => {
                    if self.text_files.orphaned.remove(&change.path) {
                        cx.notify();
                    }
                    if !dirty {
                        self.reload_model(scheme, &change.path, cx);
                    }
                    if self.editors.model(super::save_conflict::CONFLICT_RESOLUTION_SCHEME, &change.path).is_some() {
                        let _ = self.read_conflict_resolution_model(&change.path, cx);
                    }
                }
                ChangeType::Deleted if !self.text_files.orphaned.contains(&change.path) => {
                    let path = change.path;
                    cx.spawn(async move |workbench, cx| {
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                        if !path.exists() {
                            let _ = workbench.update(cx, |workbench, cx| workbench.file_deleted(scheme, path, cx));
                        }
                    })
                    .detach();
                }
                ChangeType::Deleted => {}
            }
        }
    }

    fn file_deleted(&mut self, scheme: &str, path: PathBuf, cx: &mut Context<Self>) {
        self.file_deleted_from_history(&path);
        let Some(model) = self.editors.model(scheme, &path) else { return };
        let close = !model.is_dirty() && self.settings.lock().unwrap().get_value(Some("workbench.editor.closeOnFileDelete"), &Overrides::default()) == Some(json!(true));
        if close {
            let mut indices: Vec<usize> = (0..self.editors.editors.len()).filter(|index| self.editors.editors[*index].document().is(scheme, &path)).collect();
            indices.reverse();
            for index in indices {
                self.editors.close(index);
            }
            self.editors_changed(cx);
            return;
        }
        self.text_files.orphaned.insert(path);
        cx.notify();
    }

    /// `resolveFromFile` after a change on disk: compare the bytes before replacing a clean model.
    fn reload_model(&mut self, scheme: &str, path: &Path, cx: &mut Context<Self>) {
        let Ok(bytes) = files::unc::check_unc_access(path).and_then(|()| std::fs::read(path)) else { return };
        let disk = disk_version(&bytes);
        if self.editors.model(scheme, path).and_then(|model| model.document().disk_version) == Some(disk) {
            return;
        }
        let encoding = self.editors.model(scheme, path).expect("the caller found the model").document().encoding.clone();
        self.update_model(scheme, path, &encoding::decode(&bytes, &encoding), true, cx);
        self.editors.model_mut(scheme, path).expect("the caller found the model").document_mut().disk_version = Some(disk);
        cx.notify();
    }
}

/// diskFileSystemProvider.ts `toFileSystemProviderWriteError`: no permission on a file without the owner's write
/// bit is `FILE_WRITE_LOCKED`.
fn write_error(path: &Path, error: std::io::Error, tried_unlock: bool) -> SaveError {
    if error.kind() != std::io::ErrorKind::PermissionDenied {
        return SaveError::Other(error.to_string());
    }
    match std::fs::metadata(path) {
        Ok(metadata) if files::disk::write_locked(&metadata) => SaveError::WriteLocked { tried_unlock },
        _ => SaveError::PermissionDenied,
    }
}

#[cfg(unix)]
fn unlock(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.mode() & 0o200 == 0 {
        permissions.set_mode(permissions.mode() | 0o200);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

/// pfs.ts `unlock` on Windows: libuv's chmod clears the read-only attribute.
#[cfg(windows)]
fn unlock(path: &Path) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.readonly() {
        #[expect(clippy::permissions_set_readonly_false, reason = "only the read-only attribute, as libuv's chmod")]
        permissions.set_readonly(false);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

/// nativeHostMainService.ts `writeElevated`: pass data in a private file and paths as quoted
/// arguments to the existing administrator prompt. Never truncate the destination on error.
fn write_elevated(path: &Path, bytes: &[u8], unlock: bool, expected: Option<[u8; 32]>) -> Result<(), SaveError> {
    use std::io::Write;
    let failure = |error: std::io::Error| SaveError::Other(error.to_string());
    let target = match std::fs::symlink_metadata(path) {
        Ok(_) => std::fs::canonicalize(path).map_err(failure)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => path.to_path_buf(),
        Err(error) => return Err(failure(error)),
    };
    let source = std::env::temp_dir().join(format!("jde-elevated-{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_nanos())));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&source).map_err(failure)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let command = r#"do shell script "/bin/sh -eu -c " & quoted form of item 1 of argv & " jde-save " & quoted form of item 2 of argv & " " & quoted form of item 3 of argv & " " & quoted form of item 4 of argv & " " & quoted form of item 5 of argv with administrator privileges"#;
        let mut digest = String::new();
        if let Some(bytes) = expected {
            use std::fmt::Write as _;
            for byte in bytes {
                write!(&mut digest, "{byte:02x}").expect("writing to a string");
            }
        }
        std::process::Command::new("/usr/bin/osascript").args(["-e", "on run argv", "-e", command, "-e", "end run"]).arg(ELEVATED_INSTALL).arg(&source).arg(&target).arg(if unlock { "1" } else { "0" }).arg(digest).output()
    })();
    let _ = std::fs::remove_file(&source);
    let output = result.map_err(failure)?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    if message.contains("JDE_FILE_CHANGED") {
        return Err(SaveError::ModifiedSince);
    }
    const LINK_WARNING: &str = "Use Save As to preserve existing links.";
    Err(SaveError::Other(message.trim().replace(LINK_WARNING, crate::nls::tr(LINK_WARNING))))
}

/// The staged file inherits the original's metadata. A missing target must still be missing
/// when authorization completes. The digest check happens after the user responds.
const ELEVATED_INSTALL: &str = r#"
target=$2
tmp=$(/usr/bin/mktemp "${target%/*}/.jde.XXXXXXXX")
trap '/bin/rm -f "$tmp"' EXIT
if [ -L "$target" ]; then echo JDE_FILE_CHANGED >&2; exit 1; fi
if [ -e "$target" ]; then
    if [ ! -f "$target" ] || [ "$(/usr/bin/stat -f %l "$target")" != 1 ]; then
        echo 'Use Save As to preserve existing links.' >&2; exit 1
    fi
    /bin/cp -p "$target" "$tmp"
else
    /bin/cp -p "$1" "$tmp"
fi
if [ "$3" = 1 ]; then /bin/chmod u+w "$tmp"; fi
/bin/cat "$1" > "$tmp"
if [ -e "$target" ]; then
    actual=$(/usr/bin/shasum -a 256 < "$target")
    if [ "${actual%% *}" != "$4" ]; then echo JDE_FILE_CHANGED >&2; exit 1; fi
elif [ -n "$4" ]; then
    echo JDE_FILE_CHANGED >&2; exit 1
fi
/bin/mv -f "$tmp" "$target"
trap - EXIT
"#;

/// The answer of a save that finished without waiting, as a file save does.
#[cfg(test)]
pub(super) fn saved_now(mut saved: oneshot::Receiver<bool>) -> Option<bool> {
    saved.try_recv().ok().flatten()
}

impl Workbench {
    /// The text file editor's `EditorMemento` from workspace storage.
    pub(super) fn restore_editor_view_states(&mut self) {
        let stored = self.workspace_storage.lock().unwrap().get(view_state::STORAGE_KEY).map(str::to_owned);
        self.editors.view_states = stored.map(|raw| ViewStates::from_memento(&raw)).unwrap_or_default();
        self.load_notebook_view_states();
        self.load_playground_view_states();
    }

    /// `saveState` on shutdown: the open file editors' view states, then the memento.
    pub(super) fn store_editor_view_states(&mut self) {
        // editorPane.ts EditorMemento: each group can have its own cursor, folds and scroll on a shared file.
        // Record inactive groups first so the active one wins eviction priority in the bounded LRU.
        for group in &self.editors.other_groups {
            if crate::editor::is_panel_group(group.id) || self.editors.is_side_group(group.id) {
                continue;
            }
            for editor in &group.editors {
                if on_disk(&editor.document().scheme) {
                    self.editors.view_states.save_in_group(&editor.document().uri_string(), group.id, editor.view_state(group.viewport));
                }
            }
        }
        let editors = std::mem::take(&mut self.editors.editors);
        for editor in &editors {
            self.editors.save_view_state(editor);
        }
        self.editors.editors = editors;
        let memento = self.editors.view_states.to_memento();
        self.workspace_storage.lock().unwrap().set(view_state::STORAGE_KEY, memento);
        self.store_notebook_view_states();
        self.store_playground_view_states();
    }
}
