use super::*;
use exthost::stores::Stores;

impl Workbench {
    /// Deterministic, network-free gallery metadata for Metal captures and interaction tests.
    pub(in crate::workbench) fn preview_extension_collections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stores = std::mem::replace(&mut self.stores, Stores::new(Vec::new(), "1.150.0"));
        self.extension_collections = Collections::default();
        drop(self.execute_command("jde.extensions.collections", Vec::new(), window, cx));
        self.stores = stores;
        assert!(self.extension_collections.state == LoadState::NoStore);
        self.extension_collections.catalog = Self::store_demo_entries();
        self.extension_collections.state = LoadState::Ready;
        self.notify_editor_view(cx);
    }

    pub(in crate::workbench) fn store_demo_entries() -> Vec<GalleryExtension> {
        let fixture = [
            ("rust-analyzer", "The Rust Programming Language", "0.3.2500", 4.9),
            ("CodeLLDB", "Vadim Chugunov", "1.11.5", 4.8),
            ("Even Better TOML", "tamasfe", "0.21.2", 4.7),
            ("Dependi", "Fill Labs", "0.7.17", 4.8),
            ("Error Lens", "Alexander", "3.26.0", 4.9),
            ("Hex Editor", "Microsoft", "1.11.1", 4.6),
        ];
        COLLECTIONS[0].entries.iter().zip(fixture)
            .enumerate().map(|(i, (&(id, summary), (display_name, publisher_display_name, version, rating)))| {
                let (publisher, name) = id.split_once('.').unwrap();
                GalleryExtension {
                    id: id.into(), name: name.into(), publisher: publisher.into(), display_name: display_name.into(),
                    publisher_display_name: publisher_display_name.into(), store: "fixture".into(), version: version.into(), rating,
                    description: text(summary).into(), install_count: [2_180_250., 950_000., 455_000., 231_000., 156_000., 122_000.][i],
                    categories: vec!["Programming Languages".into()], rating_count: 54.,
                    ..Default::default()
                }
            })
            .collect()
    }
}

#[test]
fn curated_ids_are_unique_and_labels_follow_the_ui_language() {
    for group in COLLECTIONS {
        let mut unique = HashSet::new();
        for &(id, _) in group.entries {
            assert!(exthost::stores::is_extension_identifier(id), "{id}");
            assert!(super::super::extension_store::aurora_key(id).is_some(), "{id}");
            assert!(unique.insert(id.to_ascii_lowercase()), "{id}");
        }
    }
    assert_eq!(extension_count(1), "1 extension");
    assert_eq!(text(COLLECTIONS[1].name), "Web");
    let _russian = crate::nls::test_pack::russian();
    assert_eq!(text(COLLECTIONS[1].name), "Веб");
    assert_eq!(extension_count(2), "2 расширения");
    assert_eq!(extension_count(11), "11 расширений");
    assert_eq!(extension_count(21), "21 расширение");
}

