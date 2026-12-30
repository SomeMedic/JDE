//! Offline task state for one project. Task order is board order across all
//! views. A command produces a fully checked replacement so a failed write or
//! a stale revision never leaves a half-applied change in the live session.

use jde_module_sdk::{Value, json};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod tests;
mod validation;

pub use validation::validate;
use validation::{array, id, ids, only, string};

const HISTORY_LIMIT: usize = 512;
const PROJECT_ACTIONS: &[&str] = &[
    "sprint",
    "activate",
    "close",
    "settings",
    "label",
    "deleteLabel",
    "view",
    "deleteView",
    "template",
    "deleteTemplate",
];
const TASK_FIELDS: &[&str] = &[
    "title",
    "description",
    "status",
    "priority",
    "due",
    "sprint",
    "labels",
    "favorite",
    "steps",
    "files",
    "branch",
    "commits",
    "resources",
    "blockedBy",
    "related",
    "estimate",
];
const TASK_METADATA: &[&str] = &[
    "id",
    "archived",
    "created",
    "updated",
    "completed",
    "comments",
];

pub fn initial(name: &str) -> Value {
    let name = name.trim();
    let name = if name.is_empty() || name.chars().any(char::is_control) {
        "Mission"
    } else {
        name[..name.floor_char_boundary(128)].trim_end()
    };
    let prefix: String = name
        .chars()
        .filter(char::is_ascii_alphabetic)
        .take(3)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    json!({
        "schema":1, "name":name, "prefix":if prefix.is_empty() {"JDE"} else {&prefix},
        "nextId":1, "activeSprint":0, "labels":[], "sprints":[], "tasks":[], "activity":[],
        "views":[], "templates":[]
    })
}

fn terminal(task: &Value) -> bool {
    matches!(task["status"].as_str(), Some("done" | "canceled"))
}

fn rows(value: &mut Value) -> Result<&mut Vec<Value>, String> {
    value.as_array_mut().ok_or_else(|| "invalid_state".into())
}

fn position(list: &[Value], key: u64) -> Result<usize, String> {
    list.iter()
        .position(|row| row["id"] == key)
        .ok_or_else(|| "not_found".into())
}

fn next_key(list: &[Value]) -> u64 {
    list.iter()
        .filter_map(|v| v["id"].as_u64())
        .max()
        .unwrap_or(0)
        + 1
}

fn patch(row: &mut Value, args: &Value, fields: &[&str]) {
    for &key in fields {
        if let Some(value) = args.get(key) {
            row[key] = match (key, value.as_str()) {
                ("name" | "title" | "prefix", Some(s)) => json!(s.trim()),
                _ => value.clone(),
            };
        }
    }
}

/// Related links are bidirectional. Blocking links have one owner, the task
/// waiting on another task, and never need a second stored copy.
fn sync_related(tasks: &mut [Value], task: u64, links: &Value) -> Result<(), String> {
    let requested = ids(links, 128)?;
    for other in tasks {
        if other["id"] == task {
            continue;
        }
        let paired = requested.contains(&id(&other["id"])?);
        let values = rows(&mut other["related"])?;
        if !paired {
            values.retain(|v| v.as_u64() != Some(task));
        } else if !values.iter().any(|v| v.as_u64() == Some(task)) {
            values.push(json!(task));
        }
    }
    Ok(())
}

fn create(state: &mut Value, args: &Value, at: u64) -> Result<(), String> {
    only(args, TASK_FIELDS, &[])?;
    let key = id(&state["nextId"])?;
    let mut task = json!({
        "id":key, "title":"", "description":"", "status":"todo", "priority":0,
        "due":"", "sprint":0, "labels":[], "favorite":false, "steps":[], "files":[],
        "branch":"", "commits":[], "blockedBy":[], "related":[], "estimate":0,
        "archived":false, "created":at, "updated":at, "completed":0, "comments":[]
    });
    patch(&mut task, args, TASK_FIELDS);
    let tasks = rows(&mut state["tasks"])?;
    sync_related(tasks, key, &task["related"])?;
    tasks.insert(0, task);
    state["nextId"] = json!(key + 1);
    Ok(())
}

fn move_task(tasks: &mut Vec<Value>, args: &Value) -> Result<(), String> {
    only(args, &["id", "status", "before"], &[])?;
    let key = id(&args["id"])?;
    let start = position(tasks, key)?;
    let mut task = tasks.remove(start);
    if task["archived"] == true {
        return Err("invalid_request".into());
    }
    task["status"] = args["status"].clone();
    let dest = match args.get("before") {
        None => tasks.len(),
        Some(v) if v.as_u64() == Some(0) => tasks.len(),
        Some(v) => {
            let index = position(tasks, id(v)?)?;
            if tasks[index]["status"] != task["status"] || tasks[index]["archived"] == true {
                return Err("invalid_reference".into());
            }
            index
        }
    };
    tasks.insert(dest, task);
    Ok(())
}

