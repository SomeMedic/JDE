use super::*;

fn edit(state: &mut Value, op: &str, args: Value) {
    *state = apply(state, op, &args).unwrap();
}

fn task(state: &Value, key: u64) -> &Value {
    array(&state["tasks"])
        .unwrap()
        .iter()
        .find(|t| t["id"] == key)
        .unwrap()
}

fn project() -> Value {
    let mut state = initial("Atlas");
    for title in ["First", "Second", "Third"] {
        edit(&mut state, "create", json!({"title":title}));
    }
    state
}

#[test]
fn module_references_are_optional_bounded_and_unique_on_import_and_edit() {
    let mut state = project();
    assert!(task(&state, 1).get("resources").is_none());
    let request = json!({"source":"voyager","type":"request","id":"r1","label":"Get catalog"});
    let page = json!({"source":"horizon","type":"page","id":"r1","label":"Catalog"});
    edit(
        &mut state,
        "update",
        json!({"id":1,"resources":[request,page]}),
    );
    edit(&mut state, "update", json!({"id":1,"title":"Review"}));
    assert_eq!(task(&state, 1)["resources"], json!([request, page]));
    let original = state.clone();
    for (field, value) in [
        ("source", json!("third.party")),
        ("source", json!("mission")),
        ("source", json!("apollo")),
        ("type", json!("query")),
        ("type", json!("../path")),
        ("type", json!("a".repeat(33))),
        ("id", json!("a".repeat(2049))),
        ("id", json!("test\nsecret")),
        ("label", json!("Я".repeat(129))),
        ("label", json!(" ")),
        ("credentials", json!("disallowed")),
    ] {
        let mut bad = request.clone();
        bad[field] = value;
        assert!(apply(&state, "update", &json!({"id":1,"resources":[bad]})).is_err());
        let mut imported = state.clone();
        imported["tasks"][0]["resources"] = json!([bad]);
        assert!(validate(&imported).is_err());
    }
    for (source, kind, key) in [
        ("cassini", "document", "0:docs/report.pdf"),
        ("cassini", "document", "1:../report.pdf"),
        ("cassini", "document", "4@0000000000000000:../report.pdf"),
        ("cassini", "document", "5@123:docs/report.pdf"),
        ("cassini", "document", "5@0123456789ABCDEF:docs/report.pdf"),
        ("cassini", "document", "01@0123456789abcdef:docs/report.pdf"),
        ("cassini", "document", "4294967296:docs/report.pdf"),
        ("apollo", "branch", "invalid..branch"),
        ("apollo", "commit", "not-a-commit"),
    ] {
        let bad = json!({"source":source,"type":kind,"id":key,"label":"Test"});
        assert_eq!(
            apply(&state, "update", &json!({"id":1,"resources":[bad]})).unwrap_err(),
            "invalid_reference"
        );
    }
    let mut renamed = request.clone();
    renamed["label"] = json!("Renamed");
    let duplicates = json!({"id":1,"resources":[request,renamed]});
    assert_eq!(
        apply(&state, "update", &duplicates).unwrap_err(),
        "duplicate"
    );
    let too_many = json!({"id":1,"resources":vec![request.clone(); 65]});
    assert_eq!(
        apply(&state, "update", &too_many).unwrap_err(),
        "limit_exceeded"
    );
    assert_eq!(state, original);
    for key in ["1:report.pdf", "5@0123456789abcdef:docs/report.pdf"] {
        let link = json!({"source":"cassini","type":"document","id":key,"label":"Report"});
        edit(&mut state, "update", json!({"id":1,"resources":[link]}));
        assert_eq!(task(&state, 1)["resources"], json!([link]));
    }
    edit(
        &mut state,
        "create",
        json!({"title":"Check API","resources":[request]}),
    );
    assert_eq!(task(&state, 4)["resources"], json!([request]));
    edit(&mut state, "update", json!({"id":1,"resources":[]}));
    assert_eq!(task(&state, 1)["resources"], json!([]));
}

fn sprint(name: &str) -> Value {
    json!({"name":name, "start":"2028-02-29", "end":"2028-03-12", "goal":"Отправлять повторно"})
}

