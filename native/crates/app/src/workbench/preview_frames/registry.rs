//! Compare packaged contributions with the same test binary, in a fresh process per package and locale.
//! This exercises the native workbench registry and its resolver. It does not start the JavaScript host.

use super::{Arc, HostSync, Languages, Mutex, PathBuf, Registry, Settings, Workbench, Workspace, json};
use crate::{command_palette, contextkey::Expr, keybindings, menus};
use exthost::scan::ScannedExtension;
use gpui::{TestAppContext, Window};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn configuration(extensions: &[ScannedExtension]) -> Registry {
    let descriptions = extensions.iter().map(|e| (e.id.as_str(), &*e.description)).collect::<Vec<_>>();
    Registry::with_extensions(&descriptions)
}

fn condition(expr: &Option<Expr>) -> Option<String> {
    expr.as_ref().map(Expr::serialize)
}

fn menu_rule(item: &menus::MenuItem) -> Value {
    let entry = match &item.entry {
        menus::Entry::Command { id, precondition, toggled, alt } => json!({
            "command": id, "precondition": condition(precondition),
            "toggled": toggled.as_ref().map(|t| json!([t.condition.serialize(), t.title, t.icon])),
            "alt": alt.as_ref().map(|a| json!([a.id, a.title, condition(&a.precondition)])),
        }),
        menus::Entry::Submenu { submenu, toggled } => json!({"submenu": format!("{submenu:?}"), "toggled": condition(toggled)}),
    };
    json!({"title": item.title, "group": item.group, "order": item.order, "when": condition(&item.when), "entry": entry})
}

fn menu_action(action: &menus::MenuAction) -> Value {
    match action {
        menus::MenuAction::Command { id, title, enabled, checked, alt } => json!({
            "command": id, "title": title, "enabled": enabled, "checked": checked, "alt": alt,
        }),
        menus::MenuAction::Submenu { title, actions, checked } => json!({
            "title": title, "checked": checked, "actions": actions.iter().map(menu_action).collect::<Vec<_>>(),
        }),
        menus::MenuAction::Separator => Value::Null,
    }
}

fn dispatch(item: &keybindings::Item) -> Vec<String> {
    item.chords.iter().filter_map(|chord| chord.dispatch().or_else(|| chord.single_modifier_dispatch().map(str::to_owned))).collect()
}

fn binding(item: &keybindings::Item) -> Value {
    json!({
        "command": item.command, "label": keybindings::label(&item.keybinding), "dispatch": dispatch(item),
        "args": item.args, "when": condition(&item.when), "default": item.is_default, "bubble": item.bubble,
        "source": item.extension.as_ref().map(|e| &e.id), "systemWide": item.system_wide, "sourceKey": item.source_key,
    })
}

