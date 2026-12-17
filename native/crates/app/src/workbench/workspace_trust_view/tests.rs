use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use config::registry::Registry;
use config::service::Settings;
use config::workspace::{Workspace, WorkspaceFolder};
use exthost::extension_management::Job;
use exthost::scan::{ScannedExtension, scan_extension};
use gpui::TestAppContext;
use serde_json::{Value, json};

use crate::commands::Outcome;
use crate::host_sync::HostSync;
use crate::languages::Languages;
use crate::theme::load_theme;
use crate::uri::Uri;
use crate::workbench::Workbench;
use crate::workspace_trust::{STORAGE_KEY, Startup, UNRESOLVED_SOURCE, WorkspaceTrust};

/// The window's trust, with trust enabled and the workbench's own workspace storage.
fn trust_on(workbench: &Workbench, shared: Arc<Mutex<storage::Storage>>, workspace: Option<&Workspace>) -> WorkspaceTrust {
    let startup = Startup { enabled: true, workspace, empty_window_trusted: false, workspace_storage: &mut workbench.workspace_storage.lock().unwrap(), user_data: Path::new("") };
    WorkspaceTrust::new(shared, startup)
}

#[gpui::test]
fn trusting_the_window_starts_the_extensions_it_enables_without_a_reload(cx: &mut TestAppContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let themes = scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
    let theme = load_theme(&[themes], "Dark Modern").unwrap();
    let dir = std::env::temp_dir().join(format!("code-gpui-trust-change-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
    let (sender, messages) = std::sync::mpsc::channel();
    let untrusting = ScannedExtension { id: "port.untrusting".into(), location: PathBuf::from("/extensions/untrusting"), description: json!({ "main": "./extension.js" }).into() };
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), settings, HostSync::new(sender), cx);
        workbench.extensions_viewlet.builtins = vec![untrusting.clone()];
        let shared = Arc::new(Mutex::new(storage::Storage::in_memory()));
        workbench.workspace_trust = trust_on(&workbench, shared, None);
        workbench
    });
    assert!(!workbench.read_with(cx, |workbench, _| workbench.workspace_trust.is_trusted()));
    while messages.try_recv().is_ok() {}

    workbench.update_in(cx, |workbench, window, cx| workbench.set_workspace_trust(true, window, cx));
    cx.run_until_parked();
    let sent: Vec<_> = messages.try_iter().collect();
    let delta = sent.iter().find_map(|message| match &message.extensions {
        Some((Job::Delta(to_add, to_remove), _)) => Some((to_add.iter().map(|extension| extension.id.clone()).collect::<Vec<_>>(), to_remove.clone())),
        _ => None,
    });
    assert_eq!(delta, Some((vec!["port.untrusting".to_owned()], Vec::new())), "`$deltaExtensions` adds what trust enables");
    let methods: Vec<&str> = sent.iter().map(|message| message.method).collect();
    assert!(methods.contains(&"$onDidGrantWorkspaceTrust"), "{methods:?}");
    // The workbench's configuration does not hold the added extensions' defaults yet: sent after the delta it would
    // replace the host's, and `git` would read `git.enabled` as unset.
    let delta_at = sent.iter().position(|message| message.extensions.is_some()).expect("the delta");
    assert!(methods[..delta_at].contains(&"$acceptConfigurationChanged") && !methods[delta_at..].contains(&"$acceptConfigurationChanged"), "{methods:?}");
    assert!(workbench.read_with(cx, |workbench, _| workbench.workspace_trust.is_trusted()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A window on `folder` with workspace trust on and one stored entry, the shared storage and what the host is sent.
fn trust_window<'a>(folder: &str, stored: Value, cx: &'a mut TestAppContext) -> (gpui::Entity<Workbench>, &'a mut gpui::VisualTestContext, Arc<Mutex<storage::Storage>>, std::sync::mpsc::Receiver<crate::host_sync::HostMessage>) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let theme = load_theme(&[scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
    let mut shared = storage::Storage::in_memory();
    shared.set(STORAGE_KEY, json!({ "uriTrustInfo": [{ "uri": stored, "trusted": true }] }).to_string());
    let shared = Arc::new(Mutex::new(shared));
    let workspace = Workspace { file: None, folders: vec![WorkspaceFolder::new(Uri::parse(folder).unwrap(), "project".into())], transient: false };
    let trust_storage = shared.clone();
    let (sender, messages) = std::sync::mpsc::channel();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), crate::default_settings(), HostSync::new(sender), cx);
        workbench.workspace_trust = trust_on(&workbench, trust_storage, Some(&workspace));
        workbench
    });
    (workbench, cx, shared, messages)
}

