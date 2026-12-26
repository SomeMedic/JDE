//! Established editors coexist without sharing messages, focus, cancellation or prompts.
use super::*;
use crate::workbench::part_grid::tests::{open, stores};
use serde_json::json;

const HTML: &str = "<!DOCTYPE html><html><head><!--CSP--></head><body><script nonce=\"JDE_NONCE\">acquireVsCodeApi()</script></body></html>";

fn attach(
    w: &mut Workbench,
    module: &str,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) -> (Arc<AtomicBool>, String) {
    if let Some(running) = w.modules.running.take() {
        w.modules.sessions.push(Session {
            running,
            view: w.modules.view.take(),
        });
    }
    let cancel = Arc::new(AtomicBool::new(false));
    w.modules.running = Some(Running {
        module: Some(module.into()),
        project: None,
        cancel: cancel.clone(),
        notification: None,
        invocation: true,
        prompt: None,
    });
    let (reply, result) = std::sync::mpsc::sync_channel(1);
    w.module_ui_event(
        Event::OpenView {
            module: module.into(),
            title: module.into(),
            html: HTML.into(),
            input: ::jde_modules::ViewInput::default(),
            reply,
        },
        window,
        cx,
    );
    assert_eq!(result.try_recv().unwrap(), Ok(()));
    let handle = w.modules.view.as_ref().unwrap().handle.clone();
    (cancel, handle)
}

fn queued(w: &Workbench, handle: &str) -> Vec<Value> {
    w.webview_panels
        .panels
        .iter()
        .find(|panel| panel.handle == handle)
        .unwrap()
        .first_load_messages
        .as_ref()
        .unwrap()
        .iter()
        .map(|payload| serde_json::from_str(payload["message"].as_str().unwrap()).unwrap())
        .collect()
}

#[gpui::test]
fn strata_reviewed_restart_waits_for_shutdown_then_starts_a_native_invocation(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        let user = std::env::temp_dir().join(format!(
            "jde-strata-restart-{}",
            crate::debug::generate_uuid()
        ));
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current: storage::profiles::to_profile(
                "restart",
                "Restart",
                &user,
                &user,
                &Default::default(),
                None,
            ),
            workspace: None,
        });
        w.replace_modules(vec![tests::strata()], window, cx);
        let (old, _) = attach(w, manager::STRATA, window, cx);
        old.store(true, Ordering::Release);
        assert!(!w.reopen_strata_after_stop(&old, window, cx));
        assert!(Arc::ptr_eq(
            &w.modules.running.as_ref().unwrap().cancel,
            &old
        ));

        w.close_module_panel(window, cx);
        w.modules.view = None;
        w.modules.running = None;
        assert!(w.reopen_strata_after_stop(&old, window, cx));
        let new = w
            .modules
            .running
            .as_ref()
            .expect("native restart must launch the module");
        assert_eq!(new.module.as_deref(), Some(manager::STRATA));
        assert!(new.invocation && !new.cancel.load(Ordering::Acquire));
        assert!(!Arc::ptr_eq(&new.cancel, &old));
        w.clear_module_profile(window, cx);
    });
}

#[gpui::test]
fn strata_navigator_replaces_the_file_sidebar_without_persisting_layout_changes(
    app: &mut gpui::TestAppContext,
) {
    use crate::workbench::layout::Part;
    use gpui::{px, size};
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.set_part_hidden(Part::SideBar, false, cx);
        let before = w
            .workspace_storage
            .lock()
            .unwrap()
            .get("workbench.sideBar.hidden")
            .map(str::to_owned);
        w.replace_modules(vec![tests::strata(), tests::orbit()], window, cx);
        let (_, strata) = attach(w, manager::STRATA, window, cx);
        assert!(w.module_navigator_active());
        let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
        assert!(!w.side_bar_visible());
        assert!(!w.part_grid.grid.as_ref().unwrap().is_visible(Part::SideBar));
        assert_eq!(
            w.workspace_storage
                .lock()
                .unwrap()
                .get("workbench.sideBar.hidden"),
            before.as_deref()
        );
        attach(w, manager::ORBIT, window, cx);
        assert!(!w.module_navigator_active());
        let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
        assert!(w.side_bar_visible());
        assert_eq!(
            w.workspace_storage
                .lock()
                .unwrap()
                .get("workbench.sideBar.hidden"),
            before.as_deref()
        );
        assert!(
            w.webview_panels
                .panels
                .iter()
                .any(|panel| panel.handle == strata)
        );
    });
}

