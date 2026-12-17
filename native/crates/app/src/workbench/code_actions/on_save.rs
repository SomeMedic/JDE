//! saveParticipants.ts `CodeActionOnSaveParticipant`: on an explicit save `editor.codeActionsOnSave` applies the
//! source actions of its kinds over the whole file, after trimming whitespace and before formatting.

use std::path::Path;

use gpui::{AnyWindowHandle, Context, Task};
use serde_json::{Value, json};

use super::*;
use crate::workbench::auto_save::SaveReason;
use crate::workbench::editor_options::CODE_ACTIONS_TRIGGER_ON_FOCUS_CHANGE;
use crate::workbench::text_input::SavePhase;

const SOURCE_FIX_ALL: &str = "source.fixAll";

/// A delayed provider or confirmation cannot apply fixes to a newer buffer.
pub(super) struct SaveGuard {
    scheme: String,
    path: std::path::PathBuf,
    expected: Cell<Option<(u32, u32)>>,
}

impl SaveGuard {
    pub(super) fn current(&self, workbench: &Workbench) -> bool {
        self.expected.get().is_some() && self.expected.get() == workbench.save_revision(&self.scheme, &self.path)
    }

    pub(super) fn after_edit(&self, workbench: &Workbench) {
        let current = workbench.save_revision(&self.scheme, &self.path);
        self.expected.set(current.filter(|&(id, _)| self.expected.get().is_some_and(|(previous, _)| previous == id)));
    }
}

type ActionTask = Task<Option<(u32, u32)>>;

impl Workbench {
    /// `participate`: `None` when the setting asks for nothing on this save.
    pub(in crate::workbench) fn code_actions_on_save(&mut self, scheme: &str, path: &Path, reason: SaveReason, cx: &mut Context<Self>) -> Option<ActionTask> {
        // A save on window change runs while no window is active; the port has one window per process.
        let window = cx.active_window().or_else(|| cx.windows().first().copied())?;
        let editor = self.editors.model(scheme, path)?;
        let (kinds, excludes) = on_save_kinds(&self.language_setting(editor, "editor.codeActionsOnSave"), reason);
        if kinds.is_empty() {
            return None;
        }
        self.run_save_participants(scheme, path, reason, SavePhase::BeforeFormat, cx);
        Some(self.apply_on_save_actions(scheme, path, kinds, excludes, window, cx))
    }

    /// `triggerCodeActionsCommand` on window focus and active editor changes: with
    /// `editor.codeActions.triggerOnFocusChange` and `files.autoSave` `afterDelay`, the active editor's `always`
    /// source kinds run, leaving out the `never` and `false` ones (1.150.0, #350988).
    pub(in crate::workbench) fn trigger_code_actions_on_focus_change(&mut self, cx: &mut Context<Self>) {
        if !self.global_editor_option(&CODE_ACTIONS_TRIGGER_ON_FOCUS_CHANGE) || self.setting("files.autoSave") != "afterDelay" {
            return;
        }
        let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
        let Some(editor) = self.editors.active() else { return };
        let Value::Object(setting) = self.language_setting(editor, "editor.codeActionsOnSave") else { return };
        let kinds = setting.iter().filter(|(kind, value)| *value == "always" && contains("source", kind)).map(|(kind, _)| kind.clone()).collect();
        let excludes = excluded_actions(&setting);
        let (scheme, path) = (editor.document().scheme.clone(), editor.document().path.clone());
        self.apply_on_save_actions(&scheme, &path, kinds, excludes, window, cx).detach();
    }

    /// `applyOnSaveActions`: each kind's actions over the whole file, one kind after the other.
    fn apply_on_save_actions(&mut self, scheme: &str, path: &Path, kinds: Vec<String>, excludes: Vec<String>, window: AnyWindowHandle, cx: &mut Context<Self>) -> ActionTask {
        let guard = Rc::new(SaveGuard { scheme: scheme.to_owned(), path: path.to_owned(), expected: Cell::new(self.save_revision(scheme, path)) });
        cx.spawn(async move |workbench, cx| {
            for kind in kinds {
                let filter = Filter { include: Some(kind), excludes: excludes.clone(), include_source_actions: true, only_preferred: false };
                let trigger = Trigger { kind: AUTO, source: Source::Default, filter: filter.clone(), auto_apply: None, not_available: None, window: Some(window) };
                let calls = workbench.update(cx, |workbench, _| {
                    if !guard.current(workbench) { return None; }
                    let editor = workbench.editors.model(&guard.scheme, &guard.path)?;
                    Some(workbench.code_action_calls(editor, full_range(&editor.document().lines), &trigger))
                });
                let calls = calls.ok()??;
                let set = Rc::new(collect_code_actions(calls, &filter, &Rc::new(RefCell::new(Vec::new()))).await);
                // A failing action does not stop the others.
                for item in set.valid.clone() {
                    let apply = workbench.update(cx, |workbench, cx| {
                        guard.current(workbench).then(|| workbench.apply_guarded_action(item, set.clone(), ApplyMode::Save(guard.clone()), window, cx))
                    }).ok()?;
                    let Some(apply) = apply else { break };
                    apply.await;
                }
                let current = workbench.update(cx, |workbench, _| {
                    workbench.release_code_action_set(set);
                    guard.current(workbench)
                }).ok()?;
                if !current { return None; }
            }
            guard.expected.get()
        })
    }
}