#[cfg(feature = "jde-preview")]
#[test]
fn restricted_mode_hover_keeps_the_three_destinations_in_both_languages() {
    let english = super::restricted_mode_tooltip();
    assert!(english.starts_with("**Restricted Mode**"));
    let _locale = crate::nls::test_pack::russian();
    let russian = super::restricted_mode_tooltip();
    assert!(russian.starts_with("**Ограниченный режим**"));
    for (text, manage, more) in [(english, "Manage", "Learn More"), (russian, "Управление", "Подробнее")] {
        assert!(text.contains(&format!("](command:{})", super::LIST_UNSUPPORTED_EXTENSIONS_COMMAND_ID)));
        assert!(text.contains(&format!("[{manage}](command:{})", super::MANAGE_TRUST_COMMAND_ID)));
        assert!(text.contains(&format!("[{more}]({})", super::LEARN_MORE_URL)));
    }
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn restricted_mode_uses_one_status_entry_and_clicking_it_only_opens_management(cx: &mut TestAppContext) {
    let (workbench, cx, _, _) = trust_window("file:///project", Uri::parse("file:///known").unwrap().to_json(), cx);
    cx.run_until_parked();
    let shield = cx.debug_bounds("status-bar-entry-status.workspaceTrust").expect("visible Restricted Mode shield");
    workbench.read_with(cx, |w, _| {
        assert!(!w.workspace_trust.is_trusted());
        assert_eq!(w.banner_height(), 0.);
        assert!(!w.trust_editor.open);
    });
    cx.simulate_mouse_move(shield.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    workbench.update_in(cx, |w, window, _| {
        assert!(w.hovers.is_shown());
        let text = w.last_hover_text(window).expect("accessible text for the shield");
        assert!(text.contains("Tasks and debugging are disabled") && text.contains("Manage") && text.contains("Learn More"));
    });
    cx.simulate_click(shield.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    workbench.read_with(cx, |w, _| {
        assert!(w.trust_editor.open);
        assert!(!w.hovers.is_shown());
        assert!(!w.workspace_trust.is_trusted());
    });
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn restricted_mode_preserves_banner_preferences_and_falls_back_when_the_entry_is_hidden(cx: &mut TestAppContext) {
    let (workbench, cx, _, _) = trust_window("file:///project", Uri::parse("file:///known").unwrap().to_json(), cx);
    workbench.update_in(cx, |w, window, cx| {
        let set = |key, value| {
            let mut settings = w.settings.lock().unwrap();
            settings.configuration.local_user.set_value(key, value);
            settings.configuration.layers_changed();
        };
        assert!(w.restricted_mode_banner().is_none());
        w.profile_storage.lock().unwrap().set("workbench.statusbar.hidden", json!(["status.workspaceTrust"]).to_string());
        let banner = w.restricted_mode_banner().expect("a hidden status entry still needs the notice");
        assert_eq!(banner.actions, [("Manage", "command:workbench.trust.manage"), ("Learn More", super::LEARN_MORE_URL)]);
        w.profile_storage.lock().unwrap().delete("workbench.statusbar.hidden");
        assert!(w.restricted_mode_banner().is_none());
        w.zen_mode.active = true;
        assert!(w.restricted_mode_banner().is_some());
        w.zen_mode.active = false;
        set("workbench.statusBar.visible", json!(false));
        assert!(w.restricted_mode_banner().is_some());
        set("security.workspace.trust.banner", json!("never"));
        assert!(w.restricted_mode_banner().is_none());
        set("workbench.statusBar.visible", json!(true));
        set("security.workspace.trust.banner", json!("untilDismissed"));
        assert!(w.restricted_mode_banner().is_some());
        w.workspace_storage.lock().unwrap().set(crate::workspace_trust::BANNER_DISMISSED_KEY, "true".into());
        assert!(w.restricted_mode_banner().is_none());
        set("security.workspace.trust.banner", json!("always"));
        assert!(w.restricted_mode_banner().is_some());
        w.workspace_trust.startup_prompt_open = true;
        assert!(w.restricted_mode_banner().is_none());
        w.workspace_trust.startup_prompt_open = false;
        w.set_workspace_trust(true, window, cx);
        assert!(w.workspace_trust.is_trusted());
        assert!(w.restricted_mode_banner().is_none());
    });
}

#[gpui::test]
fn resource_trust_rpc_requires_consent_for_the_exact_resource(cx: &mut TestAppContext) {
    let (workbench, cx, _, _) = trust_window("file:///project", Uri::parse("file:///known").unwrap().to_json(), cx);
    let uri = Uri::parse("file:///different").unwrap().to_json();
    let request = |cx: &mut gpui::VisualTestContext| workbench.update_in(cx, |workbench, window, cx| {
        let request = exthost::session::ForwardedRequest {
            req: 1, proxy: "MainThreadWorkspace", method: "$requestResourceTrust".into(), args: vec![json!({ "uri": uri })],
        };
        workbench.handle_host_request(request, window, cx)
    });
    let Outcome::Pending(mut first) = request(cx) else { panic!("must ask") };
    let Outcome::Pending(mut second) = request(cx) else { panic!("must share the prompt") };
    workbench.update(cx, |workbench, cx| {
        assert_eq!(workbench.dialogs.len(), 1);
        workbench.close_custom_dialog(1, cx);
    });
    cx.run_until_parked();
    for answer in [&mut first, &mut second] {
        assert_eq!(answer.try_recv().unwrap(), Some(Ok(json!(false))));
    }
    let Outcome::Pending(mut granted) = request(cx) else { panic!("denied resource must still ask") };
    workbench.update(cx, |workbench, cx| workbench.close_custom_dialog(0, cx));
    cx.run_until_parked();
    assert_eq!(granted.try_recv().unwrap(), Some(Ok(json!(true))));
    assert!(matches!(request(cx), Outcome::Ready(Ok(Value::Bool(true)))));
    assert!(!workbench.read_with(cx, |workbench, _| workbench.workspace_trust.is_trusted()));
}

#[gpui::test]
fn trust_keys_in_contributed_views_follow_grants_and_revocations(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("trust-views-{}", std::process::id()));
    let uri = Uri::file(&root.to_string_lossy());
    let (workbench, cx, _, _) = trust_window(&uri.to_string(false), Uri::parse("file:///known").unwrap().to_json(), cx);
    workbench.update(cx, |workbench, _| {
        workbench.context_keys.insert("test.ready".into(), json!(true));
        workbench.tree_views.views.push(crate::workbench::tree_view::ContributedView {
            id: "test.trusted", name: "Trusted".into(), container: "explorer".into(), hide_by_default: false,
            collapsed: false, accessibility_help_content: None, webview: false,
            when: crate::contextkey::Expr::deserialize("isWorkspaceTrustEnabled && isWorkspaceTrusted && test.ready"),
        });
    });
    for trusted in [false, true, false] {
        workbench.update_in(cx, |workbench, window, cx| {
            // Stale extension context must never override a workbench trust key.
            workbench.context_keys.insert("isWorkspaceTrusted".into(), json!(!trusted));
            workbench.set_trusted_folders(std::slice::from_ref(&root), trusted, window, cx);
            let context = workbench.key_context(window);
            assert_eq!(context["isWorkspaceTrusted"], trusted);
            assert_eq!(context.get("test.trusted.active") == Some(&json!(true)), trusted);
            assert_eq!(workbench.shown_tree_views().contains(&"test.trusted"), trusted);
            assert!(matches!(workbench.is_resource_trusted(&uri.to_json()), Outcome::Ready(Ok(Value::Bool(value))) if value == trusted));
        });
    }
    workbench.read_with(cx, |workbench, _| {
        assert_eq!(workbench.extension_host_stopped, Some(0));
        assert!(workbench.is_current_host(1), "revocation must replace the trusted host");
    });
}

#[gpui::test]
fn trusting_a_window_whose_source_is_unresolved_cancels_the_request(cx: &mut TestAppContext) {
    // workspaceTrust.test.ts 'does not inherit base trust before the source provider is available'.
    let base = json!({ "$mid": 1, "path": "/microsoft/project", "scheme": "vscode-vfs", "authority": "github" });
    let mut answers = Vec::new();
    for folder in ["vscode-vfs://github+7b2276223a317d/microsoft/project", "vscode-vfs://github/microsoft/other"] {
        let (workbench, cx, shared, _) = trust_window(folder, base.clone(), cx);
        let before = shared.lock().unwrap().get(STORAGE_KEY).map(str::to_owned);
        let outcome = workbench.update_in(cx, |workbench, window, cx| workbench.request_workspace_trust(&json!({}), window, cx));
        let Outcome::Pending(mut answer) = outcome else { panic!("the request asks") };
        cx.run_until_parked();
        workbench.update(cx, |workbench, cx| workbench.close_custom_dialog(0, cx));
        cx.run_until_parked();
        let errors = workbench.read_with(cx, |workbench, _| workbench.notifications.model.items.iter().filter(|item| item.message.raw == UNRESOLVED_SOURCE).count());
        let trusted = workbench.read_with(cx, |workbench, _| workbench.workspace_trust.is_trusted());
        let stored_changed = shared.lock().unwrap().get(STORAGE_KEY).map(str::to_owned) != before;
        // 'an unresolved workspace trust request completes and can be requested again': a second request opens a dialog.
        drop(workbench.update_in(cx, |workbench, window, cx| workbench.request_workspace_trust(&json!({}), window, cx)));
        cx.run_until_parked();
        let asks_again = workbench.read_with(cx, |workbench, _| workbench.dialogs.len()) == 1;
        answers.push((answer.try_recv().unwrap(), errors, trusted, stored_changed, asks_again));
    }
    assert_eq!(answers, [(Some(Ok(Value::Null)), 1, false, false, true), (Some(Ok(json!(true))), 0, true, true, false)]);
}

#[gpui::test]
fn an_extension_asks_for_the_trust_of_a_resource_of_any_scheme(cx: &mut TestAppContext) {
    let base = json!({ "$mid": 1, "path": "/microsoft/project", "scheme": "vscode-vfs", "authority": "github" });
    let (workbench, cx, _, _) = trust_window("vscode-vfs://github/microsoft/project", base, cx);
    let asked = |uri: Value, cx: &mut gpui::VisualTestContext| match workbench.read_with(cx, |workbench, _| workbench.is_resource_trusted(&uri)) {
        Outcome::Ready(answer) => answer,
        Outcome::Pending(_) => panic!("answered at once"),
    };
    let virtual_file = json!({ "$mid": 1, "scheme": "vscode-vfs", "authority": "github", "path": "/microsoft/project/a.ts", "query": "ref=main" });
    let local_file = json!({ "$mid": 1, "scheme": "file", "path": "/microsoft/project/a.ts" });
    let untitled = json!({ "$mid": 1, "scheme": "untitled", "path": "Untitled-1" });
    let answers: Vec<_> = [virtual_file, local_file, untitled].into_iter().map(|uri| asked(uri, cx)).collect();
    assert_eq!(answers, [Ok(json!(true)), Ok(json!(false)), Ok(json!(true))]);
    // `getUriTrustInfo` answers trusted while trust is disabled, before the URI is read (`uri_parts` refuses this one).
    workbench.update(cx, |workbench, _| workbench.workspace_trust.enabled = false);
    assert_eq!(asked(json!({ "scheme": "" }), cx), Ok(json!(true)));
}

#[gpui::test]
fn a_file_resource_on_another_host_is_not_a_local_trusted_folder(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("code-gpui-trust-host-{}", std::process::id()));
    let path = Uri::file(&dir.to_string_lossy()).path;
    let (workbench, cx, _, _) = trust_window("vscode-vfs://github/microsoft/project", json!({ "$mid": 1, "scheme": "file", "path": path }), cx);
    let file = Uri::file(&dir.join("a.ts").to_string_lossy());
    let on_host = Uri { authority: "evil".into(), ..file.clone() };
    let answers: Vec<_> = [file, on_host].iter().map(|uri| match workbench.read_with(cx, |workbench, _| workbench.is_resource_trusted(&uri.to_json())) {
        Outcome::Ready(answer) => answer,
        Outcome::Pending(_) => panic!("answered at once"),
    }).collect();
    assert_eq!(answers, [Ok(json!(true)), Ok(json!(false))]);
}

#[gpui::test]
fn trusting_the_window_s_folder_in_the_trust_editor_grants_trust(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("code-gpui-trust-editor-grant-{}", std::process::id()));
    let unrelated = json!({ "$mid": 1, "path": "/microsoft/project", "scheme": "vscode-vfs", "authority": "github" });
    let (workbench, cx, _, messages) = trust_window(&Uri::file(&dir.to_string_lossy()).to_string(false), unrelated, cx);
    cx.run_until_parked();
    while messages.try_recv().is_ok() {}
    workbench.update_in(cx, |workbench, window, cx| workbench.set_trusted_folders(std::slice::from_ref(&dir), true, window, cx));
    cx.run_until_parked();
    let methods: Vec<&str> = messages.try_iter().map(|message| message.method).collect();
    assert_eq!(methods, ["$acceptConfigurationChanged", "$onDidGrantWorkspaceTrust"]);
    assert!(workbench.read_with(cx, |workbench, _| workbench.workspace_trust.is_trusted()));
}

/// workspace.contribution.ts `showModalOnStart`: no startup prompt for a virtual workspace unless a folder is `http` or
/// `https`; a `file` folder, or a workspace file without folders, gets it.
#[gpui::test]
fn the_startup_prompt_skips_a_virtual_workspace_but_not_a_network_one(cx: &mut TestAppContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let dir = std::env::temp_dir().join(format!("code-gpui-trust-startup-virtual-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("User")).unwrap();
    std::fs::write(dir.join("User").join("settings.json"), json!({ "security.workspace.trust.startupPrompt": "always" }).to_string()).unwrap();
    let folder = |uri: &str| WorkspaceFolder::new(Uri::parse(uri).unwrap(), "project".into());
    let vfs = "vscode-vfs://github/microsoft/vscode";
    let workspaces = [vec![folder(vfs)], vec![folder(vfs), folder("HTTPS://example.com/folder")], vec![folder(vfs), WorkspaceFolder::file(dir.clone(), "local".into())], Vec::new()];
    let mut shown = Vec::new();
    for folders in workspaces {
        let theme = load_theme(&[scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
        let workspace = Workspace { file: Some(dir.join("project.code-workspace")), folders, transient: false };
        let (workbench, cx) = cx.add_window_view(|_, cx| {
            let mut workbench = Workbench::new(theme, app_root.clone(), Some(workspace.clone()), Languages::new(&[]), Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None))), HostSync::new(std::sync::mpsc::channel().0), cx);
            workbench.workspace_trust = trust_on(&workbench, Arc::new(Mutex::new(storage::Storage::in_memory())), Some(&workspace));
            workbench
        });
        workbench.update_in(cx, |workbench, window, cx| workbench.show_trust_modal_on_start(window, cx));
        shown.push(workbench.read_with(cx, |workbench, _| workbench.dialogs.len()));
    }
    assert_eq!(shown, [0, 1, 1, 1]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Trusting a folder from the trust editor of an empty window recalculates its trust from the stored memento, never
/// from `security.workspace.trust.emptyWindow` (on by default): workspaceTrust.ts `calculateWorkspaceTrust` returns a
/// stored `null` as is (`!== undefined`), which is untrusted, and `initializeWorkspaceTrust` does not overwrite it.
#[gpui::test]
fn trusting_a_folder_from_an_empty_window_keeps_its_stored_answer(cx: &mut TestAppContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let theme = load_theme(&[scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
    let dir = std::env::temp_dir().join(format!("code-gpui-trust-empty-window-{}", std::process::id()));
    let memento = r#"{"isEmptyWorkspaceTrusted":null}"#;
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), crate::default_settings(), HostSync::new(std::sync::mpsc::channel().0), cx);
        let workspace_storage = workbench.workspace_storage.clone();
        workspace_storage.lock().unwrap().set("memento/workspaceTrust", memento.into());
        let startup = Startup { enabled: true, workspace: None, empty_window_trusted: true, workspace_storage: &mut workspace_storage.lock().unwrap(), user_data: Path::new("") };
        workbench.workspace_trust = WorkspaceTrust::new(Arc::new(Mutex::new(storage::Storage::in_memory())), startup);
        workbench
    });
    workbench.update_in(cx, |workbench, window, cx| workbench.set_trusted_folders(std::slice::from_ref(&dir), true, window, cx));
    let (trusted, stored) = workbench.read_with(cx, |workbench, _| (workbench.workspace_trust.is_trusted(), workbench.workspace_storage.lock().unwrap().get("memento/workspaceTrust").map(str::to_owned)));
    assert_eq!((trusted, stored.as_deref()), (false, Some(memento)));
}
