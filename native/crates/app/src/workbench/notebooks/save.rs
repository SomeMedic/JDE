//! NotebookEditorInput.save/saveAs and the stored notebook working copy. A serializer may
//! outlive the editor, and a provider may acknowledge an older write after another edit.
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use exthost::main_thread_files::resource;

use super::super::text_files::{SaveError, SaveOutcome, atomic};
use super::*;
use crate::host_sync::FileJob;
use crate::nls::tr;

#[cfg(test)]
mod tests;

pub(super) struct Revision {
    instance: u64,
    version: u64,
    token: Weak<()>,
}

impl Revision {
    pub(super) fn begin(model: &mut NotebookModel) -> Self {
        let token = Arc::new(());
        let revision = Self {
            instance: model.instance_id,
            version: model.version_id,
            token: Arc::downgrade(&token),
        };
        model.io_token = Some(token);
        revision
    }

    pub(super) fn matches(&self, model: &NotebookModel) -> bool {
        model.instance_id == self.instance && model.version_id == self.version && self.token.strong_count() != 0
    }
}

type Picker = oneshot::Receiver<Option<PathBuf>>;

struct Save {
    key: String,
    revision: Revision,
    save_as: bool,
    destination: String,
    path: Option<PathBuf>,
    reserved: bool,
}

enum Failure {
    Cancelled,
    Superseded,
    Conflict(&'static str),
    Write(SaveError),
}

impl From<SaveError> for Failure {
    fn from(error: SaveError) -> Self {
        Self::Write(error)
    }
}

impl Workbench {
    pub(in crate::workbench) fn save_notebook(&mut self, key: &str, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        self.start_notebook_save(key, None, cx)
    }

    pub(in crate::workbench) fn save_notebook_editor(&mut self, key: &str, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        match self.host.notebooks.model(key).is_some_and(|model| model.uri["scheme"] == "untitled") {
            true => self.save_notebook_as(key, cx),
            false => self.save_notebook(key, cx),
        }
    }

    pub(in crate::workbench) fn save_notebook_as(&mut self, key: &str, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let suggested = self
            .host
            .notebooks
            .model(key)
            .and_then(|model| uri_parts(&model.uri).ok())
            .map(|(scheme, path)| {
                if scheme == "untitled" {
                    self.default_file_path().join(path.file_name().unwrap_or_default())
                } else {
                    path
                }
            });
        let Some(suggested) = suggested else {
            self.notebook_save_outcome(key, 0, true, SaveOutcome::Rejected);
            let (sender, receiver) = oneshot::channel();
            let _ = sender.send(false);
            return receiver;
        };
        let picked = self.pick_file_to_save(suggested, cx);
        self.start_notebook_save(key, Some(picked), cx)
    }

    fn start_notebook_save(&mut self, key: &str, picked: Option<Picker>, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let (sender, receiver) = oneshot::channel();
        let save_as = picked.is_some();
        let busy = self.host.notebooks.writing.contains(key);
        let Some(model) = self
            .host
            .notebooks
            .model_mut(key)
            .filter(|model| !busy && (save_as || model.uri["scheme"] != "untitled"))
        else {
            let version = self.host.notebooks.model(key).map_or(0, |model| model.version_id);
            self.notebook_save_outcome(key, version, save_as, if busy { SaveOutcome::Superseded } else { SaveOutcome::Rejected });
            let _ = sender.send(false);
            return receiver;
        };
        if !save_as && !model.dirty && !model.modified {
            let version = model.version_id;
            self.notebook_save_outcome(key, version, false, SaveOutcome::Unchanged);
            let _ = sender.send(true);
            return receiver;
        }
        let revision = Revision::begin(model);
        let mut save = Save {
            key: key.into(),
            revision,
            save_as,
            destination: key.into(),
            path: None,
            reserved: false,
        };
        cx.spawn(async move |workbench, cx| {
            let result = save.run(&workbench, cx, picked).await;
            let written = workbench
                .update(cx, |workbench, cx| {
                    let outcome = save.finish(workbench, result, cx);
                    let key = if outcome == SaveOutcome::Written { &save.destination } else { &save.key };
                    workbench.notebook_save_outcome(key, save.revision.version, save.save_as, outcome);
                    outcome == SaveOutcome::Written
                })
                .unwrap_or(false);
            let _ = sender.send(written);
        })
        .detach();
        receiver
    }

