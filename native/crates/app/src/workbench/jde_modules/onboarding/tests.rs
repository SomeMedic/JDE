use super::super::manager;
use super::*;
use crate::workbench::part_grid::tests::{open, stores};
use std::fs;

fn packet(message: Value) -> Value {
    json!({"message":message.to_string(),"buffers":[]})
}

fn selection() -> Value {
    json!({"action":"apply","language":u8::from(!crate::nls::is_russian()),"theme":3,
        "zoom":17,"minimap":true,"extensions":[],"modules":[]})
}

#[test]
fn only_bounded_selections_can_enter_the_install_queue() {
    let mut all = selection();
    all["extensions"] = json!((0..EXTENSIONS.len()).collect::<Vec<_>>());
    all["modules"] = json!((0..IDS.len()).collect::<Vec<_>>());
    assert!(matches!(parse(&packet(all)), Some(Message::Apply { .. })));
    for (field, value) in [
        ("language", json!(2)),
        ("theme", json!(5)),
        ("zoom", json!(10)),
        ("zoom", json!(21)),
        ("extensions", json!([12])),
        ("modules", json!([-1])),
        ("modules", json!([0, 0])),
        ("modules", json!([9])),
        ("extensions", json!(["user.package"])),
        ("minimap", json!(1)),
        ("path", json!("/tmp/file")),
    ] {
        let mut bad = selection();
        bad[field] = value;
        assert!(parse(&packet(bad)).is_none(), "{field}");
    }
    assert!(parse(&packet(json!({"action":"skip","modules":[1]}))).is_none());
    assert!(parse(&packet(json!({"action":"open"}))).is_none());
    let mut raw = packet(selection());
    raw["buffers"] = json!(["AA=="]);
    assert!(parse(&raw).is_none());
    assert!(parse(&json!({"message":" ".repeat(1025),"buffers":[]})).is_none());
}

#[test]
fn artwork_matches_real_catalog_indices() {
    let assets: Value = serde_json::from_str(include_str!("assets.json")).unwrap();
    assert_eq!(assets["items"].as_array().unwrap().len(), IDS.len());
    for (index, id) in IDS.iter().enumerate() {
        assert_eq!(
            assets["items"][index]["name"].as_str(),
            manager::builtin_name(id)
        );
    }
    assert_eq!(assets["themes"].as_array().unwrap().len(), JDE_THEMES.len());
    assert_eq!(EXTENSIONS.len(), 12);
    assert_eq!(include_str!("frame.html").matches("<!--CSP-->").count(), 1);
}

fn send(
    w: &mut Workbench,
    id: &str,
    message: Value,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    w.onboarding_event(
        WebviewEvent {
            id: id.into(),
            channel: "onmessage".into(),
            data: packet(message),
            read: None,
        },
        window,
        cx,
    );
}

#[gpui::test]
fn skip_and_inactive_or_stale_messages_never_write_settings(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        let before = w.setting("editor.fontSize");
        w.prepare_station(Entrance::Normal, window, cx);
        w.modules.onboarding = Some(Session {
            id: "private".into(),
            view: None,
            ready: false,
            active: None,
            inventory: w.modules.inventory,
        });
        send(w, "private", selection(), window, cx);
        send(w, "private", json!({"action":"ready"}), window, cx);
        send(w, "private", selection(), window, cx);
        w.modules.onboarding.as_mut().unwrap().active = Some(true);
        send(w, "stale", selection(), window, cx);
        assert!(w.has_onboarding());
        send(w, "private", json!({"action":"skip"}), window, cx);
        assert!(!w.has_onboarding());
        assert!(w.on_station());
        send(w, "private", selection(), window, cx);
        assert_eq!(w.setting("editor.fontSize"), before);
        assert!(w.modules.running.is_none() && w.dialogs.is_empty());
    });
}

#[gpui::test]
fn applying_review_persists_preferences_and_returns_to_station(app: &mut gpui::TestAppContext) {
    let home = std::env::temp_dir().join(format!("jde-studio-{}", generate_uuid()));
    let user = home.join("User");
    fs::create_dir_all(&user).unwrap();
    let settings = user.join("settings.json");
    fs::write(&settings, r#"{"editor.tabSize": 7}"#).unwrap();
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        *w.settings.lock().unwrap() = config::service::Settings::load(
            config::registry::Registry::with_extensions(&[]),
            user.clone(),
            None,
        );
        w.prepare_station(Entrance::Normal, window, cx);
        w.modules.onboarding = Some(Session {
            id: "private".into(),
            view: None,
            ready: true,
            active: Some(true),
            inventory: w.modules.inventory,
        });
        send(w, "private", selection(), window, cx);
        assert!(!w.has_onboarding());
        assert!(w.on_station());
        assert!(w.editors.active().is_none());
        assert!(w.modules.running.is_none());
        assert_eq!(w.setting("editor.fontSize"), 17);
        assert_eq!(w.setting("editor.minimap.enabled"), true);
        assert_eq!(w.setting("editor.tabSize"), 7);
        assert_eq!(w.setting("workbench.colorTheme"), "JDE Frost");
    });
    let saved = fs::read_to_string(settings).unwrap();
    assert!(saved.contains("JDE Frost") && saved.contains("editor.tabSize"));
    assert!(home.join("argv.json").is_file());
    fs::remove_dir_all(home).unwrap();
}
