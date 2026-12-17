use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use config::registry::Registry;
use config::service::Settings;
use exthost::scan::scan_extension;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::host_sync::{HostMessage, HostSync};
use crate::languages::Languages;
use crate::theme::load_theme;

const VIEW: &str = "test-notebook";

struct Fixture<'a> {
    workbench: Entity<Workbench>,
    messages: mpsc::Receiver<HostMessage>,
    cx: &'a mut VisualTestContext,
    path: PathBuf,
    key: String,
}

impl Drop for Fixture<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path.parent().unwrap());
    }
}

impl<'a> Fixture<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("jde-notebook-save-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("a.tnb");
        fs::write(&path, "original").unwrap();
        let uri = exthost::scan::file_uri(&path);
        let key = notebook::uri_string(&uri);
        let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
        let themes = scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
        let theme = load_theme(&[themes], "Dark Modern").unwrap();
        let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
        let (sender, messages) = mpsc::channel();
        let (workbench, cx) = cx.add_window_view(|_, cx| {
            let mut workbench = Workbench::new(theme, app_root, None, Languages::new(&[]), settings, HostSync::new(sender), cx);
            workbench.host.notebooks.serializers.push(Serializer {
                handle: 1,
                view_type: VIEW.into(),
                options: json!({}),
                registration: Value::Null,
            });
            workbench
        });
        workbench.update_in(cx, |workbench, window, cx| {
            drop(workbench.open_notebook(uri, VIEW.into(), json!({}), window, cx))
        });
        let mut fixture = Self {
            workbench,
            messages,
            cx,
            key,
            path,
        };
        let read = fixture.next("resolveTextContent");
        fixture.answer(read, json!(b"original"));
        let decode = fixture.next("$dataToNotebook");
        fixture.answer(decode, json!({"metadata": {}, "cells": []}));
        fixture.edit(1);
        fixture
    }

    fn edit(&mut self, n: u32) {
        self.workbench.update(self.cx, |workbench, cx| {
            workbench
                .apply_notebook_edits(&self.key, &[json!({"editType": 5, "metadata": {"n": n}})], cx)
                .unwrap();
        });
    }

    fn next(&mut self, method: &str) -> HostMessage {
        self.cx.run_until_parked();
        self.messages
            .try_iter()
            .find(|msg| msg.method == method)
            .unwrap_or_else(|| panic!("no {method}"))
    }

    fn answer(&mut self, message: HostMessage, value: Value) {
        message.reply.unwrap().send(Ok(value)).unwrap();
        self.cx.run_until_parked();
    }

    fn dirty(&mut self) -> bool {
        self.workbench
            .read_with(self.cx, |workbench, _| workbench.host.notebooks.model(&self.key).unwrap().dirty)
    }

    fn save(&mut self) -> (oneshot::Receiver<bool>, HostMessage) {
        let receiver = self.workbench.update(self.cx, |workbench, cx| workbench.save_notebook(&self.key, cx));
        (receiver, self.next("$notebookToData"))
    }

    fn save_as(&mut self, target: Option<PathBuf>) -> oneshot::Receiver<bool> {
        let (sender, picked) = oneshot::channel();
        let receiver = self
            .workbench
            .update(self.cx, |workbench, cx| workbench.start_notebook_save(&self.key, Some(picked), cx));
        sender.send(target).unwrap();
        self.cx.run_until_parked();
        receiver
    }

    fn assert_unsaved(&mut self, mut result: oneshot::Receiver<bool>) {
        assert_eq!(result.try_recv().unwrap(), Some(false));
        assert!(self.dirty());
        assert!(!self.messages.try_iter().any(|message| message.method == "$acceptModelSaved"));
        assert!(self.workbench.read_with(self.cx, |workbench, _| workbench.host.notebooks.writing.is_empty()));
    }
}

#[gpui::test]
fn latest_request_wins_and_the_next_write_uses_the_confirmed_baseline(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let (first, old) = f.save();
    let (mut second, current) = f.save();
    f.answer(current, json!({"$vsbuffer": STANDARD.encode(b"second")}));
    assert_eq!(second.try_recv().unwrap(), Some(true));
    assert!(!f.dirty());
    assert_eq!(f.next("$acceptModelSaved").args[0], exthost::scan::file_uri(&f.path));
    f.edit(2);
    f.answer(old, json!(b"first"));
    f.assert_unsaved(first);
    assert_eq!(fs::read(&f.path).unwrap(), b"second");
    let (mut third, current) = f.save();
    f.answer(current, json!(b"third"));
    assert_eq!(third.try_recv().unwrap(), Some(true));
    assert_eq!(fs::read(&f.path).unwrap(), b"third");
    assert!(!f.dirty());
}

