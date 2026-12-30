use super::super::{
    session_tests::{attach, queued},
    tests as fixtures,
};
use super::*;
use crate::workbench::part_grid::tests::{open, stores};
use manager::{CASSINI, HORIZON, MISSION, NEXUS, ORBIT, RELAY, STRATA};

fn message(target: &str, kind: &str, data: Value) -> Value {
    json!({"action":"jde_link","target":target,"type":kind,"data":data})
}

fn route(from: &str, to: &str, kind: &str, data: Value) -> Option<&'static str> {
    serde_json::from_value::<Link>(message(to, kind, data))
        .ok()?
        .destination(from)
}

#[test]
fn explicit_directions_only_and_no_hidden_credentials() {
    let branch = json!({"task":"JDE-3","branch":"task/jde-3"});
    assert_eq!(
        route(MISSION, "apollo", "branch", branch.clone()),
        Some(RELAY)
    );
    assert_eq!(
        route(RELAY, "mission", "branchCreated", branch.clone()),
        Some(MISSION)
    );
    assert_eq!(route(BURAN, "apollo", "branch", branch), None);
    let mut pg = json!({"host":"127.0.0.1","port":5402,"name":"pg","engine":"postgres"});
    assert_eq!(
        route(BURAN, "kepler", "connection", pg.clone()),
        Some(STRATA)
    );
    assert_eq!(route(BURAN, "hubble", "connection", pg.clone()), None);
    pg["engine"] = json!("redis");
    assert_eq!(
        route(BURAN, "hubble", "connection", pg.clone()),
        Some(NEXUS)
    );
    pg["password"] = json!("no");
    assert_eq!(route(BURAN, "hubble", "connection", pg), None);
    for url in [
        "file:///tmp/x",
        "http://localhost:8000",
        "https://example.test/",
        "http://127.0.0.1:0",
        "http://user@127.0.0.1:5000",
        "http://127.0.0.1:3000/admin",
    ] {
        assert_eq!(route(BURAN, "horizon", "open", json!({"url":url})), None);
    }
    assert_eq!(
        route(
            BURAN,
            "horizon",
            "open",
            json!({"url":"http://127.0.0.1:3000"})
        ),
        Some(HORIZON)
    );
    for url in [
        "file:///tmp/x",
        "http://name:pass@example.test",
        "https://example.test/a?apikey=no",
        "https://example.test/#no",
    ] {
        assert_eq!(
            route(
                HORIZON,
                "voyager",
                "request",
                json!({"url":url,"method":"GET"})
            ),
            None
        );
    }
    let req = json!({"url":"https://example.test/post","method":"POST"});
    assert_eq!(
        route(HORIZON, "voyager", "request", req.clone()),
        Some(ORBIT)
    );
    let mut forged = message("voyager", "request", req);
    forged["source"] = json!("horizon");
    assert!(serde_json::from_value::<Link>(forged).is_err());
}

const RESOURCES: [(&str, &str, &str, &str); 8] = [
    ("cassini", CASSINI, "document", "3:docs/guide.pdf"),
    ("voyager", ORBIT, "request", "set/get"),
    ("apollo", RELAY, "commit", "abc1234"),
    ("pioneer", PIONEER, "server", "station"),
    ("horizon", HORIZON, "page", "b0"),
    ("kepler", STRATA, "connection", "db"),
    ("hubble", NEXUS, "query", "query1"),
    ("buran", BURAN, "container", "local:container"),
];

#[test]
fn mission_references_round_trip_without_carrying_actions() {
    for (name, module, kind, id) in RESOURCES {
        let mut data = json!({"type":kind,"id":id,"label":"Задача"});
        assert_eq!(
            route(module, "mission", "attach", data.clone()),
            Some(MISSION)
        );
        assert_eq!(route(MISSION, name, "resource", data.clone()), Some(module));
        assert_eq!(route(module, name, "resource", data.clone()), None);
        data["command"] = json!("open");
        assert_eq!(route(MISSION, name, "resource", data), None);
    }
    assert!(
        route(
            MISSION,
            "cassini",
            "resource",
            json!({"type":"document","id":"5:../file.doc","label":"A"})
        )
        .is_none()
    );
}

fn send(w: &mut Workbench, h: &str, msg: Value, window: &mut Window, cx: &mut Context<Workbench>) {
    w.receive_module_panel_message(
        h,
        &json!({"message":msg.to_string(),"buffers":[]}),
        window,
        cx,
    );
}