#[test]
fn history_allows_legacy_items_and_checks_optional_archive_flags() {
    let mut state = project();
    let event = state["activity"][0].as_object_mut().unwrap();
    event.remove("archived");
    event.remove("previousArchived");
    validate(&state).unwrap();
    state["activity"][0]["archived"] = json!("yes");
    assert_eq!(validate(&state).unwrap_err(), "invalid_state");
}

#[test]
fn first_run_uses_the_workspace_without_example_tasks() {
    let mut state = initial("  Atlas API  ");
    assert_eq!(state["prefix"], "ATL");
    assert_eq!(state["name"], "Atlas API");
    assert_eq!(state["tasks"], json!([]));
    assert_eq!(initial("Работа")["prefix"], "JDE");
    validate(&initial(&"🚀".repeat(256))).unwrap();
    validate(&initial("")).unwrap();
    edit(
        &mut state,
        "settings",
        json!({"name":"Первая миссия","prefix":"jm1"}),
    );
    assert_eq!(state["prefix"], "JM1");
    for prefix in ["", "bad prefix", "123", "AB/CD", "JDE!!!!!!!!!!!!!!!!"] {
        assert!(apply(&state, "settings", &json!({"prefix":prefix})).is_err());
    }
}

#[test]
fn task_lifecycle_keeps_links_and_a_stable_completion_date() {
    let mut s = initial("Atlas");
    edit(&mut s, "label", json!({"name":"Сеть","color":"#67bF1A"}));
    edit(
        &mut s,
        "create",
        json!({
            "title":"  Повторить запрос  ","description":"Описание\nДетали",
            "status":"doing","priority":3,"estimate":5,"labels":[1],"favorite":true,
            "due":"2028-02-29","files":["src/network/sync.rs","docs/My Guide.md"],
            "steps":[{"text":"Повторить","done":true}],"branch":"fix/atl-1","commits":["123abcd"]
        }),
    );
    assert_eq!(task(&s, 1)["title"], "Повторить запрос");
    edit(&mut s, "move", json!({"id":1,"status":"done"}));
    let completed = task(&s, 1)["completed"].as_u64().unwrap();
    assert!(completed > 0);
    assert_eq!(s["activity"][0]["previousStatus"], "doing");
    edit(
        &mut s,
        "comment",
        json!({"id":1,"text":"Проверить\nлокально"}),
    );
    assert_eq!(task(&s, 1)["comments"][0]["id"], 1);
    edit(&mut s, "removeComment", json!({"id":1,"comment":1}));
    assert_eq!(task(&s, 1)["comments"], json!([]));
    assert_eq!(task(&s, 1)["completed"], completed);
    edit(&mut s, "update", json!({"id":1,"status":"todo"}));
    assert_eq!(task(&s, 1)["completed"], 0);
    assert_eq!(task(&s, 1)["branch"], "fix/atl-1");
    edit(&mut s, "deleteLabel", json!({"id":1}));
    assert_eq!(task(&s, 1)["labels"], json!([]));
}

#[test]
fn reorder_is_by_id_and_rejects_wrong_column_without_side_effects() {
    let mut s = project();
    edit(&mut s, "move", json!({"id":1,"before":3,"status":"todo"}));
    assert_eq!(s["tasks"][0]["id"], 1);
    edit(&mut s, "move", json!({"id":1,"before":0,"status":"doing"}));
    assert_eq!(s["tasks"][2]["id"], 1);
    let saved = s.clone();
    assert!(apply(&s, "move", &json!({"id":2,"before":1,"status":"todo"})).is_err());
    assert!(apply(&s, "move", &json!({"id":3,"before":3,"status":"todo"})).is_err());
    assert_eq!(saved, s);
}

#[test]
fn batch_edits_are_atomic_and_do_not_override_unrelated_fields() {
    let mut s = project();
    assert!(
        apply(
            &s,
            "bulk",
            &json!({"ids":[1,2,99],"patch":{"status":"done"}})
        )
        .is_err()
    );
    assert!(apply(&s, "bulk", &json!({"ids":[1,1],"patch":{"status":"done"}})).is_err());
    assert!(apply(&s, "bulk", &json!({"ids":[1,2],"patch":{"created":0}})).is_err());
    assert_eq!(task(&s, 1)["completed"], 0);
    edit(
        &mut s,
        "bulk",
        json!({"ids":[1,2],"patch":{"status":"done","estimate":13}}),
    );
    assert_eq!(task(&s, 1)["estimate"], 13);
    assert_eq!(task(&s, 2)["status"], "done");
    assert_eq!(task(&s, 3)["status"], "todo");
    assert_eq!(task(&s, 1)["title"], "First");
}