#[gpui::test]
fn late_serializer_cannot_clean_an_edit_or_a_reopened_notebook_at_the_same_version(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let (result, message) = f.save();
    f.edit(2);
    f.answer(message, json!(b"stale edit"));
    f.assert_unsaved(result);

    let (result, message) = f.save();
    f.workbench.update(f.cx, |workbench, _| {
        let model = workbench.host.notebooks.model_mut(&f.key).unwrap();
        let (mut reopened, _) = NotebookModel::new(model.uri.clone(), VIEW, &json!({"cells": []}), json!({}));
        reopened.dirty = true;
        reopened.version_id = model.version_id;
        reopened.disk_version = model.disk_version;
        *model = reopened;
    });
    f.answer(message, json!(b"stale open"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&f.path).unwrap(), b"original");
}

#[gpui::test]
fn external_change_deletion_and_invalid_serializer_never_truncate_the_file(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    for invalid in [Value::Null, json!({"$vsbuffer": "**"}), json!([256])] {
        let (result, message) = f.save();
        f.answer(message, invalid);
        f.assert_unsaved(result);
        assert_eq!(fs::read(&f.path).unwrap(), b"original");
    }
    let (result, message) = f.save();
    f.workbench.update(f.cx, |workbench, _| {
        workbench.readonly_overrides.insert(("file".into(), f.path.clone()), true);
    });
    f.answer(message, json!(b"read-only"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&f.path).unwrap(), b"original");
    f.workbench.update(f.cx, |workbench, _| {
        workbench.readonly_overrides.remove(&("file".into(), f.path.clone()));
    });
    let (result, message) = f.save();
    fs::write(&f.path, b"external").unwrap();
    f.answer(message, json!(b"ours"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&f.path).unwrap(), b"external");

    let (result, message) = f.save();
    fs::remove_file(&f.path).unwrap();
    f.answer(message, json!(b"ours"));
    f.assert_unsaved(result);
    assert!(!f.path.exists());
}

#[gpui::test]
fn save_as_respects_cancel_same_file_conflict_and_changes_at_the_selected_target(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let result = f.save_as(None);
    assert!(!f.messages.try_iter().any(|msg| msg.method == "$notebookToData"));
    f.assert_unsaved(result);

    fs::write(&f.path, b"external").unwrap();
    let result = f.save_as(Some(f.path.clone()));
    let message = f.next("$notebookToData");
    f.answer(message, json!(b"ours"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&f.path).unwrap(), b"external");

    let target = f.path.with_file_name("b.tnb");
    fs::write(&target, b"selected").unwrap();
    let result = f.save_as(Some(target.clone()));
    let message = f.next("$notebookToData");
    fs::write(&target, b"new data").unwrap();
    f.answer(message, json!(b"ours"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&target).unwrap(), b"new data");

    let result = f.save_as(Some(target.clone()));
    let message = f.next("$notebookToData");
    f.edit(2);
    f.answer(message, json!(b"ours"));
    f.assert_unsaved(result);
    assert_eq!(fs::read(&target).unwrap(), b"new data");
}

#[gpui::test]
fn save_as_replaces_just_the_source_and_preserves_a_newer_focus(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let target = f.path.with_file_name("b.tnb");
    let mut result = f.save_as(Some(target.clone()));
    let message = f.next("$notebookToData");
    let other = f.path.with_file_name("c.txt");
    fs::write(&other, "other").unwrap();
    f.workbench.update_in(f.cx, |workbench, window, cx| {
        workbench.open_file(other.clone(), true, window, cx);
    });
    f.answer(message, json!(b"copy"));
    assert_eq!(result.try_recv().unwrap(), Some(true));
    assert_eq!(fs::read(&f.path).unwrap(), b"original");
    assert_eq!(fs::read(&target).unwrap(), b"copy");
    let destination = notebook::uri_string(&exthost::scan::file_uri(&target));
    f.workbench.read_with(f.cx, |workbench, _| {
        assert!(workbench.editors.active_tab().unwrap().document().is("file", &other));
        assert!(
            workbench
                .editors
                .all_tabs()
                .any(|tab| tab.document().is(NOTEBOOK_EDITOR_SCHEME, Path::new(&destination)))
        );
        let model = workbench.host.notebooks.model(&destination).unwrap();
        assert_eq!(model.metadata["n"], 1);
        assert_eq!(model.disk_version, Some(crate::editor::disk_version(b"copy")));
        assert!(!model.dirty);
        assert!(!workbench.host.notebooks.models.iter().any(|model| model.dirty));
    });
}