fn bulk(tasks: &mut [Value], args: &Value) -> Result<(), String> {
    const BATCH_FIELDS: &[&str] = &[
        "sprint", "status", "priority", "labels", "favorite", "due", "archived", "estimate",
    ];
    only(args, &["ids", "patch"], &[])?;
    only(&args["patch"], BATCH_FIELDS, &[])?;
    let mut keys = ids(&args["ids"], 1000)?;
    if keys.is_empty() || args["patch"].as_object().is_none_or(|v| v.is_empty()) {
        return Err("invalid_request".into());
    }
    // Validate once before expanding a webview payload across hundreds of tasks.
    validation::properties(&args["patch"])?;
    for task in tasks {
        if keys.remove(&id(&task["id"])?) {
            patch(task, &args["patch"], BATCH_FIELDS);
        }
    }
    if keys.is_empty() {
        Ok(())
    } else {
        Err("not_found".into())
    }
}

fn change_task(tasks: &mut Vec<Value>, op: &str, args: &Value, at: u64) -> Result<(), String> {
    let key = id(&args["id"])?;
    let index = position(tasks, key)?;
    match op {
        "update" => {
            only(args, TASK_FIELDS, &["id"])?;
            patch(&mut tasks[index], args, TASK_FIELDS);
            if let Some(links) = args.get("related") {
                sync_related(tasks, key, links)?;
            }
        }
        "archive" => {
            only(args, &["id", "archived"], &[])?;
            tasks[index]["archived"] = args["archived"].clone();
        }
        "delete" => {
            only(args, &["id"], &[])?;
            if tasks[index]["archived"] != true {
                return Err("not_archived".into());
            }
            tasks.remove(index);
            for other in tasks {
                for field in ["related", "blockedBy"] {
                    rows(&mut other[field])?.retain(|v| v.as_u64() != Some(key));
                }
            }
        }
        "comment" => {
            only(args, &["id", "text"], &[])?;
            let comments = rows(&mut tasks[index]["comments"])?;
            let next = next_key(comments);
            comments.push(json!({"id":next,"text":args["text"],"created":at}));
        }
        "removeComment" => {
            only(args, &["id", "comment"], &[])?;
            let comments = rows(&mut tasks[index]["comments"])?;
            let pos = position(comments, id(&args["comment"])?)?;
            comments.remove(pos);
        }
        _ => return Err("unknown_operation".into()),
    }
    Ok(())
}

fn upsert(state: &mut Value, op: &str, args: &Value) -> Result<(), String> {
    let (collection, fields, mut item): (&str, &[&str], Value) = match op {
        "sprint" => (
            "sprints",
            &["name", "goal", "start", "end"],
            json!({"goal":"","closed":false}),
        ),
        "label" => ("labels", &["name", "color"], json!({})),
        "view" => ("views", &["name", "mode", "scope", "filters"], json!({})),
        "template" => ("templates", &["name", "fields"], json!({})),
        _ => return Err("unknown_operation".into()),
    };
    only(args, fields, &["id"])?;
    let list = rows(&mut state[collection])?;
    if let Some(key) = args.get("id") {
        let index = position(list, id(key)?)?;
        if list[index]["closed"] == true {
            return Err("sprint_closed".into());
        }
        patch(&mut list[index], args, fields);
    } else {
        let key = next_key(list);
        item["id"] = json!(key);
        patch(&mut item, args, fields);
        list.push(item);
        if op == "sprint" && state["activeSprint"] == 0 {
            state["activeSprint"] = json!(key);
        }
    }
    Ok(())
}

fn remove_label_links(state: &mut Value, key: u64) -> Result<(), String> {
    for task in rows(&mut state["tasks"])? {
        rows(&mut task["labels"])?.retain(|v| v.as_u64() != Some(key));
    }
    for template in rows(&mut state["templates"])? {
        rows(&mut template["fields"]["labels"])?.retain(|v| v.as_u64() != Some(key));
    }
    let scope = format!("l{key}");
    let filter = key.to_string();
    for view in rows(&mut state["views"])? {
        if view["scope"] == scope {
            view["scope"] = json!("all");
        }
        if view["filters"]["label"] == filter {
            view["filters"]["label"] = json!("");
        }
    }
    Ok(())
}

fn open_sprint(list: &[Value], key: u64) -> Result<usize, String> {
    let index = position(list, key)?;
    if list[index]["closed"] == true {
        return Err("sprint_closed".into());
    }
    Ok(index)
}

fn close(state: &mut Value, args: &Value) -> Result<(), String> {
    only(args, &["id", "carryTo"], &[])?;
    let key = id(&args["id"])?;
    let list = rows(&mut state["sprints"])?;
    let index = open_sprint(list, key)?;
    let dest = match args.get("carryTo") {
        None => 0,
        Some(v) if v.as_u64() == Some(0) => 0,
        Some(v) => {
            let next = id(v)?;
            if next == key {
                return Err("invalid_reference".into());
            }
            open_sprint(list, next)?;
            next
        }
    };
    list[index]["closed"] = Value::Bool(true);
    for task in rows(&mut state["tasks"])? {
        if task["sprint"] == key && !terminal(task) {
            task["sprint"] = json!(dest);
        }
    }
    if state["activeSprint"] == key {
        state["activeSprint"] = json!(dest);
    }
    Ok(())
}