#[gpui::test]
fn mission_round_trips_visit_only_the_requested_tab_with_all_nine_editors_open(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(
            vec![
                fixtures::mission(),
                fixtures::pioneer(),
                fixtures::cassini(),
                fixtures::orbit(),
                fixtures::horizon(),
                fixtures::strata(),
                fixtures::nexus(),
                fixtures::relay(),
                fixtures::buran(),
            ],
            window,
            cx,
        );
        let ready = json!({"action":"jde_links_ready","version":1});
        let peers = RESOURCES.map(|(alias, module, kind, id)| {
            let (_, h) = attach(w, module, window, cx);
            send(w, &h, ready.clone(), window, cx);
            (alias, h, json!({"type":kind,"id":id,"label":"Atlas"}))
        });
        let (_, board) = attach(w, MISSION, window, cx);
        send(w, &board, ready, window, cx);
        for (alias, h, data) in &peers {
            // A background tab cannot take focus by sending a navigation command.
            let before = queued(w, &board).len();
            let reply = message("mission", "attach", data.clone());
            send(w, h, reply.clone(), window, cx);
            assert_eq!(queued(w, &board).len(), before);
            send(
                w,
                &board,
                message(alias, "resource", data.clone()),
                window,
                cx,
            );
            assert_eq!(
                queued(w, h),
                [json!({"kind":"jde_link","source":"mission","type":"resource","data":data})]
            );
            send(w, h, reply, window, cx);
            let inbound = queued(w, &board);
            assert_eq!(inbound.len(), before + 1);
            assert_eq!(
                inbound[before],
                json!({"kind":"jde_link","source":alias,"type":"attach","data":data})
            );
        }
        assert!(peers.iter().all(|(_, h, _)| queued(w, h).len() == 1));
        for (alias, kind, id) in [
            ("apollo", "branch", "feature/atlas"),
            ("hubble", "connection", "cache"),
        ] {
            let (_, h, _) = peers.iter().find(|(peer, _, _)| *peer == alias).unwrap();
            let data = json!({"type":kind,"id":id,"label":"Atlas"});
            send(
                w,
                &board,
                message(alias, "resource", data.clone()),
                window,
                cx,
            );
            assert_eq!(queued(w, h).len(), 2);
            assert_eq!(queued(w, h)[1]["data"], data);
            send(w, h, message("mission", "attach", data.clone()), window, cx);
            assert_eq!(queued(w, &board).last().unwrap()["data"], data);
        }
        assert_eq!(queued(w, &board).len(), 10);
        assert!(w.modules.links.pending.is_empty());
    });
}

#[gpui::test]
fn handoff_to_an_open_editor_is_directed_and_stale_sources_are_ignored(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![fixtures::horizon(), fixtures::orbit()], window, cx);
        let (_, destination) = attach(w, ORBIT, window, cx);
        let (_, source) = attach(w, HORIZON, window, cx);
        for id in [&destination, &source] {
            send(
                w,
                id,
                json!({"action":"jde_links_ready","version":1}),
                window,
                cx,
            );
        }
        let data = json!({"url":"https://example.test/api","method":"POST"});
        let msg = message("voyager", "request", data.clone());
        send(w, &source, msg.clone(), window, cx);
        assert!(queued(w, &source).is_empty());
        assert_eq!(
            queued(w, &destination),
            [json!({"kind":"jde_link","source":"horizon","type":"request","data":data})]
        );
        w.module_panel_closed(&source, cx);
        send(w, &source, msg, window, cx);
        assert_eq!(queued(w, &destination).len(), 1);
        assert!(!w.modules.links.ready.contains(&source));
    });
}

#[gpui::test]
fn pending_link_waits_for_exact_invocation_and_profile(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![fixtures::horizon(), fixtures::buran()], window, cx);
        let (job, destination) = attach(w, HORIZON, window, cx);
        let delayed = w.modules.view.take();
        let (_, source) = attach(w, BURAN, window, cx);
        let ready = json!({"action":"jde_links_ready","version":1});
        send(w, &source, ready.clone(), window, cx);
        let msg = message("horizon", "open", json!({"url":"http://127.0.0.1:9000"}));
        send(w, &source, msg.clone(), window, cx);
        send(w, &source, msg.clone(), window, cx);
        assert_eq!(w.modules.links.pending.len(), 1);
        w.with_module_session(&job, |w| w.modules.view = delayed);
        send(w, &destination, ready.clone(), window, cx);
        send(w, &destination, ready.clone(), window, cx);
        assert_eq!(queued(w, &destination).len(), 1);
        assert!(w.modules.links.pending.is_empty());
        w.modules.links.ready.remove(&destination);
        w.modules.links.pending.push(Pending {
            sender: source.clone(),
            recipient: Arc::downgrade(&job),
            context: ModuleContext::capture(w),
            started: Instant::now(),
            link: serde_json::from_value(msg).unwrap(),
            _expiry: gpui::Task::ready(()),
        });
        w.modules.profile += 1;
        send(w, &destination, ready, window, cx);
        assert!(w.modules.links.pending.is_empty());
        assert_eq!(queued(w, &destination).len(), 1);
    });
}

