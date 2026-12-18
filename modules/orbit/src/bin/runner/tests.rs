use super::*;
use std::io::{Read, Write};

fn config() -> Config {
    Config {
        origin: parse_url("http://127.0.0.1:99").unwrap(),
        iterations: 1,
        timeout: 1000,
        folder: None,
        delay: 0,
        scripts: false,
        bail: false,
        scopes: json!({"globals":{},"environment":{},"variables":{}}),
        data: Vec::new(),
    }
}
fn collection(request: Value) -> Value {
    json!({"info":{"name":"private-title"},"item":[{"name":"folder","item":[{"name":"private-name","request":request}]}]})
}
#[test]
fn rejects_active_scripts_auth_files_and_foreign_urls_before_dispatch() {
    let mut cfg = config();
    let mut doc = collection(json!("http://127.0.0.1:99/"));
    doc["event"] = json!([{"listen":"test","script":{"exec":"throw 'secret'"}}]);
    assert!(run(&doc, &mut cfg).unwrap_err().contains("--allow-scripts"));
    for request in [
        json!({"url":"http://127.0.0.1:99","auth":{"type":"bearer"}}),
        json!({"url":"http://127.0.0.1:99","body":{"mode":"file"}}),
        json!({"url":"http://127.0.0.1:99","header":[{"key":"Host","value":"example.test"}]}),
        json!("http://127.0.0.1:98"),
        json!("http://user@127.0.0.1:99"),
        json!("file:///private"),
    ] {
        assert!(run(&collection(request), &mut cfg).is_err());
    }
}
#[test]
fn checks_origin_after_script_changes() {
    let mut cfg = config();
    cfg.scripts = true;
    let mut doc = collection(json!("http://127.0.0.1:99/"));
    doc["event"] = json!([{"listen":"prerequest","script":{"exec":"pm.request.url = 'http://127.0.0.1:98/';"}}]);
    let report = run(&doc, &mut cfg).unwrap();
    assert_eq!(
        report["results"][0]["error"],
        "Request outside allowed origin"
    );
}
#[test]
fn loopback_nested_run_reports_assertions_without_exposing_values() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let mut cfg = config();
    cfg.origin = parse_url(&origin).unwrap();
    cfg.scripts = true;
    cfg.scopes["environment"] = json!({"base":origin,"secret":"private-token"});
    let mut doc = collection(
        json!({"method":"POST","url":{"raw":"{{base}}/items/:id?off=1","variable":[{"key":"id","value":"one"}],"query":[{"key":"off","value":1,"disabled":true},{"key":"q","value":"{{q}}"}]},
        "body":{"mode":"raw","raw":"{{secret}}"},"header":[{"key":"X-Trace","value":"{{secret}}"}]}),
    );
    doc["event"] =
        json!([{"listen":"prerequest","script":{"exec":["pm.variables.set('q','yes');"]}}]);
    doc["item"][0]["event"] = json!([{"listen":"test","script":{"exec":"pm.test('private-label',()=>pm.response.to.have.status(200));"}}]);
    let handle = std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0; 512];
        while !bytes.ends_with(b"private-token") {
            let n = client.read(&mut buf).unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buf[..n]);
        }
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("POST /items/one?q=yes HTTP/1.1"));
        assert!(text.contains("x-trace: private-token"));
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nprivate")
            .unwrap();
    });
    let report = run(&doc, &mut cfg).unwrap();
    assert_eq!(report["failed"], 0, "{report}");
    assert_eq!(report["results"][0]["assertions"], 1);
    assert!(!report.to_string().contains("private"));
    handle.join().unwrap();
}

#[test]
fn cli_rejects_missing_or_ambiguous_authority_and_unbounded_runs() {
    for argv in [
        vec!["input"],
        vec!["input", "--origin", "https://example.test/other"],
        vec!["input", "--origin", "https://example.test/?q=1"],
        vec![
            "input",
            "--origin",
            "https://example.test",
            "--iterations",
            "101",
        ],
        vec![
            "input",
            "--origin",
            "https://example.test",
            "--origin",
            "https://example.test",
        ],
    ] {
        let args = argv.into_iter().map(String::from).collect::<Vec<_>>();
        let msg = crate::execute(&args).unwrap_err();
        assert_ne!(msg, "Cannot open input file");
    }
}

