//! Optional document opens are scoped to a real Explorer gesture. In particular
//! the general file resolver, extension commands and session restore never launch
//! a native process just because a file ends in .pdf.
use super::{Workbench, manager::CASSINI, rail};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};

impl Workbench {
    pub(super) fn cassini_project(&self) -> Option<&Path> {
        self.workspace()?.folders.first()?.local_path()
    }

    /// Deliver a second click that arrived before the child created its page.
    /// The invocation identity prevents replay on restart or profile changes.
    pub(super) fn flush_cassini_open(&mut self, handle: &str) {
        let Some((owner, path)) = self.modules.pending_document.take() else {
            return;
        };
        let Some(job) = &self.modules.running else {
            return;
        };
        if job.module.as_deref() == Some(CASSINI)
            && owner.ptr_eq(&Arc::downgrade(&job.cancel))
            && !job.cancel.load(Ordering::Acquire)
            && self.workspace_trust.is_trusted()
            && job.project.as_deref() == self.cassini_project()
            && let Err(error) =
                self.post_module_panel_to(handle, json!({"kind":"cassini_open","path":path}))
        {
            self.notify_warning(error);
        }
    }

    pub(in crate::workbench) fn try_open_cassini_document(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(project) = self.cassini_project() else {
            return false;
        };
        let Some(relative) = path.strip_prefix(project).ok().and_then(Path::to_str) else {
            return false;
        };
        if !::jde_modules::is_document_path(relative)
            || !self.workspace_trust.is_trusted()
            || !self.modules.installed.iter().any(|module| {
                module.enabled && module.manifest.id == CASSINI && rail::is_builtin(module)
            })
            || self
                .folder
                .as_ref()
                .and_then(|tree| tree.provider_resource(path))
                .is_some()
            || self.editors.model("file", path).is_some()
            || self.has_file_editor_association(path)
            || self.custom_editor_for("file", path).is_some()
        {
            return false;
        }

        // A panel can be in a background session. Inspect that invocation's
        // project before sending a relative name, not the foreground job's.
        let job = self
            .modules
            .running
            .iter()
            .chain(self.modules.sessions.iter().map(|session| &session.running))
            .find(|job| {
                job.module.as_deref() == Some(CASSINI) && !job.cancel.load(Ordering::Acquire)
            });
        if let Some(job) = job {
            if job.project.as_deref() != Some(project) {
                return false;
            }
            if let Some(view) = self.modules.view_for_module(CASSINI) {
                let handle = view.handle.clone();
                let request = json!({"kind":"cassini_open","path":relative});
                if let Err(error) = self.post_module_panel_to(&handle, request) {
                    self.notify_warning(error);
                } else {
                    self.reveal_webview_panel(&handle, &Value::Null, window, cx);
                    self.select_nexus_tree(true);
                }
                cx.notify();
                return true;
            }
            if job.invocation {
                self.modules.pending_document =
                    Some((Arc::downgrade(&job.cancel), relative.to_owned()));
                return true;
            }
        }
        if self.user_data_profiles.state.is_none() {
            return false;
        }
        self.run_module(CASSINI, "open", json!({"path":relative}), window, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        manager,
        session_tests::{attach, queued},
        tests as fixtures,
    };
    use super::*;
    use crate::workbench::part_grid::tests::{open, stores};

    #[gpui::test]
    fn cassini_explorer_coalesces_opens_and_never_replays_a_stale_path(
        app: &mut gpui::TestAppContext,
    ) {
        let project = Path::new(env!("VSCODE_SRC"))
            .join("extensions/theme-defaults")
            .canonicalize()
            .unwrap();
        let (w, cx) = open(Some(project.clone()), &stores(), app);
        w.update_in(cx, |w, window, cx| {
            w.replace_modules(vec![fixtures::cassini()], window, cx);
            let (_, reader) = attach(w, CASSINI, window, cx);
            w.modules.running.as_mut().unwrap().project = Some(project.clone());
            let pending_view = w.modules.view.take();
            for path in ["one.doc", "two.docx", "three.odt"] {
                assert!(w.try_open_cassini_document(&project.join(path), window, cx));
            }
            w.modules.view = pending_view;
            w.flush_cassini_open(&reader);
            assert_eq!(
                queued(w, &reader),
                [json!({"kind":"cassini_open","path":"three.odt"})]
            );
            w.modules.pending_document = Some((std::sync::Weak::new(), "old.pdf".into()));
            w.flush_cassini_open(&reader);
            assert!(w.modules.pending_document.is_none());
            assert_eq!(queued(w, &reader).len(), 1);
        });
    }

    #[gpui::test]
    fn cassini_explorer_reuses_only_the_trusted_project_panel(app: &mut gpui::TestAppContext) {
        let project = Path::new(env!("VSCODE_SRC"))
            .join("extensions/theme-defaults")
            .canonicalize()
            .unwrap();
        let doc = project.join("docs/Сводка.PDF");
        let (w, cx) = open(Some(project.clone()), &stores(), app);
        w.update_in(cx, |w, window, cx| {
            assert!(!w.try_open_cassini_document(&doc, window, cx));
            let mut disabled = fixtures::cassini();
            disabled.enabled = false;
            w.replace_modules(vec![disabled], window, cx);
            assert!(!w.try_open_cassini_document(&doc, window, cx));
            w.replace_modules(vec![fixtures::cassini(), fixtures::mission()], window, cx);
            let (_, reader) = attach(w, CASSINI, window, cx);
            assert!(!w.try_open_cassini_document(&doc, window, cx));
            w.modules.running.as_mut().unwrap().project = Some(project.clone());
            let (_, tasks) = attach(w, manager::MISSION, window, cx);
            for path in [
                "../private.pdf",
                ".git/secrets.doc",
                "notes.md",
                "icons.svg",
            ] {
                assert!(!w.try_open_cassini_document(&project.join(path), window, cx));
            }
            assert!(!w.try_open_cassini_document(
                &project.with_file_name("elsewhere.pdf"),
                window,
                cx
            ));
            assert!(w.try_open_cassini_document(&doc, window, cx));
            assert_eq!(
                queued(w, &reader),
                [json!({"kind":"cassini_open","path":"docs/Сводка.PDF"})]
            );
            assert!(queued(w, &tasks).is_empty());
            assert_eq!(w.webview_panels.panels.len(), 2);
            fixtures::restrict_project(w);
            assert!(!w.try_open_cassini_document(&doc, window, cx));
            assert_eq!(queued(w, &reader).len(), 1);
            assert!(w.dialogs.is_empty());
        });
    }
}