#[gpui::test]
fn docker_grant_is_bound_to_both_views_and_revoked_on_close(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![fixtures::pioneer(), fixtures::buran()], window, cx);
        let (_, b) = attach(w, BURAN, window, cx);
        let (_, p) = attach(w, PIONEER, window, cx);
        for h in [&p, &b] {
            send(
                w,
                h,
                json!({"action":"jde_links_ready","version":1}),
                window,
                cx,
            );
        }
        let token = "f".repeat(32);
        let request = message(
            "pioneer",
            "dockerRequest",
            json!({"session":token,"id":1,"op":"list","container":""}),
        );
        send(w, &b, request.clone(), window, cx);
        assert!(queued(w, &p).is_empty());
        send(
            w,
            &p,
            message("buran", "docker", json!({"session":token,"name":"Atlas"})),
            window,
            cx,
        );
        send(w, &b, request.clone(), window, cx);
        send(w, &b, request.clone(), window, cx);
        let mut overlapping = request.clone();
        overlapping["data"]["id"] = json!(2);
        send(w, &b, overlapping, window, cx);
        assert_eq!(queued(w, &p).len(), 1);
        let reply = message(
            "buran",
            "dockerResult",
            json!({"session":token,"id":1,"ok":true,"containers":[]}),
        );
        send(w, &p, reply.clone(), window, cx);
        send(w, &p, reply, window, cx);
        assert_eq!(queued(w, &b).len(), 2);
        // Close the source while a mutation is in flight. Its outcome is
        // unknown, so a late success must not land or trigger a retry.
        let stop = message(
            "pioneer",
            "dockerRequest",
            json!({"session":token,"id":2,"op":"stop","container":"a".repeat(64)}),
        );
        send(w, &b, stop.clone(), window, cx);
        assert_eq!(queued(w, &p).len(), 2);
        assert_eq!(w.modules.links.docker.as_ref().unwrap().outstanding, Some(2));
        w.module_panel_closed(&p, cx);
        assert!(w.modules.links.docker.is_none());
        assert_eq!(queued(w, &b)[2]["type"], "dockerClosed");
        send(
            w,
            &p,
            message(
                "buran",
                "dockerResult",
                json!({"session":token,"id":2,"ok":true}),
            ),
            window,
            cx,
        );
        assert_eq!(queued(w, &b).len(), 3);
        send(w, &b, stop, window, cx);
        send(w, &b, request, window, cx);
        assert_eq!(queued(w, &p).len(), 2);
    });
}

#[gpui::test]
fn delayed_docker_launch_expires_or_can_be_withdrawn(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    let token = "b".repeat(32);
    let grant = message("buran", "docker", json!({"session":token,"name":"Atlas"}));
    let (p, b, job, delayed) = w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![fixtures::pioneer(), fixtures::buran()], window, cx);
        let (job, b) = attach(w, BURAN, window, cx);
        let delayed = w.modules.view.take();
        let (_, p) = attach(w, PIONEER, window, cx);
        send(
            w,
            &p,
            json!({"action":"jde_links_ready","version":1}),
            window,
            cx,
        );
        send(w, &p, grant.clone(), window, cx);
        assert_eq!(w.modules.links.pending.len(), 1);
        send(
            w,
            &p,
            message("buran", "dockerClosed", json!({"session":token})),
            window,
            cx,
        );
        assert!(w.modules.links.pending.is_empty());
        send(w, &p, grant, window, cx);
        assert_eq!(w.modules.links.pending.len(), 1);
        (p, b, job, delayed)
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(OPEN_TIMEOUT + Duration::from_secs(1));
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert!(w.modules.links.pending.is_empty());
        w.with_module_session(&job, |w| w.modules.view = delayed);
        send(
            w,
            &b,
            json!({"action":"jde_links_ready","version":1}),
            window,
            cx,
        );
        assert!(queued(w, &b).is_empty());
        assert!(queued(w, &p).is_empty());
        assert!(w.modules.links.docker.is_none());
    });
}