#[test]
fn path_segments_and_disabled_parameters_remain_separate() {
    let mut cfg = config();
    cfg.scopes["iterationData"] = json!({"value":"a/b c"});
    let item = json!({"request":{"method":"GET","url":{"raw":"http://127.0.0.1:99/a%20b/:v?off=1","variable":[{"key":"v","value":"{{value}}"}],"query":[{"key":"off","disabled":true}]}}});
    let sent = request::compile(&request::template(&item).unwrap(), &item, &cfg).unwrap();
    assert_eq!(sent["url"], "http://127.0.0.1:99/a%20b/a%2Fb%20c");
    assert_eq!(sent["options"]["followRedirects"], false);
    assert_eq!(sent["options"]["useCookies"], false);
}

#[test]
fn disabled_scripts_stay_inert_and_skip_prevents_network() {
    let mut cfg = config();
    cfg.iterations = 2;
    cfg.scripts = true;
    let mut doc = collection(json!("http://127.0.0.1:99/"));
    doc["event"] = json!([
        {"listen":"prerequest","disabled":true,"script":{"exec":"throw 'private'"}},
        {"listen":"prerequest","script":{"exec":"pm.test('private',()=>pm.expect(pm.info.iteration).to.equal(0)); pm.execution.skipRequest();"}}
    ]);
    let result = run(&doc, &mut cfg).unwrap();
    assert_eq!(result["executions"], 2);
    assert_eq!(result["skipped"], 2);
    assert_eq!(result["failed"], 1);
    assert!(!result.to_string().contains("private"));
}

#[test]
fn csv_preserves_strings_quoted_commas_and_line_breaks_and_bounds_rows() {
    let rows = crate::csv_data(b"id,note\r\n001,\"a,b\"\r\n002,\"two\nlines\"\r\n").unwrap();
    assert_eq!(
        rows,
        vec![
            json!({"id":"001","note":"a,b"}),
            json!({"id":"002","note":"two\nlines"})
        ]
    );
    for invalid in ["id,id\n1,2", "id, \n1,2", "a,b\n1", "a,b\n", ""] {
        assert!(crate::csv_data(invalid.as_bytes()).is_err());
    }
    assert!(crate::csv_data(format!("id\n{}", "x\n".repeat(101)).as_bytes()).is_err());
}

#[test]
fn folder_selection_limits_dispatch_and_inherits_each_ancestor() {
    let doc = json!({"info":{"name":"private-title"},
    "auth":{"type":"bearer","bearer":[{"key":"token","value":"demo"}]},
    "item":[{"name":"skip","request":"https://other.invalid"},
        {"name":"demo","item":[{"name":"demo","id":"selected","item":[
            {"name":"a","request":"http://127.0.0.1:99/"},
            {"name":"b","request":{"url":"http://127.0.0.1:99/","auth":{"type":"noauth"}}}
        ]}]}]});
    let path = folder_path(&doc, "selected").unwrap();
    assert_eq!(path, [1, 0]);
    assert!(folder_path(&doc, "demo").is_err());
    assert!(folder_path(&doc, "missing").is_err());
    let mut steps = Vec::new();
    collect(&doc, &mut Vec::new(), &mut steps, &config(), &path).unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].owners.len(), 4);
    assert_eq!(steps[0].auth.unwrap()["type"], "bearer");
    assert!(steps[1].auth.is_none());
}

#[test]
fn jumps_cannot_escape_the_selected_folder() {
    let mut cfg = config();
    cfg.folder = Some("folder".to_owned());
    cfg.scripts = true;
    let mut doc = collection(json!("http://127.0.0.1:99/"));
    doc["item"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"outside","request":"https://other.invalid/"}));
    doc["event"] = json!([{"listen":"prerequest","script":{"exec":"pm.execution.setNextRequest('outside'); pm.execution.skipRequest();"}}]);
    let report = run(&doc, &mut cfg).unwrap();
    assert_eq!(report["executions"], 1);
    assert_eq!(report["results"][0]["error"], "Unknown next request");
}