#[gpui::test]
fn nexus_and_strata_share_the_sidebar_slot_and_only_the_active_editor_can_show_files(
    app: &mut gpui::TestAppContext,
) {
    use crate::workbench::layout::Part;
    use gpui::{px, size};
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.set_part_hidden(Part::SideBar, false, cx);
        w.replace_modules(vec![tests::strata(), tests::nexus()], window, cx);
        let (strata, _) = attach(w, manager::STRATA, window, cx);
        let (nexus, _) = attach(w, manager::NEXUS, window, cx);
        let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
        assert!(w.module_navigator_active());
        assert!(!w.side_bar_visible());
        w.module_show_files(manager::STRATA, window, cx);
        w.module_panel_event(json!({"action":"strata_show_files"}), window, cx);
        assert!(w.module_navigator_active());
        w.module_panel_event(json!({"action":"nexus_show_files"}), window, cx);
        let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
        assert!(w.side_bar_visible());
        assert!(!w.module_navigator_active());
        assert_eq!(w.editors.active().unwrap().document().scheme, "untitled");
        assert!(!nexus.load(Ordering::Acquire));
        assert!(!strata.load(Ordering::Acquire));
    });
}

#[gpui::test]
fn strata_native_search_and_git_navigation_keep_the_module_tab_and_requested_section(
    app: &mut gpui::TestAppContext,
) {
    use crate::workbench::{layout::Part, search_view::SideBarView};
    use gpui::{px, size};
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.set_part_hidden(Part::SideBar, false, cx);
        w.replace_modules(vec![tests::strata()], window, cx);
        let (cancel, handle) = attach(w, manager::STRATA, window, cx);
        for (command, section) in [
            ("workbench.view.search", SideBarView::Search),
            ("workbench.view.scm", SideBarView::Scm),
        ] {
            let index = w
                .editors
                .editors
                .iter()
                .position(|editor| {
                    w.webview_panels
                        .panels
                        .iter()
                        .any(|panel| panel.handle == handle && panel.shows(editor))
                })
                .unwrap();
            w.editors.activate(index);
            w.editors_changed(cx);
            let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
            assert!(w.module_navigator_active());
            assert!(!w.side_bar_visible());
            drop(w.execute_command(command, vec![], window, cx));
            let _ = w.middle_section(size(px(1000.), px(700.)), window, cx);
            assert!(!w.module_navigator_active());
            assert!(w.side_bar_visible());
            assert_eq!(w.side_bar_view, section);
            assert_eq!(w.editors.active().unwrap().document().scheme, "untitled");
            assert_eq!(w.editors.editors.len(), 2);
            assert!(!cancel.load(Ordering::Acquire));
        }
    });
}

#[gpui::test]
fn orbit_and_relay_keep_separate_editors_messages_focus_and_close_lifetimes(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![tests::orbit(), tests::relay()], window, cx);
        let (orbit, orbit_panel) = attach(w, manager::ORBIT, window, cx);
        let (relay, relay_panel) = attach(w, manager::RELAY, window, cx);
        assert_eq!(w.webview_panels.panels.len(), 2);
        for (cancel, value) in [(&orbit, "orbit"), (&relay, "relay")] {
            let (reply, result) = std::sync::mpsc::sync_channel(1);
            w.with_module_session(cancel, |w| {
                w.module_ui_event(
                    Event::PostMessage {
                        message: json!({"owner":value}),
                        reply,
                    },
                    window,
                    cx,
                )
            });
            assert_eq!(result.try_recv().unwrap(), Ok(()));
        }
        assert_eq!(queued(w, &orbit_panel), [json!({"owner":"orbit"})]);
        assert_eq!(queued(w, &relay_panel), [json!({"owner":"relay"})]);
        // A message from the background tab goes back to that tab. The closed
        // fixture channel makes the host return its normal busy notice.
        w.receive_module_panel_message(
            &orbit_panel,
            &json!({"message":"{\"action\":\"probe\"}","buffers":[]}),
            window,
            cx,
        );
        assert_eq!(queued(w, &orbit_panel).len(), 2);
        assert_eq!(queued(w, &relay_panel).len(), 1);
        w.run_module(manager::ORBIT, "open", json!({}), window, cx);
        assert_eq!(
            w.webview_panels.panels.len(),
            2,
            "Open reveals the existing Orbit tab"
        );
        let panel = w
            .webview_panels
            .panels
            .iter()
            .find(|panel| panel.handle == orbit_panel)
            .unwrap();
        assert!(panel.shows(w.editors.active().unwrap()));
        let index = w
            .editors
            .editors
            .iter()
            .position(|editor| panel.shows(editor))
            .unwrap();
        w.editors.close(index);
        w.editors_changed(cx);
        assert!(orbit.load(Ordering::Acquire));
        assert!(!relay.load(Ordering::Acquire));
        assert!(w.modules.view_for_module(manager::ORBIT).is_none());
        assert_eq!(
            w.modules.view_for_module(manager::RELAY).unwrap().handle,
            relay_panel
        );
        // Old messages cannot reach the surviving editor after a tab closes.
        w.receive_module_panel_message(
            &orbit_panel,
            &json!({"message":"{}","buffers":[]}),
            window,
            cx,
        );
        assert_eq!(queued(w, &relay_panel).len(), 1);
        w.run_module(manager::RELAY, "open", json!({}), window, cx);
        assert_eq!(w.webview_panels.panels.len(), 1);
        w.clear_module_profile(window, cx);
        assert!(relay.load(Ordering::Acquire));
        assert!(w.modules.running.is_none());
        assert!(w.modules.sessions.is_empty());
        assert!(w.webview_panels.panels.is_empty());
        assert!(
            w.with_module_session(&relay, |_| panic!(
                "a stale callback survived the profile switch"
            ))
            .is_none()
        );
    });
}