#[gpui::test]
fn edit_between_rename_and_completion_remains_dirty_but_can_be_saved_again(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let save = f.workbench.update(f.cx, |workbench, _| {
        let revision = Revision::begin(workbench.host.notebooks.model_mut(&f.key).unwrap());
        workbench.host.notebooks.writing.insert(f.key.clone());
        Save {
            key: f.key.clone(),
            revision,
            save_as: false,
            destination: f.key.clone(),
            path: Some(f.path.clone()),
            reserved: true,
        }
    });
    fs::write(&f.path, b"written").unwrap();
    f.edit(2);
    f.workbench.update(f.cx, |workbench, cx| {
        assert_eq!(
            save.finish(workbench, Ok(Some(crate::editor::disk_version(b"written"))), cx),
            SaveOutcome::Superseded
        );
    });
    assert!(f.dirty());
    assert!(!f.messages.try_iter().any(|message| message.method == "$acceptModelSaved"));
    let (mut current, message) = f.save();
    f.answer(message, json!(b"newer"));
    assert_eq!(current.try_recv().unwrap(), Some(true));
    assert_eq!(fs::read(&f.path).unwrap(), b"newer");
    assert_eq!(f.next("$acceptModelSaved").args[0], exthost::scan::file_uri(&f.path));
    let mut clean = f.workbench.update(f.cx, |workbench, cx| workbench.save_notebook(&f.key, cx));
    f.cx.run_until_parked();
    assert_eq!(clean.try_recv().unwrap(), Some(true));
    assert!(
        !f.messages
            .try_iter()
            .any(|message| matches!(message.method, "$acceptModelSaved" | "$notebookToData"))
    );
}

#[gpui::test]
fn stale_backup_does_not_replace_the_last_good_one_or_accept_a_new_external_baseline(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let uri = exthost::scan::file_uri(&f.path);
    fs::write(&f.path, b"external").unwrap();
    let mut current = f.workbench.update(f.cx, |workbench, cx| {
        workbench.lifecycle.backups.home = Some(f.path.with_file_name("Backups"));
        workbench.backup_notebook(&f.key, cx)
    });
    let serialize = f.next("$notebookToData");
    f.answer(serialize, json!(b"recovery"));
    assert_eq!(current.try_recv().unwrap(), Some(Some(1)));
    f.edit(2);
    let mut late = f.workbench.update(f.cx, |workbench, cx| workbench.backup_notebook(&f.key, cx));
    let serialize = f.next("$notebookToData");
    f.edit(3);
    f.answer(serialize, json!(b"stale"));
    assert_eq!(late.try_recv().unwrap(), Some(None));
    let (content, base) = f
        .workbench
        .read_with(f.cx, |workbench, _| workbench.notebook_backup(&uri, VIEW, false).unwrap());
    assert_eq!(content, b"recovery");
    assert_eq!(base, Some(crate::editor::disk_version(b"original")));
}

#[gpui::test]
fn pending_revert_does_not_reset_a_later_edit(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    f.workbench.update(f.cx, |workbench, cx| workbench.revert_notebook(&f.key, cx));
    let read = f.next("resolveTextContent");
    f.answer(read, json!(b"broken"));
    let decode = f.next("$dataToNotebook");
    f.answer(decode, json!({"cells": [{"source": null}]}));
    assert!(f.dirty());
    f.workbench.update(f.cx, |workbench, cx| workbench.revert_notebook(&f.key, cx));
    let read = f.next("resolveTextContent");
    f.answer(read, json!(b"external"));
    let decode = f.next("$dataToNotebook");
    f.edit(2);
    f.answer(decode, json!({"metadata": {}, "cells": []}));
    assert!(f.dirty());
    f.workbench.read_with(f.cx, |workbench, _| {
        let model = workbench.host.notebooks.model(&f.key).unwrap();
        assert_eq!(model.metadata["n"], 2);
        assert_eq!(model.disk_version, Some(crate::editor::disk_version(b"original")));
    });
}

#[gpui::test]
fn a_provider_write_excludes_a_competing_write_until_failure(cx: &mut TestAppContext) {
    let mut f = Fixture::new(cx);
    let uri = json!({"scheme": "test-provider", "path": "/remote.tnb"});
    f.key = notebook::uri_string(&uri);
    f.workbench
        .update(f.cx, |workbench, cx| workbench.add_notebook(uri, VIEW, &json!({"cells": []}), true, cx));
    let (result, serialize) = f.save();
    f.answer(serialize, json!(b"remote"));
    let pending = f.messages.try_iter().find_map(|message| message.files).expect("a provider write");
    let mut second = f.workbench.update(f.cx, |workbench, cx| workbench.save_notebook(&f.key, cx));
    assert_eq!(second.try_recv().unwrap(), Some(false));
    drop(pending);
    f.cx.run_until_parked();
    f.assert_unsaved(result);
}