#[test]
fn closing_a_sprint_carries_only_open_work_and_preserves_history() {
    let mut s = project();
    edit(&mut s, "sprint", sprint("First"));
    edit(&mut s, "sprint", sprint("Second"));
    assert_eq!(s["activeSprint"], 1);
    edit(&mut s, "bulk", json!({"ids":[1,2,3],"patch":{"sprint":1}}));
    edit(&mut s, "update", json!({"id":1,"status":"done"}));
    edit(&mut s, "update", json!({"id":3,"status":"canceled"}));
    assert!(apply(&s, "close", &json!({"id":1,"carryTo":1})).is_err());
    edit(&mut s, "close", json!({"id":1,"carryTo":2}));
    assert_eq!(s["activeSprint"], 2);
    assert_eq!(task(&s, 1)["sprint"], 1);
    assert_eq!(task(&s, 2)["sprint"], 2);
    assert_eq!(task(&s, 3)["sprint"], 1);
    assert_eq!(s["activity"][1]["task"], 2);
    assert_eq!(s["activity"][1]["previousSprint"], 1);
    assert_eq!(s["activity"][1]["sprint"], 2);
    for (op, args) in [
        ("activate", json!({"id":1})),
        ("create", json!({"title":"Later","sprint":1})),
        ("sprint", json!({"id":1,"goal":"New"})),
    ] {
        assert_eq!(apply(&s, op, &args).unwrap_err(), "sprint_closed");
    }
    edit(&mut s, "move", json!({"id":1,"status":"doing"}));
    assert_eq!(task(&s, 1)["sprint"], 0);
    edit(&mut s, "close", json!({"id":2}));
    assert_eq!(task(&s, 2)["sprint"], 0);
    assert_eq!(s["activeSprint"], 0);
}

#[test]
fn malformed_calendar_days_and_duplicated_names_are_rejected() {
    let mut s = project();
    for day in [
        "2029-02-29",
        "1900-02-29",
        "2026-04-31",
        "2026-1-01",
        "0000-00-00",
        "2026-00-00",
        "2026-00-01",
        "2026-10-00",
        "中2025-02",
    ] {
        assert!(
            apply(&s, "update", &json!({"id":1,"due":day})).is_err(),
            "{day}"
        );
    }
    edit(&mut s, "update", json!({"id":1,"due":"2000-02-29"}));
    let mut backwards = sprint("Expired");
    backwards["start"] = json!("2029-01-01");
    assert!(apply(&s, "sprint", &backwards).is_err());
    edit(&mut s, "sprint", sprint("Test"));
    assert_eq!(
        apply(&s, "sprint", &sprint("test")).unwrap_err(),
        "duplicate"
    );
    edit(&mut s, "label", json!({"name":"Сеть","color":"#abcdef"}));
    assert!(apply(&s, "label", &json!({"name":"СЕТЬ","color":"#fff123"})).is_err());
}

#[test]
fn reciprocal_links_and_blockers_are_cleaned_on_permanent_delete() {
    let mut s = project();
    edit(
        &mut s,
        "update",
        json!({"id":1,"related":[2],"blockedBy":[3]}),
    );
    assert_eq!(task(&s, 2)["related"], json!([1]));
    edit(&mut s, "update", json!({"id":3,"blockedBy":[2]}));
    assert_eq!(
        apply(&s, "update", &json!({"id":2,"blockedBy":[1]})).unwrap_err(),
        "dependency_cycle"
    );
    assert_eq!(
        apply(&s, "delete", &json!({"id":2})).unwrap_err(),
        "not_archived"
    );
    edit(&mut s, "archive", json!({"id":2,"archived":true}));
    edit(&mut s, "delete", json!({"id":2}));
    assert_eq!(task(&s, 1)["related"], json!([]));
    assert_eq!(task(&s, 3)["blockedBy"], json!([]));
    edit(&mut s, "create", json!({"title":"New","related":[1]}));
    assert_eq!(task(&s, 1)["related"], json!([4]));
    edit(&mut s, "update", json!({"id":1,"related":[]}));
    assert_eq!(task(&s, 4)["related"], json!([]));
}