#[gpui::test]
fn only_link_aware_builtin_templates_receive_the_nonce_protected_bridge(
    app: &mut gpui::TestAppContext,
) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        let html = r#"<html><head><!--CSP--></head><body><script nonce="JDE_NONCE">window.jdeLinks?.bind(host, fn, 1);</script></body></html>"#;
        w.replace_modules(vec![fixtures::mission()], window, cx);
        assert!(w.module_link_template(html).is_none());
        attach(w, MISSION, window, cx);
        w.modules.installed[0].manifest.version = "0.1.0".into();
        assert!(w.module_link_template(html).is_none());
        w.modules.installed[0].manifest.version = "0.2.0".into();
        assert!(w.module_link_template("<html><head><!--CSP--></head></html>").is_some());
        let linked = w.module_link_template(html).unwrap();
        let page = super::super::panel::offline_html(&linked).unwrap();
        assert!(page.contains("jde_links_ready"));
        assert!(!page.contains("JDE_NONCE"));
        assert_eq!(page.matches("<script nonce=").count(),2);
        w.modules.installed[0].enabled = false;
        assert!(w.module_link_template(html).is_none());
    });
}

#[test]
fn signed_manifests_match_the_routing_registry_and_host_transition() {
    use semver::{Version, VersionReq};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    let mut aliases = HashSet::new();
    let mut ids = HashSet::new();
    for b in manager::BUILTINS {
        assert!(ids.insert(b.id) && aliases.insert(b.alias));
        let path = root
            .join(b.id.strip_prefix("jde.").unwrap())
            .join("module.json");
        let manifest: ::jde_modules::Manifest =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(manifest.id, b.id);
        assert_eq!(manifest.name.en, b.name);
        assert_eq!(manifest.name.ru, b.name);
        assert_eq!(b.name.to_lowercase(), b.alias);
        assert!(
            Version::parse(&manifest.version).unwrap() >= Version::parse(b.links_since).unwrap()
        );
        let hosts = VersionReq::parse(&manifest.jde).unwrap();
        for host in ["0.1.10", "0.1.11", "0.2.0"] {
            assert!(
                hosts.matches(&Version::parse(host).unwrap()),
                "{} on {host}",
                b.id
            );
        }
        assert!(!hosts.matches(&Version::new(0, 3, 0)));
        assert!(manager::can_open_builtin(
            &manifest,
            "reviewed",
            Some("reviewed")
        ));
    }
    assert_eq!(
        ids.len(),
        std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| e.path().join("module.json").is_file())
            .count()
    );
}

#[test]
fn both_document_formats_and_all_ten_resource_kinds_round_trip() {
    for (name, module, kind, id) in RESOURCES.into_iter().chain([
        ("apollo", RELAY, "branch", "feature/atlas"),
        ("hubble", NEXUS, "connection", "cache"),
        (
            "cassini",
            CASSINI,
            "document",
            "1@0123456789abcdef:docs/guide.pdf",
        ),
    ]) {
        let data = json!({"type":kind, "id":id, "label":"Atlas"});
        assert_eq!(
            route(module, "mission", "attach", data.clone()),
            Some(MISSION)
        );
        assert_eq!(route(MISSION, name, "resource", data), Some(module));
    }
    for id in [
        "0:a.pdf",
        "1@:a.pdf",
        "1@a:a.pdf",
        "1@0123456789abcdeF:a.pdf",
        "2@0123456789abcdef:../a.pdf",
    ] {
        assert_eq!(
            route(
                MISSION,
                "cassini",
                "resource",
                json!({"type":"document","id":id,"label":"Atlas"})
            ),
            None
        );
    }
}

#[gpui::test]
fn stale_and_unknown_protocols_dont_receive_or_replay_queued_links(app: &mut gpui::TestAppContext) {
    let (w, cx) = open(None, &stores(), app);
    w.update_in(cx, |w, window, cx| {
        w.replace_modules(vec![fixtures::horizon(), fixtures::buran()], window, cx);
        let (_, destination) = attach(w, HORIZON, window, cx);
        let (_, source) = attach(w, BURAN, window, cx);
        let ready = json!({"action":"jde_links_ready","version":1});
        send(w, &source, ready.clone(), window, cx);
        let msg = message("horizon", "open", json!({"url":"http://127.0.0.1:8080"}));
        send(w, &source, msg.clone(), window, cx);
        assert_eq!(w.modules.links.pending.len(), 1);
        send(
            w,
            &destination,
            json!({"action":"jde_links_ready","version":2}),
            window,
            cx,
        );
        send(w, &destination, ready, window, cx);
        send(w, &source, msg, window, cx);
        assert!(w.modules.links.pending.is_empty());
        assert!(queued(w, &destination).is_empty());
        w.module_panel_closed(&destination, cx);
        assert!(!w.modules.links.unsupported.contains(&destination));
    });
}
