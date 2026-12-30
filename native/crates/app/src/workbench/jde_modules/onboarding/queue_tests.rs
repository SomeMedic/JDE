use super::*;
use crate::{
    extension_enablement::DISABLED_EXTENSIONS_STORAGE_PATH,
    preview::Entrance,
    workbench::part_grid::tests::{open, stores},
};
use exthost::scan::ScannedExtension;

fn disabled_module(w: &mut Workbench, index: usize) {
    let mut m = super::super::super::tests::sample();
    m.manifest.id = IDS[index].into();
    m.enabled = false;
    m.manifest.commands[0].id = "open".into();
    m.manifest.commands[0].surface = ::jde_modules::Surface::Tab;
    m.manifest
        .permissions
        .push(::jde_modules::Permission::Interactive);
    if let Some(key) = manager::orbit_key() {
        m.public_key = key.into();
    }
    w.modules.installed.push(m);
}

fn extensions(w: &mut Workbench, disabled: bool) {
    let first = ScannedExtension {
        id: EXTENSIONS[0].into(),
        location: "fixture".into(),
        description: json!({"name":"python","publisher":"ms-python","version":"1.0.0","extensionPack":[EXTENSIONS[1]]}).into(),
    };
    let other = ScannedExtension {
        id: EXTENSIONS[1].into(),
        location: "second".into(),
        description: json!({"name":"rust-analyzer","publisher":"rust-lang","version":"1.0.0"})
            .into(),
    };
    w.extensions_viewlet.builtins = vec![first.clone(), other];
    w.extensions_viewlet.installed = w.extensions_viewlet.builtins.clone();
    if disabled {
        w.profile_storage.lock().unwrap().set(
            DISABLED_EXTENSIONS_STORAGE_PATH,
            json!([{"id":EXTENSIONS[0]},{"id":EXTENSIONS[1]}]).to_string(),
        );
    } else {
        w.extensions.push(first);
    }
}

#[gpui::test]
fn station_exit_reports_completed_and_pending_tools_before_review_resumes(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.prepare_station(Entrance::Normal, window, cx);
        extensions(w, false);
        disabled_module(w, 0);
        disabled_module(w, 1);
        install_setup_tools(w, vec![0], vec![0, 1], window, cx);
        w.station = None;
    });
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert!(w.dialogs.is_empty());
        let plan = Plan::load(w).unwrap();
        assert_eq!(plan.items[0].1, Status::Ready);
        assert_eq!(plan.items[1].1, Status::Pending);
        let prompt = &w.notifications.model.items[0];
        assert_eq!(prompt.primary.len(), 2);
        for name in [EXTENSIONS[0], "Voyager", "Apollo"] {
            assert!(prompt.message.raw.contains(name));
        }
        w.run_notification_action(prompt.key, 0, window, cx);
    });
    for name in ["Voyager", "Apollo"] {
        cx.run_until_parked();
        w.update(cx, |w, cx| {
            assert_eq!(w.dialogs.len(), 1);
            assert!(w.dialogs[0].dialog.message.contains(name));
            w.close_custom_dialog(1, cx);
        });
    }
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert!(Plan::load(w).is_none());
        assert!(w.modules.running.is_none());
        let summary = &w.notifications.model.items[0].message.raw;
        assert!(summary.contains(EXTENSIONS[0]));
        assert!(summary.contains("Voyager") && summary.contains("Apollo"));
        assert!(summary.contains(tr("Still disabled", "Оставлено выключенным")));
    });
}

