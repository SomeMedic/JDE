//! Established editors coexist without sharing messages, focus, cancellation or prompts.
use super::*;
use crate::workbench::part_grid::tests::{open, stores};
use serde_json::json;

const HTML: &str = "<!DOCTYPE html><html><head><!--CSP--></head><body><script nonce=\"JDE_NONCE\">acquireVsCodeApi()</script></body></html>";

pub(super) fn attach(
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

pub(super) fn queued(w: &Workbench, handle: &str) -> Vec<Value> {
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
            "Open reveals the existing Voyager tab"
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
            "Voyager cannot exercise Apollo's native authority"
        );
        w.clear_module_profile(window, cx);
    });
}

fn buran_rows(revision: u64) -> Value {
    json!({"action":"buran_navigator","revision":revision,"liveHost":"colima",
           "rows":[{"kind":"container","level":0,"label":"Containers","count":2,"selected":true},
                   {"kind":"image","level":0,"label":"Images","count":3},
                   {"kind":"group","level":0,"label":"Compose Projects","expanded":true},
                   {"kind":"project","level":1,"label":"App","live":true}]})
}

#[gpui::test]
fn buran_context_and_resource_commands_stay_in_their_tab(app: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, VisualTestContext};
    let (w, cx) = open(None, &stores(), app);
    let (pioneer, buran) = w.update_in(cx, |w, window, cx| {
        // Hit-test the final sidebar layout, independent of the frame clock.
        w.part_grid.motion.seek_ms(Some(215));
        w.replace_modules(vec![tests::pioneer(), tests::buran()], window, cx);
        let (_, pioneer) = attach(w, manager::PIONEER, window, cx);
        w.module_panel_event(buran_rows(1), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(pioneer_rows(1), window, cx);
        let (_, buran) = attach(w, manager::BURAN, window, cx);
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        w.module_ui_event(
            Event::PostMessage {
                message: json!({"kind":"state"}),
                reply,
            },
            window,
            cx,
        );
        assert_eq!(result.try_recv().unwrap(), Ok(()));
        let response = queued(w, &buran);
        assert_eq!(response[0]["buranNavigator"], 1);
        assert!(response[0].get("pioneerNavigator").is_none());
        w.module_panel_event(pioneer_rows(10), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(buran_rows(3), window, cx);
        w.module_panel_event(buran_rows(2), window, cx);
        let mut invalid = buran_rows(4);
        invalid["rows"][1]["kind"] = json!("ubuntu");
        w.module_panel_event(invalid, window, cx);
        let mut invalid = buran_rows(5);
        invalid["liveHost"] = json!("desktop\nlocal");
        w.module_panel_event(invalid, window, cx);
        (pioneer, buran)
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    assert!(cx.debug_bounds("pioneer-sidebar").is_none());
    for name in [
        "buran-context",
        "buran-refresh",
        "buran-item-1",
        "buran-add",
        "buran-settings",
    ] {
        click(name, cx);
    }
    w.read_with(cx, |w, _| {
        assert!(queued(w, &pioneer).is_empty());
        assert_eq!(
            w.module_connection_status(),
            Some(("server-environment", "Docker", "colima"))
        );
        let sent = queued(w, &buran);
        assert_eq!(sent.len(), 6);
        for message in &sent[1..] {
            assert_eq!(message["kind"], "buran_navigation");
            assert_eq!(message["revision"], 3);
        }
        assert_eq!(sent[1]["tool"], "context");
        assert_eq!(sent[2]["tool"], "refresh");
        assert_eq!(sent[3]["row"], 1);
        assert_eq!(sent[3]["menu"], false);
        assert_eq!(sent[4]["tool"], "add");
        assert_eq!(sent[5]["tool"], "settings");
    });
    click("buran-files", cx);
    assert!(cx.debug_bounds("buran-context").is_none());
    click("buran-tree", cx);
    assert!(cx.debug_bounds("buran-context").is_some());
    w.update_in(cx, |w, window, cx| {
        w.module_panel_event(
            json!({"action":"buran_navigator","revision":6,"rows":[]}),
            window,
            cx,
        );
        assert!(w.module_connection_status().is_none());
        assert_eq!(w.editors.editors.len(), 2);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("buran-add").is_some());
}

fn mission_rows(revision: u64) -> Value {
    json!({"action":"mission_navigator","revision":revision,"rows":[
        {"kind":"alltasks","level":0,"label":"All Tasks","count":2,"selected":true},
        {"kind":"task","level":1,"label":"Review the release","status":"review"},
        {"kind":"group","level":0,"label":"Labels","expanded":true},
        {"kind":"label","level":1,"label":"Design","color":"#76bDE2"}
    ]})
}

#[gpui::test]
fn mission_routes_only_valid_current_rows_and_tools_to_its_own_tab(app: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, VisualTestContext};
    let (w, cx) = open(None, &stores(), app);
    let (buran, mission) = w.update_in(cx, |w, window, cx| {
        w.part_grid.motion.seek_ms(Some(215));
        w.replace_modules(vec![tests::buran(), tests::mission()], window, cx);
        let (_, buran) = attach(w, manager::BURAN, window, cx);
        w.module_panel_event(mission_rows(1), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(buran_rows(1), window, cx);
        let (_, mission) = attach(w, manager::MISSION, window, cx);
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        w.module_ui_event(
            Event::PostMessage {
                message: json!({"kind":"state"}),
                reply,
            },
            window,
            cx,
        );
        assert_eq!(result.try_recv().unwrap(), Ok(()));
        let response = queued(w, &mission);
        assert_eq!(response[0]["missionNavigator"], 1);
        assert!(response[0].get("buranNavigator").is_none());
        w.module_panel_event(buran_rows(7), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(mission_rows(3), window, cx);
        w.module_panel_event(mission_rows(2), window, cx);
        for (index, field, value) in [
            (0, "kind", "container"),
            (0, "status", "done"),
            (1, "status", "unknown"),
            (1, "color", "#334455"),
            (3, "color", "#0033gg"),
            (3, "color", "#aabbccdd"),
            (3, "color", "#+00000"),
        ] {
            let mut invalid = mission_rows(4);
            invalid["rows"][index][field] = json!(value);
            w.module_panel_event(invalid, window, cx);
        }
        (buran, mission)
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    assert!(cx.debug_bounds("buran-sidebar").is_none());
    assert!(cx.debug_bounds("mission-refresh").is_none());
    for name in [
        "mission-search",
        "mission-item-1",
        "mission-add",
        "mission-settings",
    ] {
        click(name, cx);
    }
    w.read_with(cx, |w, _| {
        assert!(queued(w, &buran).is_empty());
        assert!(w.module_connection_status().is_none());
        let sent = queued(w, &mission);
        assert_eq!(sent.len(), 5, "Mission events: {sent:?}");
        for message in &sent[1..] {
            assert_eq!(message["kind"], "mission_navigation");
            assert_eq!(message["revision"], 3);
        }
        assert_eq!(sent[1]["tool"], "search");
        assert_eq!(sent[2]["row"], 1);
        assert_eq!(sent[2]["menu"], false);
        assert_eq!(sent[3]["tool"], "add");
        assert_eq!(sent[4]["tool"], "settings");
    });
    w.update_in(cx, |w, window, cx| {
        w.module_panel_event(json!({"action":"mission_show_files"}), window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mission-add").is_none());
    click("mission-tree", cx);
    assert!(cx.debug_bounds("mission-add").is_some());
}

#[gpui::test]
fn mission_opens_project_files_beside_the_task_without_taking_apollo_actions(
    app: &mut gpui::TestAppContext,
) {
    let root = std::path::Path::new(env!("VSCODE_SRC"))
        .join("extensions/theme-defaults")
        .canonicalize()
        .unwrap();
    let (w, cx) = open(Some(root.clone()), &stores(), app);
    let mission = w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![tests::mission()], window, cx);
        let (_, mission) = attach(w, manager::MISSION, window, cx);
        w.modules.running.as_mut().unwrap().project = Some(root.clone());
        w.module_panel_event(mission_rows(1), window, cx);
        w.module_panel_event(
            json!({"action":"relay_open_external","url":"https://example.org"}),
            window,
            cx,
        );
        w.module_panel_event(
            json!({"action":"mission_open_file","path":"../package.json"}),
            window,
            cx,
        );
        mission
    });
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert!(w.dialogs.is_empty());
        assert_eq!(queued(w, &mission)[0]["kind"], "notice");
        assert_eq!(w.groups_in_grid_order().len(), 1);
        w.module_panel_event(
            json!({"action":"mission_open_file","path":"package.json","merge":true}),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert_eq!(w.navigator_view().unwrap().handle, mission);
        let groups = w.groups_in_grid_order();
        assert_eq!(groups.len(), 2);
        let side = groups
            .into_iter()
            .find(|group| *group != w.editors.id)
            .unwrap();
        assert!(
            w.editors
                .group_tabs(side)
                .0
                .iter()
                .any(|editor| editor.document().is("file", &root.join("package.json")))
        );
    });
}

fn pioneer_rows(revision: u64) -> Value {
    json!({"action":"pioneer_navigator","revision":revision,
           "rows":[{"kind":"group","level":0,"label":"Projects","expanded":true},
                   {"kind":"ubuntu","level":1,"label":"Development","live":true,"selected":true},
                   {"kind":"server","level":1,"label":"Production","locked":true}]})
}

#[gpui::test]
fn pioneer_native_tree_isolated_from_hubble_and_rejects_stale_rows(app: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, VisualTestContext};
    let (w, cx) = open(None, &stores(), app);
    let (hubble, pioneer) = w.update_in(cx, |w, window, cx| {
        // GPUI dispatches down and up separately. Sample the finished layout
        // on both events even if the frame clock advances between them.
        w.part_grid.motion.seek_ms(Some(215));
        w.replace_modules(vec![tests::nexus(), tests::pioneer()], window, cx);
        let (_, hubble) = attach(w, manager::NEXUS, window, cx);
        w.module_panel_event(pioneer_rows(20), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(nexus_rows(1), window, cx);
        let (_, pioneer) = attach(w, manager::PIONEER, window, cx);
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        w.module_ui_event(
            Event::PostMessage {
                message: json!({"kind":"state"}),
                reply,
            },
            window,
            cx,
        );
        assert_eq!(result.try_recv().unwrap(), Ok(()));
        let response = queued(w, &pioneer);
        assert_eq!(response[0]["pioneerNavigator"], 1);
        assert!(response[0].get("nexusNavigator").is_none());
        w.module_panel_event(nexus_rows(30), window, cx);
        assert!(w.modules.view.as_ref().unwrap().navigator.is_none());
        w.module_panel_event(pioneer_rows(3), window, cx);
        w.module_panel_event(pioneer_rows(1), window, cx);
        let mut invalid = pioneer_rows(4);
        invalid["rows"][1]["kind"] = json!("mongo");
        w.module_panel_event(invalid, window, cx);
        (hubble, pioneer)
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    assert!(cx.debug_bounds("nexus-sidebar").is_none());
    for name in [
        "pioneer-add",
        "pioneer-search",
        "pioneer-item-1",
        "pioneer-menu-2",
        "pioneer-keys",
    ] {
        click(name, cx);
    }
    w.read_with(cx, |w, _| {
        assert!(queued(w, &hubble).is_empty());
        assert_eq!(
            w.module_connection_status(),
            Some(("remote", "SSH", "Development"))
        );
        let sent = queued(w, &pioneer);
        assert_eq!(sent.len(), 6);
        for message in &sent[1..] {
            assert_eq!(message["kind"], "pioneer_navigation");
            assert_eq!(message["revision"], 3);
        }
        assert_eq!(sent[1]["tool"], "add");
        assert_eq!(sent[2]["tool"], "search");
        assert_eq!(sent[3]["row"], 1);
        assert_eq!(sent[4]["row"], 2);
        assert_eq!(sent[4]["menu"], true);
        assert_eq!(sent[5]["tool"], "keys");
    });
    // Both views share one header. Switching to Files must leave the Pioneer
    // hit target in place and keep the module session alive.
    let tree = cx.debug_bounds("pioneer-tree").unwrap().center();
    assert!(cx.debug_bounds("pioneer-sidebar").unwrap().contains(&tree));
    w.read_with(cx, |w, _| assert!(w.nexus_tree_selected()));
    click("pioneer-files", cx);
    w.read_with(cx, |w, _| assert!(!w.nexus_tree_selected()));
    assert!(cx.debug_bounds("pioneer-search").is_none());
    assert!(cx.debug_bounds("pioneer-tree").unwrap().contains(&tree));
    click("pioneer-tree", cx);
    w.read_with(cx, |w, _| assert!(w.nexus_tree_selected()));
    assert!(cx.debug_bounds("pioneer-add").is_some());
    w.read_with(cx, |w, _| assert_eq!(w.editors.editors.len(), 2));
}

fn nexus_rows(revision: u64) -> Value {
    json!({"action":"nexus_navigator","revision":revision,"engine":"mongo","version":"8","readOnly":true,
        "rows":[{"kind":"mongo","level":0,"label":"Local","expanded":true,"live":true},
        {"kind":"database","level":1,"label":"kepler","expanded":true},
        {"kind":"collections","level":2,"label":"Collections","expanded":true,"count":1},
        {"kind":"collection","level":3,"label":"orders","selected":true}]})
}

#[gpui::test]
fn nexus_native_sash_and_activity_switches_do_not_open_untitled(app: &mut gpui::TestAppContext) {
    use crate::workbench::{layout::Part, search_view::SideBarView};
    use gpui::{px, size};
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.set_part_hidden(Part::SideBar, true, cx);
        w.replace_modules(vec![tests::nexus(), tests::orbit()], window, cx);
        let (cancel, handle) = attach(w, manager::NEXUS, window, cx);
        let bounds = size(px(1280.), px(760.));
        let _ = w.middle_section(bounds, window, cx);
        assert!(!w.side_bar_visible());
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        w.module_ui_event(
            Event::PostMessage {
                message: json!({"kind":"state"}),
                reply,
            },
            window,
            cx,
        );
        assert_eq!(result.try_recv().unwrap(), Ok(()));
        assert_eq!(queued(w, &handle)[0]["nexusNavigator"], 1);
        w.module_panel_event(nexus_rows(1), window, cx);
        let _ = w.middle_section(bounds, window, cx);
        assert!(w.side_bar_visible() && w.nexus_tree_selected());
        assert!(w.part_grid.grid.as_ref().unwrap().is_visible(Part::SideBar));
        for (command, expected) in [
            ("workbench.view.explorer", SideBarView::Explorer),
            ("workbench.view.search", SideBarView::Search),
            ("workbench.view.scm", SideBarView::Scm),
        ] {
            w.select_nexus_tree(true);
            drop(w.execute_command(command, vec![], window, cx));
            let _ = w.middle_section(bounds, window, cx);
            assert!(!w.nexus_tree_selected(), "{command}");
            assert_eq!(w.side_bar_view, expected);
            assert_eq!(w.editors.editors.len(), 1);
            assert!(w.side_bar_visible());
            assert!(!cancel.load(Ordering::Acquire));
        }
        w.select_nexus_tree(true);
        for visible in [false, true] {
            drop(w.execute_command(
                "workbench.action.toggleSidebarVisibility",
                vec![],
                window,
                cx,
            ));
            let _ = w.middle_section(bounds, window, cx);
            assert_eq!(w.side_bar_visible(), visible);
            assert!(w.nexus_tree_selected());
        }
        attach(w, manager::ORBIT, window, cx);
        w.module_panel_event(nexus_rows(100), window, cx);
        let _ = w.middle_section(bounds, window, cx);
        assert!(!w.nexus_tree_selected() && !w.side_bar_visible());
        assert!(!cancel.load(Ordering::Acquire));
        assert_eq!(
            w.workspace_storage
                .lock()
                .unwrap()
                .get("workbench.sideBar.hidden")
                .as_deref(),
            Some("true")
        );
    });
}

#[gpui::test]
fn nexus_toolbar_and_tree_dispatch_only_live_rows_to_their_own_editor(
    app: &mut gpui::TestAppContext,
) {
    use crate::workbench::layout::Part;
    use gpui::{Modifiers, VisualTestContext};
    let (w, cx) = open(None, &stores(), app);
    let handle = w.update_in(cx, |w, window, cx| {
        w.part_grid.motion.seek_ms(Some(215));
        w.set_part_hidden(Part::SideBar, false, cx);
        w.replace_modules(vec![tests::nexus()], window, cx);
        let (_, handle) = attach(w, manager::NEXUS, window, cx);
        w.module_panel_event(nexus_rows(2), window, cx);
        w.module_panel_event(nexus_rows(1), window, cx);
        let mut invalid = nexus_rows(3);
        invalid["rows"][0]["level"] = json!(20);
        w.module_panel_event(invalid, window, cx);
        handle
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    w.read_with(cx, |w, _| {
        let grid = w.part_grid.grid.as_ref().unwrap();
        let [x, y, width, _] = grid.part_bounds(Part::SideBar).unwrap();
        let [start, top, _, _] = grid.part_bounds(Part::Editor).unwrap();
        assert!((x + width - start).abs() < 1. && (y - top).abs() < 1.);
    });
    let sidebar = cx.debug_bounds("nexus-sidebar").unwrap();
    let leaf = cx.debug_bounds("nexus-item-3").unwrap();
    let menu = cx.debug_bounds("nexus-menu-0").unwrap();
    assert!(sidebar.size.width - leaf.size.width <= gpui::px(14.));
    assert!((menu.right() - leaf.right()).abs() < gpui::px(1.));
    click("nexus-add", cx);
    click("nexus-item-3", cx);
    click("nexus-menu-0", cx);
    w.read_with(cx, |w, _| {
        let sent = queued(w, &handle);
        assert_eq!(sent.len(), 3);
        assert_eq!(
            sent[0],
            json!({"kind":"nexus_navigation","revision":2,"tool":"add"})
        );
        assert_eq!(
            sent[1],
            json!({"kind":"nexus_navigation","revision":2,"row":3,"menu":false})
        );
        assert_eq!(
            sent[2],
            json!({"kind":"nexus_navigation","revision":2,"row":0,"menu":true})
        );
    });
    click("nexus-files", cx);
    assert!(cx.debug_bounds("nexus-add").is_none());
    click("nexus-tree", cx);
    assert!(cx.debug_bounds("nexus-add").is_some());
    w.read_with(cx, |w, _| assert_eq!(w.editors.editors.len(), 1));
}

#[gpui::test]
fn horizon_routes_tab_and_inspector_actions_and_opens_source_in_the_existing_split(
    app: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;
    let root = std::path::Path::new(env!("VSCODE_SRC"))
        .join("extensions/theme-defaults")
        .canonicalize()
        .unwrap();
    let (w, cx) = open(Some(root.clone()), &stores(), app);
    let panel = w.update_in(cx, |w,window,cx| {
        let home = std::env::temp_dir().join("jde-horizon-test-profile");
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current: storage::profiles::to_profile("horizon","Horizon",&home,&home,&Default::default(),None),workspace:None,
        });
        w.replace_modules(vec![tests::horizon()],window,cx);
        w.open_file(root.join("package.json"),true,window,cx);
        let (_,panel) = attach(w,manager::HORIZON,window,cx);
        w.modules.running.as_mut().unwrap().project=Some(root.clone());
        assert_eq!(w.module_tree_capability(),Some("horizonNavigator"));
        w.module_panel_event(json!({"action":"horizon_navigator","revision":3,"rows":[
            {"kind":"group","label":"Tabs","level":0},
            {"kind":"webtab","label":"Nord","selected":true,"level":0},
            {"kind":"server","label":"Vite","live":true,"level":0},
            {"kind":"history","label":"History","level":0},
            {"kind":"dom","label":"h1","level":3,"expanded":true},
            {"kind":"style","label":"Color","level":0},
            {"kind":"download","label":"Downloads","level":0},
            {"kind":"code","label":"Open in code","level":0},
            {"kind":"search","label":"Pick an element","level":0},
            {"kind":"profile","label":"Profile · Nord","level":0},
            {"kind":"settings","label":"Horizon settings","level":0}]}),window,cx);
        w.module_panel_event(json!({"action":"horizon_navigator","revision":4,"rows":[{"kind":"container","label":"bad","level":0}]}),window,cx);
        w.module_panel_event(json!({"action":"horizon_navigator","revision":2,"rows":[]}),window,cx);
        panel
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizon-history").is_none());
    let profile = cx.debug_bounds("horizon-item-9").unwrap();
    let last = cx.debug_bounds("horizon-item-8").unwrap();
    assert!(profile.top() > last.bottom() + gpui::px(10.));
    for name in [
        "horizon-item-1",
        "horizon-close-1",
        "horizon-add",
        "horizon-settings",
        "horizon-item-4",
        "horizon-fold-4",
        "horizon-item-10",
    ] {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }
    w.update_in(cx, |w, window, cx| {
        let sent = queued(w, &panel);
        assert_eq!(sent.len(), 7);
        assert_eq!(sent[6]["row"], 10);
        assert!(
            sent.iter()
                .all(|m| m["kind"] == "horizon_navigation" && m["revision"] == 3)
        );
        assert_eq!(sent[0]["row"], 1);
        assert_eq!(sent[1]["menu"], true);
        assert_eq!(sent[2]["tool"], "new");
        assert_eq!(sent[3]["tool"], "options");
        assert_eq!(sent[4]["row"], 4);
        assert_eq!(sent[4]["menu"], false);
        assert_eq!(sent[5]["row"], 4);
        assert_eq!(sent[5]["menu"], true);
        w.module_panel_event(json!({"action":"horizon_split"}), window, cx);
        assert_eq!(w.groups_in_grid_order().len(), 2);
        assert!(!w.nexus_tree_selected());
        w.module_panel_event(
            json!({"action":"horizon_open_file","path":"package.json","line":2,"merge":true}),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert_eq!(w.navigator_view().unwrap().handle, panel);
        assert!(w.dialogs.is_empty());
        let groups = w.groups_in_grid_order();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1], w.editors.id);
        let (tabs, active) = w.editors.group_tabs(groups[0]);
        assert!(
            tabs[active.unwrap()]
                .document()
                .is("file", &root.join("package.json"))
        );
        w.module_panel_event(json!({"action":"horizon_split"}), window, cx);
        assert_eq!(w.groups_in_grid_order().len(), 1);
        assert!(w.nexus_tree_selected());
    });
}

#[gpui::test]
fn cassini_uses_native_pages_and_restores_its_own_split(app: &mut gpui::TestAppContext) {
    let root = std::path::Path::new(env!("VSCODE_SRC"))
        .join("extensions/theme-defaults")
        .canonicalize()
        .unwrap();
    let (w, cx) = open(Some(root.clone()), &stores(), app);
    let panel = w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![tests::cassini()], window, cx);
        w.open_file(root.join("package.json"), true, window, cx);
        let (_, panel) = attach(w, manager::CASSINI, window, cx);
        w.modules.running.as_mut().unwrap().project = Some(root.clone());
        assert_eq!(w.module_tree_capability(), Some("cassiniNavigator"));
        let mut snapshot = json!({
            "action":"cassini_navigator", "revision":4, "title":"Atlas.pdf",
            "section":"pages", "pages":3, "page":1, "rows":[
                {"kind":"page", "label":"Page 1", "level":0, "count":1, "selected":true},
                {"kind":"page", "label":"Page 2", "level":0, "count":2, "live":true},
                {"kind":"page", "label":"Page 3", "level":0, "count":3}
            ]
        });
        w.module_panel_event(snapshot.clone(), window, cx);
        snapshot["title"] = json!("older.pdf");
        snapshot["revision"] = json!(3);
        w.module_panel_event(snapshot.clone(), window, cx);
        snapshot["revision"] = json!(5);
        snapshot["rows"][0]["thumbnail"] = json!("<svg/>");
        w.module_panel_event(snapshot, window, cx);
        assert_eq!(w.webview_panel_mut(&panel).unwrap().title, "Atlas.pdf");
        assert_eq!(w.module_connection_status().unwrap().1, "Cassini");
        panel
    });
    cx.run_until_parked();
    let left = cx.debug_bounds("cassini-item-0").unwrap();
    let right = cx.debug_bounds("cassini-item-1").unwrap();
    assert!(right.left() >= left.right());
    assert_eq!(left.top(), right.top());
    for key in [
        "cassini-item-1",
        "cassini-outline",
        "cassini-bookmarks",
        "cassini-search",
        "cassini-documents",
    ] {
        let b = cx.debug_bounds(key).unwrap();
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    w.update_in(cx, |w, window, cx| {
        let sent = queued(w, &panel);
        assert_eq!(sent.len(), 5);
        assert!(
            sent.iter()
                .all(|m| m["kind"] == "cassini_navigation" && m["revision"] == 4)
        );
        assert_eq!(sent[0]["row"], 1);
        assert_eq!(sent[1]["tool"], "outline");
        assert_eq!(sent[2]["tool"], "bookmarks");
        assert_eq!(sent[3]["tool"], "search");
        assert_eq!(sent[4]["tool"], "files");
        let command = |mode: &str| json!({"action":"cassini_mode","mode":mode});
        w.modules.running.as_mut().unwrap().project = Some(root.join("other"));
        w.module_panel_event(command("split"), window, cx);
        assert_eq!(w.groups_in_grid_order().len(), 1);
        w.modules.running.as_mut().unwrap().project = Some(root.clone());
        for _ in 0..2 {
            w.module_panel_event(command("spread"), window, cx);
            assert!(!w.side_bar_visible());
        }
        for _ in 0..2 {
            w.module_panel_event(command("split"), window, cx);
            assert!(w.side_bar_visible());
            let groups = w.groups_in_grid_order();
            assert_eq!(groups.len(), 2);
            assert_eq!(groups[1], w.editors.id);
            let (tabs, active) = w.editors.group_tabs(groups[0]);
            assert!(
                tabs[active.unwrap()]
                    .document()
                    .is("file", &root.join("package.json"))
            );
        }
        w.module_panel_event(command("atlas"), window, cx);
        assert_eq!(w.groups_in_grid_order().len(), 1);
        assert_eq!(w.navigator_view().unwrap().handle, panel);
        let search = json!({
            "action":"cassini_navigator", "revision":6, "title":"Atlas.pdf",
            "section":"search", "pages":3, "query":"Кассини", "rows":[
                {"kind":"search", "label":"Деление Кассини", "level":0, "count":2, "selected":true}
            ]
        });
        w.module_panel_event(search, window, cx);
    });
    cx.run_until_parked();
    let b = cx.debug_bounds("cassini-item-0").unwrap();
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        let sent = queued(w, &panel);
        assert_eq!(sent.last().unwrap()["revision"], 6);
        assert_eq!(sent.last().unwrap()["row"], 0);
    });
}