fn snapshot(w: &Workbench, window: &Window) -> Value {
    let extensions = w.extensions.iter().map(|e| json!({"id": e.id, "version": e.description["version"], "builtin": e.description["isBuiltin"]})).collect::<Vec<_>>();
    let commands = w.commands.ids().collect::<BTreeSet<_>>();
    let palette = w.quick_access.menu.iter().map(|item| json!({
        "command": item.id, "title": item.title, "category": item.category, "description": item.description,
        "when": condition(&item.when), "precondition": condition(&item.precondition), "source": item.source.as_ref().map(|e| &e.id),
    })).collect::<Vec<_>>();
    let mut menus = BTreeMap::<_, Vec<Value>>::new();
    let mut ids = BTreeMap::new();
    for item in &w.menus {
        let name = format!("{:?}", item.menu);
        ids.insert(name.clone(), item.menu);
        menus.entry(name).or_default().push(menu_rule(item));
    }
    let containers = w.tree_views.containers.iter().map(|c| json!({
        "id": c.id, "key": c.key, "title": c.title, "location": format!("{:?}", c.location),
    })).collect::<Vec<_>>();
    let views = w.tree_views.views.iter().map(|v| json!({
        "id": v.id, "name": v.name, "when": condition(&v.when), "container": v.container,
        "hidden": v.hide_by_default, "collapsed": v.collapsed, "webview": v.webview, "enabled": v.enabled(w),
        "shown": w.shown_views_of(&v.container).contains(&v.id),
    })).collect::<Vec<_>>();
    let resolver = &w.keybindings.resolver;
    let bindings = resolver.keybindings().iter().map(binding).collect::<Vec<_>>();
    let mut sequences = BTreeSet::new();
    for item in resolver.keybindings() {
        let keys = dispatch(item);
        for n in 1..=keys.len() {
            sequences.insert(keys[..n].to_vec());
        }
    }
    let settings = {
        let settings = w.settings.lock().unwrap();
        let registry = &settings.registry;
        registry.keys().iter().map(|key| {
            let p = registry.property(key).expect("registered property");
            (key.clone(), json!({"scope": format!("{:?}", p.scope), "source": p.source, "restricted": p.restricted,
                "default": p.default, "schema": &*p.schema}))
        }).collect::<BTreeMap<_, _>>()
    };
    // Keep the live window's base context. Additional cases exercise the same resolver with explicit keys,
    // not simulated key presses or claims about OS-level focus delivery.
    let base = w.key_context(window);
    let mut contexts = BTreeMap::new();
    for (name, overrides) in [
        ("window", json!({})),
        ("editor", json!({"editorFocus":true,"editorTextFocus":true,"textInputFocus":true,"resourceScheme":"file","editorLangId":"rust"})),
        ("selection", json!({"editorFocus":true,"editorTextFocus":true,"textInputFocus":true,"editorHasSelection":true,"resourceScheme":"file","editorLangId":"typescript"})),
        ("explorer", json!({"explorerViewletFocus":true,"filesExplorerFocus":true,"explorerResourceIsFolder":true,"resourceScheme":"file"})),
        ("search", json!({"searchViewletVisible":true,"searchViewletFocus":true,"searchInputBoxFocus":true,"inputFocus":true})),
        ("terminal", json!({"terminalFocus":true,"terminalIsOpen":true,"terminalTextSelected":true,"terminalCount":1})),
        ("git", json!({"scmProvider":"git","scmProviderCount":1,"gitOpenRepositoryCount":1,"scmResourceGroup":"workingTree"})),
        ("debug", json!({"inDebugMode":true,"debugState":"stopped","debugType":"node"})),
        ("extensions", json!({"activeViewlet":"workbench.view.extensions","extensionStatus":"installed"})),
    ] {
        let mut keys: HashMap<_, _> = base.clone();
        keys.extend(overrides.as_object().unwrap().clone());
        let visible = ids.iter().map(|(name, id)| {
            let actions = menus::menu_actions(&w.menus, *id, &keys);
            (name, actions.iter().map(menu_action).collect::<Vec<_>>())
        }).collect::<BTreeMap<_, _>>();
        let mut picks = if matches!(name, "editor" | "selection") { command_palette::editor_action_picks(&keys) } else { Vec::new() };
        picks.extend(command_palette::enabled_commands(&w.quick_access.menu, &keys, &w.commands));
        let palette_ids = picks.iter().map(|p| &p.id).collect::<Vec<_>>();
        let resolved = sequences.iter().map(|sequence| {
            let result = match resolver.resolve_dispatch(&keys, sequence, &mut Vec::new()) {
                keybindings::Resolution::NoMatchingKb => Value::Null,
                keybindings::Resolution::MoreChordsNeeded => json!("prefix"),
                keybindings::Resolution::KbFound { command, bubble, args } => json!({"command":command,"bubble":bubble,"args":args}),
            };
            (sequence.join(" "), result)
        }).collect::<BTreeMap<_, _>>();
        contexts.insert(name, json!({"overrides":overrides,"palette":palette_ids,"menus":visible,"resolved":resolved}));
    }
    json!({"extensions":extensions,"commands":commands,"palette":palette,"menus":menus,"views":views,"containers":containers,
        "keybindings":bindings,"contexts":contexts,"settings":settings})
}