#[gpui::test]
fn a_new_window_only_offers_resume_and_discard_does_not_install(app: &mut gpui::TestAppContext) {
    let stores = stores();
    let (w, cx) = open(None, &stores, app);
    w.update(cx, |w, _| {
        Plan {
            profile: profile_id(w).into(),
            ticket: generate_uuid(),
            items: vec![
                (EXTENSIONS[0].into(), Status::Skipped),
                (IDS[0].into(), Status::Disabled),
                (IDS[1].into(), Status::Pending),
            ],
        }
        .store(w);
    });
    drop(w);
    cx.update(|window, _| window.remove_window());
    let (w, cx) = open(Some(std::env::temp_dir()), &stores, app);
    w.update_in(cx, |w, window, cx| w.offer_setup_resume(window, cx));
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert!(w.dialogs.is_empty());
        assert!(w.modules.running.is_none());
        let key = w.notifications.model.items[0].key;
        w.run_notification_action(key, 1, window, cx);
    });
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert!(Plan::load(w).is_none());
        assert!(w.dialogs.is_empty());
        assert!(w.modules.running.is_none());
        let summary = &w.notifications.model.items[0].message.raw;
        assert!(summary.contains(EXTENSIONS[0]) && summary.contains("Apollo"));
        assert!(
            summary.contains("Voyager")
                && !summary.contains(tr("Waiting for review", "Ожидает подтверждения"))
        );
    });
}

#[gpui::test]
fn disabled_tools_only_change_after_an_individual_decision(app: &mut gpui::TestAppContext) {
    for approve in [false, true] {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            extensions(w, true);
            disabled_module(w, 0);
            let states = tool_states(w);
            assert_eq!(states["extensions"][0], "disabled");
            assert_eq!(states["modules"][0], "disabled");
            install_setup_tools(w, vec![0], vec![0], window, cx);
        });
        cx.run_until_parked();
        w.update(cx, |w, cx| {
            assert!(w.dialogs[0].dialog.message.contains(EXTENSIONS[0]));
            w.close_custom_dialog(usize::from(!approve), cx);
        });
        cx.run_until_parked();
        w.update(cx, |w, cx| {
            assert!(w.dialogs[0].dialog.message.contains("Voyager"));
            w.close_custom_dialog(1, cx);
        });
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            let local = w.local_extensions();
            assert_eq!(
                extension_status(&local, EXTENSIONS[0]),
                if approve {
                    Status::Restart
                } else {
                    Status::Disabled
                }
            );
            assert_eq!(extension_status(&local, EXTENSIONS[1]), Status::Disabled);
            assert_eq!(module_status(w, IDS[0]), Status::Disabled);
            let summary = &w.notifications.model.items[0].message.raw;
            assert!(summary.contains("Voyager") && summary.contains(EXTENSIONS[0]));
            assert!(Plan::load(w).is_none());
        });
    }
}

#[gpui::test]
fn changing_profiles_invalidates_the_pending_extension_decision(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        extensions(w, true);
        install_setup_tools(w, vec![0], vec![], window, cx);
    });
    cx.run_until_parked();
    w.update(cx, |w, cx| {
        assert_eq!(w.dialogs.len(), 1);
        w.user_data_profiles.generation += 1;
        w.close_custom_dialog(0, cx);
    });
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert_eq!(
            extension_status(&w.local_extensions(), EXTENSIONS[0]),
            Status::Disabled
        );
        assert_eq!(Plan::load(w).unwrap().items[0].1, Status::Pending);
    });
}

#[gpui::test]
fn resume_rejects_foreign_or_unlisted_tools_and_never_restores_consent(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        let plan =
            json!({"profile":profile_id(w),"ticket":generate_uuid(),"items":[[IDS[0],"pending"]]});
        for (field, value) in [
            ("profile", json!("another-profile")),
            ("items", json!([["unlisted.module", "pending"]])),
            ("items", json!([[IDS[0], "pending"], [IDS[0], "disabled"]])),
            ("approved", json!(true)),
            ("items", json!([[IDS[0], "approved"]])),
        ] {
            let mut invalid = plan.clone();
            invalid[field] = value;
            w.profile_storage
                .lock()
                .unwrap()
                .set(KEY, invalid.to_string());
            assert!(Plan::load(w).is_none());
            w.offer_setup_resume(window, cx);
        }
        assert!(w.dialogs.is_empty());
        assert!(w.modules.running.is_none());
    });
}