#[gpui::test]
fn disabling_one_module_cancels_only_its_own_interactive_session(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![tests::orbit(), tests::relay()], window, cx);
        let (orbit, _) = attach(w, manager::ORBIT, window, cx);
        let (relay, relay_panel) = attach(w, manager::RELAY, window, cx);
        let mut disabled = tests::orbit();
        disabled.enabled = false;
        w.replace_modules(vec![disabled, tests::relay()], window, cx);
        assert!(orbit.load(Ordering::Acquire));
        assert!(!relay.load(Ordering::Acquire));
        assert_eq!(w.webview_panels.panels.len(), 1);
        assert_eq!(w.webview_panels.panels[0].handle, relay_panel);
        w.cancel_module_invocation();
        assert!(
            relay.load(Ordering::Acquire),
            "Trust revocation cancels background sessions too"
        );
        w.clear_module_profile(window, cx);
    });
}

#[gpui::test]
fn a_background_module_prompt_is_dismissed_when_trust_is_revoked(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    let (orbit, relay) = w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![tests::orbit(), tests::relay()], window, cx);
        let (orbit, _) = attach(w, manager::ORBIT, window, cx);
        let (relay, _) = attach(w, manager::RELAY, window, cx);
        let (reply, _) = std::sync::mpsc::sync_channel(1);
        w.with_module_session(&orbit, |w| {
            w.module_prompt(
                Event::Prompt {
                    module: manager::ORBIT.into(),
                    label: "Question".into(),
                    items: vec![],
                    reply,
                },
                window,
                cx,
            )
        });
        assert_eq!(w.dialogs.len(), 1);
        assert!(w.modules.running.as_ref().unwrap().prompt.is_none());
        w.cancel_module_invocation();
        w.dismiss_module_prompt(window, cx);
        assert!(w.dialogs.is_empty());
        (orbit, relay)
    });
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert!(orbit.load(Ordering::Acquire) && relay.load(Ordering::Acquire));
        w.clear_module_profile(window, cx);
    });
}

#[gpui::test]
fn relay_native_actions_need_the_enabled_git_grant_and_owning_module(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = calls.clone();
    w.update_in(cx, |w, window, cx| {
        w.commands
            .register("workbench.action.files.openFolder", move |_, _, _, _| {
                seen.set(seen.get() + 1);
                Outcome::done()
            });
        attach(w, manager::RELAY, window, cx);
        let request = json!({"action":"relay_open_project", "path":"/ignored"});
        w.relay_native_action("relay_open_project", &request, window, cx);
        assert_eq!(
            calls.get(),
            0,
            "An uninstalled module has no native authority"
        );
        let mut package = tests::relay();
        package
            .manifest
            .permissions
            .retain(|p| *p != ::jde_modules::Permission::Git);
        w.replace_modules(vec![package], window, cx);
        w.relay_native_action("relay_open_project", &request, window, cx);
        assert_eq!(
            calls.get(),
            0,
            "Interactive permission alone does not grant Git actions"
        );
        // Replacement invalidates the old process. Create a fresh invocation
        // only after the actual Git permission has been granted.
        w.clear_module_profile(window, cx);
        w.replace_modules(vec![tests::relay()], window, cx);
        attach(w, manager::RELAY, window, cx);
        w.relay_native_action("relay_open_project", &request, window, cx);
        assert_eq!(calls.get(), 1);
        attach(w, manager::ORBIT, window, cx);
        w.relay_native_action("relay_open_project", &request, window, cx);
        assert_eq!(
            calls.get(),
            1,
            "Orbit cannot exercise Relay's native authority"
        );
        w.clear_module_profile(window, cx);
    });
}