/// The kinds to run in order and the kinds to leave out: an array setting runs on explicit saves only; an object
/// runs its kinds that are not `never`, `explicit` (or `true`) ones only on explicit saves, fix-all kinds first, a
/// kind inside another listed one dropped.
fn on_save_kinds(setting: &Value, reason: SaveReason) -> (Vec<String>, Vec<String>) {
    if reason == SaveReason::Auto {
        return (Vec::new(), Vec::new());
    }
    let explicit = reason == SaveReason::Explicit;
    let (items, excludes): (Vec<&str>, Vec<String>) = match setting {
        Value::Array(items) if explicit => (items.iter().filter_map(Value::as_str).collect(), Vec::new()),
        Value::Object(map) => {
            let on = |value: &Value| value.as_bool() != Some(false) && !value.is_null() && value != "" && value != "never";
            let items = map.iter().filter(|(_, value)| on(value)).map(|(kind, _)| kind.as_str()).collect();
            (items, excluded_actions(map))
        }
        _ => return (Vec::new(), Vec::new()),
    };
    let mut kinds: Vec<&str> = items.iter().copied().filter(|kind| items.iter().all(|other| other == kind || !contains(other, kind))).collect();
    if let Value::Object(map) = setting {
        kinds.sort_by_key(|kind| !contains(SOURCE_FIX_ALL, kind));
        kinds.retain(|kind| map[*kind] == "always" || (explicit && (map[*kind] == "explicit" || map[*kind] == true)));
    }
    (kinds.into_iter().map(str::to_owned).collect(), excludes)
}

/// `getExcludedActions`: the kinds set to `never` or `false`.
fn excluded_actions(setting: &serde_json::Map<String, Value>) -> Vec<String> {
    setting.iter().filter(|(_, value)| *value == "never" || **value == false).map(|(kind, _)| kind.clone()).collect()
}

fn full_range(lines: &[String]) -> Value {
    let last = lines.len().max(1);
    let end_column = lines.last().map_or(0, |line| line.encode_utf16().count()) + 1;
    json!({ "startLineNumber": 1, "startColumn": 1, "endLineNumber": last, "endColumn": end_column })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_saves_run_the_kinds_fix_all_first_without_subsets() {
        let setting = json!({ "source.organizeImports": "explicit", "source.fixAll": true, "source.fixAll.eslint": "explicit", "source.addMissingImports": "never", "source.sortImports": "always" });
        let (kinds, excludes) = on_save_kinds(&setting, SaveReason::Explicit);
        assert_eq!(kinds, ["source.fixAll", "source.organizeImports", "source.sortImports"]);
        assert_eq!(excludes, ["source.addMissingImports"]);
        // saveParticipant.test.ts (1.150.0, #350988): `false` excludes too.
        let (kinds, excludes) = on_save_kinds(&json!({ "source.fixAll": "explicit", "source.fixAll.eslint": false }), SaveReason::Explicit);
        assert_eq!((kinds, excludes), (vec!["source.fixAll".to_owned()], vec!["source.fixAll.eslint".to_owned()]));
        assert_eq!(on_save_kinds(&setting, SaveReason::FocusChange).0, ["source.sortImports"], "only always on other saves");
        assert!(on_save_kinds(&setting, SaveReason::Auto).0.is_empty());
        assert_eq!(on_save_kinds(&json!(["source.fixAll"]), SaveReason::Explicit).0, ["source.fixAll"]);
        assert!(on_save_kinds(&json!(["source.fixAll"]), SaveReason::WindowChange).0.is_empty());
    }
}
