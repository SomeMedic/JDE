use super::*;

#[test]
fn initial_state_and_unicode_roundtrip() {
    let mut value = initial();
    value["tabs"][0]["title"] = json!("Путешествие в Исландию");
    value["tabs"][0]["url"] = json!("https://xn--e1afmkfd.xn--p1ai/a?q=test#title");
    value["history"] =
        json!([{"at": 1772500123456_u64, "title":"Тест","url":"https://example.org/"}]);
    value["servers"] = json!([{"name":"Vite","url":"http://[::1]:5173/"}]);
    value["bookmarks"] = json!([{"url":"https://example.org/","title":"Bookmarks"}]);
    assert_eq!(checked(snapshot(&value)).unwrap(), value);
}

#[test]
fn bookmark_references_are_optional_unique_and_survive_url_scrubbing() {
    let mut value = initial();
    value["bookmarks"] = json!([
        {"url":"https://example.org/a?token=redacted", "title":"One", "ref":"b12-34-56-78"},
        {"url":"https://example.org/b", "title":"Two"}
    ]);
    let saved = checked(snapshot(&value)).unwrap();
    assert_eq!(saved["bookmarks"][0]["ref"], "b12-34-56-78");
    assert_eq!(saved["bookmarks"][0]["url"], "https://example.org/a");
    for bad in ["b12-34-56-78", "", "a", "bhello", "b1-2-3-4-5"] {
        value["bookmarks"][1]["ref"] = json!(bad);
        assert!(checked(value.clone()).is_err());
    }
}

#[test]
fn rejects_unknown_data_and_tabs_without_a_unique_active_id() {
    let mut v = initial();
    v["tabs"][0]["html"] = json!("unsupported");
    assert!(checked(v).is_err());
    let mut v = initial();
    v["active"] = json!("not-a-tab");
    assert!(checked(v).is_err());
    for n in [0, 2, 17] {
        let mut v = initial();
        v["tabs"] = Value::Array(vec![v["tabs"][0].clone(); n]);
        assert!(checked(v).is_err());
    }
    for zoom in [0, 24, 501] {
        let mut v = initial();
        v["settings"]["zoom"] = json!(zoom);
        assert!(checked(v).is_err());
    }
}

#[test]
fn permits_http_and_https_only_with_no_login_or_control_characters() {
    for bad in [
        "file:///tmp/a",
        "about:blank",
        "javascript:void(0)",
        "http://a:b@host/",
        "https://nested@example.com",
        "https://",
        "https://:80",
        "https://[::1]x",
        "http://local:65536",
        "http://a\\b/",
        "https://test/\npath",
        "data:,example",
    ] {
        assert!(web_url(&json!(bad), true, false).is_err(), "{bad}");
    }
    for valid in [
        "https://example.org/",
        "http://localhost:5173/",
        "http://[::1]:9000",
        "http://127.0.0.1/",
        "https://example.org/a?email=user@example.com",
    ] {
        assert!(web_url(&json!(valid), false, false).is_ok(), "{valid}");
    }
    for other in [
        "http://localhost.example.org/",
        "http://127.example.org/",
        "http://[::10]/",
        "https://example.org",
    ] {
        assert!(web_url(&json!(other), false, true).is_err(), "{other}");
    }
}

#[test]
fn disabled_history_and_session_restore_do_not_reappear_on_next_launch() {
    let mut v = initial();
    v["tabs"][0]["url"] = json!("https://example.org/page");
    v["settings"]["restore"] = json!(false);
    v["settings"]["history"] = json!(false);
    v["history"] = json!([{"title":"Old","url":"https://example.org/","at":1}]);
    let live = checked(v).unwrap();
    let saved = snapshot(&live);
    assert_eq!(saved["tabs"], initial()["tabs"]);
    assert_eq!(saved["active"], "t1");
    assert_eq!(saved["history"], json!([]));
    assert_ne!(live["tabs"], saved["tabs"]);
}

#[test]
fn sign_in_parameters_are_not_saved_with_the_session() {
    for tail in [
        "?code=once",
        "?user=test&Access_Token=foo",
        "#id_token=sensitive",
        "?%63ode=opaque",
        "?X-Amz-Signature=one",
    ] {
        let mut v = initial();
        v["tabs"][0]["url"] = json!(format!("https://example.org/oauth{tail}"));
        v["tabs"][0]["title"] = v["tabs"][0]["url"].clone();
        let out = snapshot(&v);
        assert_eq!(out["tabs"][0]["url"], "https://example.org/oauth");
        assert_eq!(out["tabs"][0]["title"], "https://example.org/oauth");
        assert_ne!(out["tabs"], v["tabs"]);
    }
}

#[test]
fn prunes_only_the_oldest_history_before_saving() {
    let mut v = initial();
    v["history"] = Value::Array((0..54).map(|i|json!({"title":"page","at":500-i,"url":format!("https://example.org/{}", "p".repeat(3000))})).collect());
    let result = checked(v).unwrap();
    assert!(result.to_string().len() <= MAX_SNAPSHOT);
    assert!(result["history"].as_array().unwrap().len() < 54);
    assert_eq!(result["history"][0]["at"], 500);
    let mut v = initial();
    v["bookmarks"] = Value::Array(vec![
        json!({"title":"page","url":format!("https://example.org/{}", "p".repeat(3000))});
        54
    ]);
    assert_eq!(checked(v).unwrap_err(), LIMIT);
}