#[test]
fn untrusted_references_are_never_interpreted_as_paths_or_commands() {
    let s = project();
    for file in [
        "..",
        "/etc/passwd",
        "dir/../secret",
        "./file",
        "dir//file",
        ".git/config",
        "a/.GIT/HEAD",
        "C:\\temp",
        "a\0b",
        "http://server",
    ] {
        assert!(
            apply(&s, "create", &json!({"title":"Task","files":[file]})).is_err(),
            "{file}"
        );
    }
    for git in [
        "-f",
        "-",
        "@",
        "HEAD",
        "a..b",
        "a//b",
        "HEAD~2",
        "a@{1}",
        "topic/.test",
        "test.lock",
        "x y",
    ] {
        assert!(
            apply(&s, "create", &json!({"title":"Task","branch":git})).is_err(),
            "{git}"
        );
    }
    for args in [
        json!({"id":1,"commits":["--all"]}),
        json!({"id":1,"commits":["badcafe","BADCAFE"]}),
        json!({"id":1,"related":[1]}),
        json!({"id":1,"labels":[100]}),
        json!({"id":1,"sprint":-1}),
        json!({"id":1,"blockedBy":[4]}),
        json!({"id":1,"attempt":0}),
        json!({"id":1,"status":"other"}),
        json!({"id":1,"priority":5}),
        json!({"id":1,"title":" "}),
        json!({"id":1,"description":"x".repeat(65537)}),
        json!({"id":1,"completed":10}),
        json!({"id":1,"steps":[{"text":"x","done":"yes"}]}),
    ] {
        assert!(apply(&s, "update", &args).is_err());
    }
}

#[test]
fn damaged_snapshots_fail_closed_and_history_is_bounded() {
    let original = project();
    for invalid in [
        Value::Null,
        json!([]),
        json!({"schema":1}),
        json!({"schema":1,"tasks":[]}),
    ] {
        assert!(validate(&invalid).is_err());
        assert!(apply(&invalid, "create", &json!({"title":"New"})).is_err());
    }
    for (field, bad) in [
        ("id", json!(2)),
        ("estimate", json!(-1)),
        ("steps", json!(false)),
        ("priority", json!("high")),
        ("branch", json!("../bad")),
        ("due", json!("2020-13-01")),
        ("comments", json!([{"id":1,"created":1,"text":""}])),
        ("labels", json!([3])),
        ("blockedBy", json!([3])),
        ("related", json!([1])),
        ("completed", json!(1)),
    ] {
        let mut broken = original.clone();
        broken["tasks"][0][field] = bad;
        assert!(validate(&broken).is_err(), "{field}");
    }
    let mut full = original;
    full["activity"] = json!(vec![full["activity"][0].clone(); HISTORY_LIMIT]);
    edit(&mut full, "move", json!({"id":2,"status":"doing"}));
    assert_eq!(array(&full["activity"]).unwrap().len(), HISTORY_LIMIT);
    assert_eq!(full["activity"][0]["task"], 2);
}

fn saved_view() -> Value {
    json!({"name":"Важное", "scope":"s0", "mode":"board", "filters":{
        "query":"API", "status":"doing", "priority":"4","label":"","blocked":false,"sort":"due"
    }})
}

fn issue_template() -> Value {
    json!({"name":"Bug", "fields":{
        "title":"", "description":"Steps to reproduce\n", "priority":3, "estimate":5,
        "labels":[], "steps":[{"text":"Verify","done":false}]
    }})
}