fn dispatch(next: &mut Value, op: &str, args: &Value, at: u64) -> Result<(), String> {
    match op {
        "create" => create(next, args, at)?,
        "move" => move_task(rows(&mut next["tasks"])?, args)?,
        "update" | "archive" | "delete" | "comment" | "removeComment" => {
            change_task(rows(&mut next["tasks"])?, op, args, at)?;
        }
        "bulk" => bulk(rows(&mut next["tasks"])?, args)?,
        "label" | "sprint" | "view" | "template" => upsert(next, op, args)?,
        "deleteLabel" | "deleteView" | "deleteTemplate" => {
            only(args, &["id"], &[])?;
            let key = id(&args["id"])?;
            let collection = match op {
                "deleteView" => "views",
                "deleteTemplate" => "templates",
                _ => "labels",
            };
            let list = rows(&mut next[collection])?;
            list.remove(position(list, key)?);
            if op == "deleteLabel" {
                remove_label_links(next, key)?;
            }
        }
        "activate" => {
            only(args, &["id"], &[])?;
            let key = id(&args["id"])?;
            open_sprint(array(&next["sprints"])?, key)?;
            next["activeSprint"] = json!(key);
        }
        "close" => close(next, args)?,
        "settings" => {
            let fields = &["name", "prefix"];
            only(args, fields, &[])?;
            patch(next, args, fields);
            next["prefix"] = json!(string(&next["prefix"])?.to_ascii_uppercase());
        }
        _ => return Err("unknown_operation".into()),
    }
    Ok(())
}

fn event(kind: &str, at: u64, key: u64, previous: &Value, current: &Value) -> Value {
    json!({
        "kind":kind,"at":at,"task":key,
        "archived": current["archived"] == true,
        "previousArchived": previous["archived"] == true,
        "status": current["status"].as_str().unwrap_or(""),
        "sprint": current["sprint"].as_u64().unwrap_or(0),
        "previousStatus":previous["status"].as_str().unwrap_or(""),
        "previousSprint":previous["sprint"].as_u64().unwrap_or(0),
    })
}

/// Keep completion and history semantics identical for bulk, drag, and form
/// updates. Renaming a label or editing a comment must not reset a done date.
fn finalize(
    state: &Value,
    next: &mut Value,
    op: &str,
    args: &Value,
    at: u64,
) -> Result<(), String> {
    let mut previous = HashMap::new();
    for old in array(&state["tasks"])? {
        previous.insert(id(&old["id"])?, old);
    }
    let closed: HashSet<_> = array(&next["sprints"])?
        .iter()
        .filter(|s| s["closed"] == true)
        .filter_map(|s| s["id"].as_u64())
        .collect();
    let mut events = Vec::new();
    for item in rows(&mut next["tasks"])? {
        let key = id(&item["id"])?;
        let old = previous.remove(&key).unwrap_or(&Value::Null);
        if old == item && !(op == "move" && args["id"] == key) {
            continue;
        }
        if closed.contains(&item["sprint"].as_u64().unwrap_or(0)) {
            if old["sprint"] != item["sprint"] {
                return Err("sprint_closed".into());
            }
            if !terminal(item) {
                item["sprint"] = json!(0);
            }
        }
        let updated = at.max(old["updated"].as_u64().unwrap_or_default());
        item["updated"] = json!(updated);
        if item["status"] != old["status"] {
            item["completed"] = json!(if item["status"] == "done" { updated } else { 0 });
        }
        if events.len() < HISTORY_LIMIT {
            let kind = if matches!(op, "delete" | "create") && !old.is_null() {
                "update"
            } else {
                op
            };
            events.push(event(kind, at, key, old, item));
        }
    }
    for (key, old) in previous {
        events.insert(0, event(op, at, key, old, &Value::Null));
    }
    if PROJECT_ACTIONS.contains(&op) {
        events.insert(0, event(op, at, 0, &Value::Null, &Value::Null));
    }
    let history = rows(&mut next["activity"])?;
    events.append(history);
    events.truncate(HISTORY_LIMIT);
    *history = events;
    Ok(())
}

pub fn apply(state: &Value, op: &str, args: &Value) -> Result<Value, String> {
    validate(state)?;
    if !args.is_object() {
        return Err("invalid_request".into());
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .max(1);
    let mut next = state.clone();
    // Older schema 1 projects acquire these collections on their first edit.
    for collection in ["views", "templates"] {
        if next.get(collection).is_none() {
            next[collection] = json!([]);
        }
    }
    dispatch(&mut next, op, args, at)?;
    finalize(state, &mut next, op, args, at)?;
    validate(&next)?;
    Ok(next)
}