#[gpui::test]
fn collection_selection_respects_local_state_and_the_active_store(cx: &mut gpui::TestAppContext) {
    let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
    let theme = crate::theme::load_theme(
        &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
        "Dark Modern",
    ).unwrap();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        Workbench::new(theme, root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(),
            crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx)
    });
    cx.simulate_resize(gpui::size(px(1440.), px(900.)));
    workbench.update_in(cx, |w, window, cx| {
        w.stores = Stores::new(Vec::new(), "1.150.0");
        w.preview_extension_collections(window, cx);
        let rows = &mut w.extension_collections.catalog;
        rows[0].id = rows[0].id.to_ascii_uppercase();
        rows[2].blocked = true;
        w.extensions_viewlet.installing.push(rows[3].id.clone());
        w.extensions_viewlet.installed.push(exthost::scan::ScannedExtension {
            id: rows[4].id.clone(), location: root.clone(),
            description: serde_json::json!({ "publisher": "usernamehw", "name": "errorlens", "version": "3.26.0" }).into(),
        });
        rows.pop();
        assert_eq!(w.collection_candidates().collect::<Vec<_>>(), ["rust-lang.rust-analyzer", "vadimcn.vscode-lldb"]);
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    click("jde-collection-check-rust-lang.rust-analyzer", cx);
    click("jde-collection-check-tamasfe.even-better-toml", cx);
    workbench.read_with(cx, |w, _| {
        assert_eq!(w.extension_collections.excluded, HashSet::from(["rust-lang.rust-analyzer"]));
    });
    click("jde-collections-select-all", cx);
    workbench.read_with(cx, |w, _| assert_eq!(w.extension_collections.excluded.len(), 2));
    click("jde-collections-select-all", cx);
    workbench.read_with(cx, |w, _| assert!(w.extension_collections.excluded.is_empty()));
    // The test store was removed. Its first lookup fails before any download.
    click("jde-collections-install", cx);
    workbench.read_with(cx, |w, _| {
        assert!(w.extension_collections.batch == Batch::Interrupted);
        assert_eq!(w.extensions_viewlet.installing, ["fill-labs.dependi"]);
    });
    cx.simulate_resize(gpui::size(px(690.), px(900.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("jde-collection-3").unwrap().top() > cx.debug_bounds("jde-collection-0").unwrap().top());
    click("jde-collection-3", cx);
    workbench.read_with(cx, |w, _| {
        assert_eq!(w.extension_collections.active, 3);
        assert!(w.extension_collections.catalog.is_empty());
        assert!(w.extension_collections.state == LoadState::NoStore);
    });
    click("jde-collections-retry", cx);
    assert!(cx.debug_bounds("jde-collections-retry").is_some());
    click("jde-category-1", cx);
    click("jde-category-next", cx);
    workbench.read_with(cx, |w, _| {
        assert_eq!(w.extension_collections.page, 1);
        assert!(w.extension_collections.active().group == Group::Language);
    });
    click("jde-category-prev", cx);
    click("jde-category-0", cx);
    workbench.read_with(cx, |w, _| assert_eq!(w.extension_collections.active, 0));
}

#[test]
#[ignore = "Reads public Open VSX metadata, without installing packages"]
fn live_store_discovery_and_compatible_collections() {
    use exthost::stores::{Origin, QueryOptions, Store, StoreKind, Verify};
    let product: serde_json::Value = serde_json::from_str(include_str!("../../../../../../port/product.json")).unwrap();
    let source = product["extensionStores"].as_array().unwrap().iter().find(|store| store["id"] == "open-vsx").unwrap();
    let store = Store {
        id: "open-vsx".into(), name: "Open VSX".into(), kind: StoreKind::VsCode, enabled: true,
        url: source["url"].as_str().unwrap().to_owned(), verify: Verify::None, origin: Origin::Product,
    };
    let stores = Stores::new(vec![store], "1.150.0");
    let search = QueryOptions { text: "rust".into(), page_size: Some(10), ..Default::default() };
    let (results, _) = stores.search(&search).pop().unwrap().result.unwrap();
    assert!(!results.is_empty());
    assert!(results.iter().all(|e| e.store == "open-vsx"));
    let mut missing = vec![];
    for group in COLLECTIONS {
        let ids = group.entries.iter().map(|(id, _)| ExtensionInfo { id: (*id).into(), ..Default::default() }).collect::<Vec<_>>();
        let entries = stores.get_extensions(&ids, true).unwrap();
        eprintln!("{}: {}/{} compatible", group.name.0, entries.len(), ids.len());
        for item in ids {
            if !entries.iter().any(|e| item.id.eq_ignore_ascii_case(&e.id) && !e.blocked) {
                missing.push(item.id);
            }
        }
        if let Some(analyzer) = entries.iter().find(|e| e.id.eq_ignore_ascii_case("rust-lang.rust-analyzer")) {
            assert!(stores.get_manifest(analyzer).unwrap().is_some());
            assert!(!stores.get_readme(analyzer).unwrap().is_empty());
        }
    }
    assert!(missing.is_empty(), "Unavailable entries: {missing:?}");
}

#[test]
fn every_collection_is_reachable_and_busy_sets_cannot_switch() {
    let mut state = Collections::default();
    let mut reached = HashSet::new();
    assert_eq!(Group::Featured.indices().collect::<Vec<_>>(), [0, 1, 2, 3]);
    for (group, _) in Group::ALL.into_iter().skip(1) {
        let pages = group.indices().count().div_ceil(PAGE_SIZE);
        assert!(pages > 0);
        for page in 0..pages {
            assert!(state.navigate(group, page));
            let mut indices = group.indices().skip(page * PAGE_SIZE).take(PAGE_SIZE).peekable();
            assert_eq!(indices.peek(), Some(&state.active));
            for i in indices {
                assert!(reached.insert(i));
                let set = &COLLECTIONS[i];
                assert!(!set.entries.is_empty() && !set.name.0.is_empty() && !set.name.1.is_empty());
                assert!(set.entries.iter().all(|(_, (en, ru))| !en.is_empty() && !ru.is_empty()));
            }
        }
        let last = state.active;
        assert!(!state.navigate(group, pages));
        assert_eq!(state.active, last);
    }
    assert_eq!(reached.len(), COLLECTIONS.len());
    state.batch = Batch::Running;
    assert!(!state.navigate(Group::Featured, 0));
    state.batch = Batch::Stopping;
    assert!(!state.navigate(Group::Featured, 0));
}