#[test]
fn older_projects_accept_saved_views_and_templates_without_migrating_tasks() {
    let mut s = project();
    let tasks = s["tasks"].clone();
    for collection in ["views", "templates"] {
        assert_eq!(s[collection], json!([]));
        s.as_object_mut().unwrap().remove(collection);
        validate(&s).unwrap();
    }
    edit(&mut s, "view", saved_view());
    assert_eq!(s["templates"], json!([]));
    edit(&mut s, "template", issue_template());
    edit(
        &mut s,
        "view",
        json!({"id":1, "mode":"list", "scope":"blocked"}),
    );
    edit(&mut s, "template", json!({"id":1,"name":"  Regression  "}));
    assert_eq!(s["views"][0]["filters"], saved_view()["filters"]);
    assert_eq!(s["views"][0]["mode"], "list");
    assert_eq!(s["templates"][0]["name"], "Regression");
    assert_eq!(s["templates"][0]["fields"], issue_template()["fields"]);
    assert_eq!(s["tasks"], tasks);
    assert_eq!(s["activity"][0]["task"], 0);
    assert_eq!(s["activity"][0]["kind"], "template");
    assert_eq!(s["activity"][1]["kind"], "view");
    let mut broken = s.clone();
    broken["activity"][0]["task"] = json!(1);
    assert!(validate(&broken).is_err());
    for (op, collection) in [("deleteView", "views"), ("deleteTemplate", "templates")] {
        assert!(apply(&s, op, &json!({})).is_err());
        edit(&mut s, op, json!({"id":1}));
        assert_eq!(s[collection], json!([]));
        assert_eq!(s["activity"][0]["kind"], op);
        assert!(apply(&s, op, &json!({"id":1})).is_err());
    }
}

#[test]
fn deleting_a_label_repairs_affected_views_and_templates_in_the_same_edit() {
    let mut s = project();
    edit(&mut s, "sprint", sprint("One"));
    for name in ["UI", "Bug"] {
        edit(&mut s, "label", json!({"name":name, "color":"#528cbe"}));
    }
    let mut view = saved_view();
    view["scope"] = json!("l1");
    view["filters"]["label"] = json!("2");
    edit(&mut s, "view", view.clone());
    view["name"] = json!("Current");
    view["scope"] = json!("s1");
    view["filters"]["label"] = json!("1");
    edit(&mut s, "view", view);
    let mut template = issue_template();
    template["fields"]["labels"] = json!([1, 2]);
    template["fields"]["title"] = json!("Regression");
    edit(&mut s, "template", template);
    let fields = s["templates"][0]["fields"].clone();
    edit(&mut s, "create", fields);
    edit(&mut s, "deleteLabel", json!({"id":1}));
    assert_eq!(s["views"][0]["scope"], "all");
    assert_eq!(s["views"][0]["filters"]["label"], "2");
    assert_eq!(s["views"][1]["scope"], "s1");
    assert_eq!(s["views"][1]["filters"]["label"], "");
    assert_eq!(s["templates"][0]["fields"]["labels"], json!([2]));
    assert_eq!(task(&s, 4)["labels"], json!([2]));
}

#[test]
fn saved_items_reject_unknown_references_unsafe_metadata_and_invalid_filters() {
    let mut s = initial("Atlas");
    edit(&mut s, "view", saved_view());
    edit(&mut s, "template", issue_template());
    for (op, args) in [("view", saved_view()), ("template", issue_template())] {
        assert_eq!(apply(&s, op, &args).unwrap_err(), "duplicate");
    }
    for scope in ["l0", "l1", "s1", "s00", "s+1", "custom", ""] {
        assert!(apply(&s, "view", &json!({"id":1,"scope":scope})).is_err());
    }
    for (key, value) in [
        ("query", json!("x".repeat(1025))),
        ("label", json!("1")),
        ("priority", json!(4)),
        ("status", json!("archive")),
        ("sort", json!("none")),
        ("blocked", json!("no")),
    ] {
        let mut snapshot = s.clone();
        snapshot["views"][0]["filters"][key] = value;
        assert!(validate(&snapshot).is_err(), "{key}");
    }
    for (key, value) in [
        ("title", json!("a\nb")),
        ("labels", json!([1])),
        ("estimate", json!(101)),
        ("steps", json!([{"text":"Start","done":true}])),
        ("archived", json!(true)),
    ] {
        let mut snapshot = s.clone();
        snapshot["templates"][0]["fields"][key] = value;
        assert!(validate(&snapshot).is_err(), "{key}");
    }
    for collection in ["views", "templates"] {
        let mut snapshot = s.clone();
        snapshot[collection] = Value::Null;
        assert!(validate(&snapshot).is_err());
        snapshot[collection] = json!(vec![Value::Null; 129]);
        assert_eq!(validate(&snapshot).unwrap_err(), "limit_exceeded");
    }
}