#[gpui::test]
#[ignore = "requires a packaged JDE_TEST_APP_ROOT and isolated JDE_TEST_REGISTRY fixture"]
fn capture_packaged_registries(cx: &mut TestAppContext) {
    let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let root = path("JDE_TEST_APP_ROOT");
    let fixture = path("JDE_TEST_REGISTRY");
    let output = path("JDE_TEST_REGISTRY_OUT");
    let locale = std::env::var("JDE_TEST_LOCALE").unwrap();
    assert!(matches!(locale.as_str(), "ru" | "en"));
    assert!(crate::product::is_bundled(&root) && root.join("product.json").is_file());
    assert!(std::env::var_os("VSCODE_GPUI_EXTENSIONS").is_none());
    assert!(crate::update::install::running_bundle().is_none(), "test executable must be outside an application bundle");
    std::fs::create_dir(&output).unwrap();
    crate::product::load(&root, true);
    if crate::product::is_stable() {
        config::registry::use_stable_quality();
    }
    exthost::language_packs::set_nls(exthost::language_packs::resolve_nls(&locale));
    crate::languages::set_app_root(&root);
    let mut extensions = crate::scan_system_extensions(&root).unwrap();
    let theme = crate::theme::load_theme(&extensions, "JDE Moon Dust").unwrap();
    let workspace = Workspace::folder(fixture.join("Orbit"));
    let settings = Settings::load(configuration(&extensions), fixture.join("Clean/User"), Some(workspace.clone()));
    // Update actions read the application service even with updates disabled.
    // Keep that service and its storage local to this package comparison.
    cx.update(|cx| {
        cx.set_global(crate::AppState {
            args: vec!["jde".into()],
            runtime: exthost::Runtime::Bun,
            user_data: output.clone(),
            app_root: root.clone(),
            builtins: extensions.clone(),
            user_extensions_folder: output.join("extensions"),
            shared_storage: Arc::new(Mutex::new(storage::Storage::in_memory())),
        })
    });
    let (workbench, cx) = cx.add_window_view(|window, cx| {
        let mut w = Workbench::new(theme, root, Some(workspace), Languages::new(&extensions), Arc::new(Mutex::new(settings)), HostSync::new(std::sync::mpsc::channel().0), cx);
        w.register_update_actions(window, cx);
        w.load_keybindings(keybindings::default_keybindings(&extensions), fixture.join("Clean/User/keybindings.json"));
        w.set_running_extensions(extensions.clone(), cx);
        w
    });
    let save = |stage: &str, data: Value| {
        let file = std::fs::File::create_new(output.join(format!("{stage}.json"))).unwrap();
        serde_json::to_writer(std::io::BufWriter::new(file), &data).unwrap();
    };
    workbench.update_in(cx, |w, window, cx| {
        save("clean", snapshot(w, window));
        let paths: Vec<PathBuf> = serde_json::from_slice(&std::fs::read(fixture.join("extensions.json")).unwrap()).unwrap();
        for path in paths {
            let extension = exthost::scan::scan_extension(&path, false).unwrap();
            extensions.retain(|e| !e.id.eq_ignore_ascii_case(&extension.id));
            extensions.push(extension);
        }
        let profile = fixture.join("Profile/User");
        *w.settings.lock().unwrap() = Settings::load(configuration(&extensions), profile.clone(), Some(Workspace::folder(fixture.join("Orbit"))));
        w.load_keybindings(keybindings::default_keybindings(&extensions), profile.join("keybindings.json"));
        w.set_running_extensions(extensions, cx);
        save("profile", snapshot(w, window));
        // Change just the extension context key. The view and action must appear without a rescan.
        w.context_keys.insert("jdeRegistryProbe".into(), json!(true));
        save("enabled", snapshot(w, window));
    });
}
