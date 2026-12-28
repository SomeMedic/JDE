//! Legacy database editors supply an inline navigator. Hiding Files is temporary and
//! belongs to the active editor, even when multiple modules are running.
use super::{
    Workbench,
    manager::{BURAN, CASSINI, HORIZON, MISSION, NEXUS, PIONEER, STRATA},
    rail,
};
use gpui::{Context, Window};

impl Workbench {
    /// Opening a native navigator leaves the module editor alive in its tab.
    /// Do not change the selected native section or focus: its action owns both.
    pub(in crate::workbench) fn leave_module_navigator(&mut self, cx: &mut Context<Self>) {
        if !self.module_navigator_active() {
            return;
        }
        if let Some(index) = self
            .editors
            .editors
            .iter()
            .position(|editor| matches!(editor.document().scheme.as_str(), "file" | "untitled"))
        {
            self.editors.activate(index);
        } else {
            let path = (1..)
                .map(|number| std::path::PathBuf::from(format!("Untitled-{number}")))
                .find(|path| self.editors.model("untitled", path).is_none())
                .expect("a free untitled name");
            let language = self.untitled_language(None);
            let document = crate::editor::TextDocument::untitled(
                &path,
                "",
                language.as_deref(),
                &self.languages,
                &self.settings.lock().unwrap(),
            );
            self.leave_locked_group("untitled", &path);
            self.editors.open(document, false);
        }
        self.restore_module_sidebar();
        self.editors_changed(cx);
    }

    pub(in crate::workbench) fn module_navigator_active(&self) -> bool {
        self.navigator_view()
            .is_some_and(|view| view.navigator.is_none())
    }

    // None restores the last ordinary sidebar. Some(false) also covers old
    // packages, which reserve space for their own tree inside the webview.
    pub(in crate::workbench) fn module_sidebar_override(&self) -> Option<bool> {
        self.navigator_view()
            .map(|view| view.navigator.as_ref().is_some_and(|nav| nav.visible))
    }

    pub(super) fn navigator_view(&self) -> Option<&super::interactive::View> {
        let editor = self.editors.active().filter(|editor| {
            editor.document().scheme == super::super::webview_panels::WEBVIEW_PANEL_SCHEME
        })?;
        let panel = self
            .webview_panels
            .panels
            .iter()
            .find(|panel| panel.shows(editor))?;
        let view = self.modules.view_for_panel(&panel.handle)?;
        let module = view.module.as_str();
        if !matches!(
            module,
            STRATA | NEXUS | PIONEER | BURAN | MISSION | HORIZON | CASSINI
        ) || view.closed
            || !self
                .modules
                .installed
                .iter()
                .any(|item| item.enabled && item.manifest.id == module && rail::is_builtin(item))
            || !self
                .modules
                .view_for_module(module)
                .is_some_and(|active| active.handle == panel.handle)
        {
            return None;
        }
        Some(view)
    }

    // A background module tab must not be able to switch the active editor.
    pub(super) fn module_show_files(
        &mut self,
        module: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.navigator_view().map(|view| view.module.as_str()) != Some(module)
            || !self.workspace_trust.is_trusted()
        {
            return;
        }
        self.leave_module_navigator(cx);
        let result = self.execute_command("workbench.view.explorer", vec![], window, cx);
        super::super::keyboard::report_failure(result, cx);
    }
}