    /// Keep the group, tab position and a newer focus. Build the target from the confirmed
    /// snapshot so a second asynchronous open cannot close a different editor.
    fn replace_notebook_editor(&mut self, key: &str, target: &Path, disk_version: DiskVersion, cx: &mut Context<Self>) {
        let tabs: Vec<_> = self
            .editors
            .group_ids_mru()
            .into_iter()
            .filter_map(|group| {
                self.group_editors(group)
                    .iter()
                    .position(|editor| editor.document().is(NOTEBOOK_EDITOR_SCHEME, Path::new(key)))
                    .map(|index| (group, index))
            })
            .collect();
        if !tabs.is_empty() {
            let source = self.host.notebooks.model(key).expect("checked revision");
            let view_type = source.view_type.clone();
            let snapshot = source.snapshot(|cell| self.cell_text(&cell.uri));
            let uri = exthost::scan::file_uri(target);
            let destination = notebook::uri_string(&uri);
            self.host.notebooks.held.push(destination.clone());
            self.add_notebook(uri, &view_type, &snapshot, false, cx);
            self.host.notebooks.model_mut(&destination).expect("just added").disk_version = disk_version;
            for (group, index) in tabs {
                self.with_group(group, |workbench| {
                    let active = workbench.editors.active_tab().map(|editor| editor.model_id);
                    let document = TextDocument::from_text(
                        NOTEBOOK_EDITOR_SCHEME,
                        Path::new(&destination),
                        "",
                        "utf8".into(),
                        Some("plaintext"),
                        &workbench.languages,
                        &workbench.settings.lock().unwrap(),
                    );
                    workbench.editors.replace(index, document);
                    if let Some(other) = workbench.editors.editors.iter().position(|editor| Some(editor.model_id) == active) {
                        workbench.editors.activate(other);
                    }
                });
            }
            self.host.notebooks.held.retain(|held| *held != destination);
        }
        self.host.notebooks.held.retain(|held| held != key);
    }
}

impl Save {
    fn check<'a>(&self, workbench: &'a Workbench) -> Result<&'a NotebookModel, Failure> {
        let notebooks = &workbench.host.notebooks;
        let model = notebooks
            .model(&self.key)
            .filter(|model| self.revision.matches(model))
            .ok_or(Failure::Superseded)?;
        if notebooks.writing.contains(&self.destination) || notebooks.writing.contains(&self.key) {
            return Err(Failure::Superseded);
        }
        let replacing = self.key != self.destination;
        if replacing && (notebooks.model(&self.destination).is_some() || notebooks.held.contains(&self.destination)) {
            return Err(Failure::Conflict("The destination is already open. Close it or choose a different name."));
        }
        if let Some(text) = self.path.as_ref().and_then(|path| workbench.editors.model("file", path)) {
            if text.is_dirty() || workbench.text_files.save_as_targets.contains_key(&text.model_id) {
                return Err(Failure::Conflict("The destination has unsaved changes. Save it first or choose another name."));
            }
            if text.document().open_error.is_some() || (replacing && workbench.editors.all_tabs().any(|tab| tab.model_id == text.model_id)) {
                return Err(Failure::Conflict("The destination is already open. Close it or choose a different name."));
            }
        }
        Ok(model)
    }

    async fn run(&mut self, workbench: &WeakEntity<Workbench>, cx: &mut AsyncApp, picked: Option<Picker>) -> Result<DiskVersion, Failure> {
        let target = match picked {
            Some(picker) => Some(picker.await.ok().flatten().ok_or(Failure::Cancelled)?),
            None => None,
        };
        let (uri, mut expected) = workbench
            .update(cx, |workbench, _| self.check(workbench).map(|model| (model.uri.clone(), model.disk_version)))
            .map_err(|_| Failure::Superseded)??;
        let (scheme, path) = uri_parts(&uri).map_err(|_| Failure::Write(SaveError::Other(tr("The destination is not a regular file.").into())))?;
        let local = scheme == "file";
        self.path = match target {
            Some(target) if !local || target != path => {
                self.destination = notebook::uri_string(&exthost::scan::file_uri(&target));
                // Capture the Save As destination *before* the serializer runs. Picking the
                // source itself (including a symlink alias) cannot waive its conflict check.
                let selected = target.clone();
                expected = cx
                    .background_executor()
                    .spawn(async move {
                        files::unc::check_unc_access(&selected).map_err(|error| SaveError::Other(error.to_string()))?;
                        if local {
                            files::unc::check_unc_access(&path).map_err(|error| SaveError::Other(error.to_string()))?;
                        }
                        if local && std::fs::canonicalize(&selected).is_ok_and(|to| std::fs::canonicalize(path).is_ok_and(|from| to == from)) {
                            Ok(expected)
                        } else {
                            atomic::current_version(&selected)
                        }
                    })
                    .await?;
                Some(target)
            }
            _ if local => Some(path),
            _ => None,
        };
        let (view_type, snapshot) = workbench
            .update(cx, |workbench, _| {
                self.check(workbench)
                    .map(|model| (model.view_type.clone(), model.snapshot(|cell| workbench.cell_text(&cell.uri))))
            })
            .map_err(|_| Failure::Superseded)??;
        let bytes = notebook_to_data(workbench, cx, &view_type, snapshot).await.map_err(|error| {
            let detail = error["message"]
                .as_str()
                .or_else(|| error.as_str())
                .unwrap_or_else(|| tr("The notebook serializer returned invalid data."));
            Failure::Write(SaveError::Other(detail.into()))
        })?;
        workbench
            .update(cx, |workbench, _| {
                let source = self.check(workbench)?;
                let readonly = match &self.path {
                    Some(path) => workbench.readonly("file", path),
                    None => uri_parts(&source.uri).ok().and_then(|(scheme, path)| workbench.readonly(scheme, &path)),
                };
                if readonly.is_some() {
                    return Err(Failure::Write(SaveError::PermissionDenied));
                }
                workbench.host.notebooks.writing.insert(self.key.clone());
                workbench.host.notebooks.writing.insert(self.destination.clone());
                self.reserved = true;
                Ok::<_, Failure>(())
            })
            .map_err(|_| Failure::Superseded)??;
        if let Some(path) = self.path.clone() {
            let token = self.revision.token.clone();
            return cx
                .background_executor()
                .spawn(async move {
                    files::unc::check_unc_access(&path).map_err(|error| SaveError::Other(error.to_string()))?;
                    let version = crate::editor::disk_version(&bytes);
                    atomic::write(
                        &path,
                        &bytes,
                        |destination| {
                            atomic::check_version(destination, expected)?;
                            // The view can close or receive another edit while the temporary file is staged.
                            if token.strong_count() == 0 {
                                return Err(SaveError::ModifiedSince);
                            }
                            Ok(())
                        },
                        false,
                    )?;
                    Ok(Some(version))
                })
                .await;
        }
        let write = workbench
            .update(cx, |workbench, _| workbench.host.run_files(FileJob::Write(resource(&uri), bytes)))
            .map_err(|_| Failure::Superseded)?;
        write
            .await
            .map_err(|error| SaveError::Other(error.to_string()))?
            .map_err(|error| SaveError::Other(error.to_string()))?;
        Ok(None)
    }

    fn finish(&self, workbench: &mut Workbench, result: Result<DiskVersion, Failure>, cx: &mut Context<Workbench>) -> SaveOutcome {
        if self.reserved {
            workbench.host.notebooks.writing.remove(&self.key);
            workbench.host.notebooks.writing.remove(&self.destination);
        }
        let Some(model) = workbench
            .host
            .notebooks
            .model_mut(&self.key)
            .filter(|model| model.instance_id == self.revision.instance)
        else {
            return SaveOutcome::Superseded;
        };
        // A newer edit may have landed between rename and completion. Advance only the
        // physical baseline on the same instance and leave the newer edit dirty.
        if self.key == self.destination
            && let Ok(version) = &result
        {
            model.disk_version = *version;
        }
        if !self.revision.matches(model) {
            return SaveOutcome::Superseded;
        }
        let uri = model.uri.clone();
        let disk_version = match result.and_then(|version| self.check(workbench).map(|_| version)) {
            Ok(version) => version,
            Err(Failure::Cancelled) => return SaveOutcome::Cancelled,
            Err(Failure::Superseded) => return SaveOutcome::Superseded,
            Err(error) => {
                let (outcome, detail) = match error {
                    Failure::Conflict(message) => (SaveOutcome::Conflict, tr(message).to_owned()),
                    Failure::Write(SaveError::ModifiedSince) => (SaveOutcome::Conflict, tr("The file changed on disk. Save a copy or reopen the file.").into()),
                    Failure::Write(SaveError::Other(detail)) => (SaveOutcome::Rejected, detail),
                    Failure::Write(SaveError::PermissionDenied | SaveError::WriteLocked { .. }) => (
                        SaveOutcome::Rejected,
                        tr("Cannot write to a read-only file or a file without write permission.").into(),
                    ),
                    _ => unreachable!(),
                };
                let name = self
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| notebook::label(&uri));
                workbench.notify_error(crate::nls::format("Failed to save '{0}': {1}", &[&name, &detail]));
                cx.notify();
                return outcome;
            }
        };
        let model = workbench.host.notebooks.model_mut(&self.key).expect("checked revision");
        model.modified = false;
        if model.dirty {
            model.dirty = false;
            workbench
                .host
                .send("ExtHostNotebookDocuments", "$acceptDirtyStateChanged", vec![uri.clone(), json!(false)]);
        }
        if self.key != self.destination {
            workbench.replace_notebook_editor(&self.key, self.path.as_deref().expect("Save As target"), disk_version, cx);
        } else {
            workbench.host.send("ExtHostNotebookDocuments", "$acceptModelSaved", vec![uri]);
        }
        workbench.editors_changed(cx);
        SaveOutcome::Written
    }
}
