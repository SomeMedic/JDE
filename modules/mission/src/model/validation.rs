//! The persisted JSON and all webview messages are untrusted. Validate the
//! complete graph on import, and on both sides of a state transition.

use super::{HISTORY_LIMIT, PROJECT_ACTIONS, TASK_FIELDS, TASK_METADATA, terminal};
use jde_module_sdk::Value;
use std::collections::{HashMap, HashSet};

const MAX_ID: u64 = 9_007_199_254_740_991; // Number.MAX_SAFE_INTEGER in the webview.
const MAX_TIME: u64 = 253_402_300_799; // Last UTC second of year 9999.
const STATUSES: &[&str] = &["todo", "doing", "review", "done", "canceled"];

fn check(valid: bool, error: &str) -> Result<(), String> {
    if valid { Ok(()) } else { Err(error.into()) }
}

pub(super) fn array(v: &Value) -> Result<&[Value], String> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "invalid_state".into())
}

fn bounded(v: &Value, max: usize) -> Result<&[Value], String> {
    let rows = array(v)?;
    check(rows.len() <= max, "limit_exceeded")?;
    Ok(rows)
}

pub(super) fn string(v: &Value) -> Result<&str, String> {
    v.as_str().ok_or_else(|| "invalid_state".into())
}

pub(super) fn only(v: &Value, fields: &[&str], extra: &[&str]) -> Result<(), String> {
    let obj = v.as_object().ok_or("invalid_request")?;
    check(
        obj.keys()
            .all(|key| fields.contains(&key.as_str()) || extra.contains(&key.as_str())),
        "invalid_request",
    )
}

fn shape(v: &Value, fields: &[&str], extra: &[&str]) -> Result<(), String> {
    check(
        v.as_object()
            .is_some_and(|obj| obj.len() == fields.len() + extra.len())
            && only(v, fields, extra).is_ok(),
        "invalid_state",
    )
}

fn number(v: &Value, maximum: u64) -> Result<u64, String> {
    v.as_u64()
        .filter(|&n| n <= maximum)
        .ok_or_else(|| "invalid_state".into())
}

pub(super) fn id(v: &Value) -> Result<u64, String> {
    v.as_u64()
        .filter(|&n| (1..=MAX_ID).contains(&n))
        .ok_or_else(|| "invalid_reference".into())
}

pub(super) fn ids(v: &Value, limit: usize) -> Result<HashSet<u64>, String> {
    let mut set = HashSet::new();
    for key in bounded(v, limit)? {
        check(set.insert(id(key)?), "duplicate")?;
    }
    Ok(set)
}

fn row_ids(rows: &[Value]) -> Result<HashSet<u64>, String> {
    let mut set = HashSet::with_capacity(rows.len());
    for row in rows {
        check(set.insert(id(&row["id"])?), "duplicate")?;
    }
    Ok(set)
}

fn text(v: &Value, size: usize, multiline: bool) -> Result<&str, String> {
    let s = string(v)?;
    check(s.len() <= size, "limit_exceeded")?;
    check(
        s.chars()
            .all(|c| !c.is_control() || (multiline && matches!(c, '\r' | '\n' | '\t'))),
        "invalid_state",
    )?;
    Ok(s)
}

fn name(v: &Value, size: usize) -> Result<&str, String> {
    let s = text(v, size, false)?;
    check(!s.trim().is_empty(), "invalid_name")?;
    Ok(s)
}

fn date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 4 | 7) {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = s[..4].parse::<u32>().unwrap_or(0);
    let month = s[5..7].parse::<u32>().unwrap_or(0);
    let day = s[8..].parse::<u32>().unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let max = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    year > 0 && (1..=max).contains(&day)
}

fn path(s: &str) -> bool {
    s.len() <= 1024 && !s.contains(':') && relative_path(s)
}

fn relative_path(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.contains('\\')
        && !s.chars().any(char::is_control)
        && s.split('/')
            .all(|p| !matches!(p, "" | "." | "..") && !p.eq_ignore_ascii_case(".git"))
}

// Older boards stored just the page number. Cassini now also checks the
// document fingerprint before navigating to the requested page.
fn document_link(key: &str) -> bool {
    let Some((location, file)) = key.split_once(':') else {
        return false;
    };
    let page = if let Some((page, fingerprint)) = location.split_once('@') {
        if fingerprint.len() != 16
            || !fingerprint
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        {
            return false;
        }
        page
    } else {
        location
    };
    !page.starts_with('0')
        && page.bytes().all(|c| c.is_ascii_digit())
        && page.parse::<u32>().is_ok()
        && relative_path(file)
}

fn branch(s: &str) -> bool {
    s.is_empty()
        || (s.len() <= 255
            && !matches!(s, "HEAD" | "@")
            && !s.starts_with('-')
            && !s.ends_with('.')
            && !s.contains("..")
            && !s.contains("@{")
            && !s.contains(['~', '^', ':', '?', '*', '[', '\\'])
            && !s.chars().any(|c| c.is_control() || c.is_whitespace())
            && s.split('/')
                .all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with(".lock")))
}

fn links(task: &Value) -> Result<(), String> {
    check(branch(string(&task["branch"])?), "invalid_branch")?;
    let mut paths = HashSet::new();
    for file in bounded(&task["files"], 64)? {
        let s = string(file)?;
        check(path(s), "invalid_path")?;
        check(paths.insert(s), "duplicate")?;
    }
    let mut refs = HashSet::new();
    for commit in bounded(&task["commits"], 64)? {
        let s = string(commit)?;
        check(
            (7..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid_commit",
        )?;
        check(refs.insert(s.to_ascii_lowercase()), "duplicate")?;
    }
    if let Some(resources) = task.get("resources") {
        let mut keys = HashSet::new();
        for resource in bounded(resources, 64)? {
            shape(resource, &["source", "type", "id", "label"], &[])?;
            let source = string(&resource["source"])?;
            let kind = string(&resource["type"])?;
            let key = name(&resource["id"], 2048)?;
            name(&resource["label"], 256)?;
            check(
                match (source, kind) {
                    ("voyager", "request")
                    | ("kepler" | "hubble", "connection")
                    | ("hubble", "query")
                    | ("pioneer", "server")
                    | ("buran", "container")
                    | ("horizon", "page") => true,
                    ("apollo", "branch") => branch(key),
                    ("apollo", "commit") => {
                        (7..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_hexdigit())
                    }
                    ("cassini", "document") => document_link(key),
                    _ => false,
                },
                "invalid_reference",
            )?;
            check(keys.insert((source, kind, key)), "duplicate")?;
        }
    }
    Ok(())
}

/// The fields a batch edit can supply. An imported task also passes a
/// complete shape check, so its properties cannot be silently omitted.
pub(super) fn properties(t: &Value) -> Result<HashSet<u64>, String> {
    if let Some(status) = t.get("status") {
        check(STATUSES.contains(&string(status)?), "invalid_state")?;
    }
    for (key, max) in [("priority", 4), ("estimate", 100), ("sprint", MAX_ID)] {
        if let Some(value) = t.get(key) {
            number(value, max)?;
        }
    }
    for key in ["favorite", "archived"] {
        if let Some(value) = t.get(key) {
            check(value.is_boolean(), "invalid_state")?;
        }
    }
    if let Some(value) = t.get("due") {
        let due = string(value)?;
        check(due.is_empty() || date(due), "invalid_date")?;
    }
    match t.get("labels") {
        Some(value) => ids(value, 64),
        None => Ok(HashSet::new()),
    }
}

fn steps(items: &Value, template: bool) -> Result<(), String> {
    for step in bounded(items, 256)? {
        shape(step, &["text", "done"], &[])?;
        name(&step["text"], 1024)?;
        check(
            step["done"].is_boolean() && (!template || step["done"] == false),
            "invalid_state",
        )?;
    }
    Ok(())
}

fn validate_task(
    t: &Value,
    labels: &HashSet<u64>,
    sprints: &HashSet<u64>,
    closed: &HashSet<u64>,
) -> Result<(), String> {
    // Schema 1 boards written before module links have no resources field.
    // Keep every other field required, including on imported backups.
    check(
        only(t, TASK_FIELDS, TASK_METADATA).is_ok()
            && TASK_FIELDS
                .iter()
                .chain(TASK_METADATA)
                .all(|&key| key == "resources" || t.get(key).is_some()),
        "invalid_state",
    )?;
    check(
        !text(&t["title"], 512, false)?.trim().is_empty(),
        "invalid_title",
    )?;
    text(&t["description"], 64 * 1024, true)?;
    check(properties(t)?.is_subset(labels), "invalid_reference")?;
    let sprint = number(&t["sprint"], MAX_ID)?;
    check(
        sprint == 0 || sprints.contains(&sprint),
        "invalid_reference",
    )?;
    check(!closed.contains(&sprint) || terminal(t), "sprint_closed")?;
    let created = number(&t["created"], MAX_TIME)?;
    let updated = number(&t["updated"], MAX_TIME)?;
    let done = number(&t["completed"], MAX_TIME)?;
    check(created != 0 && created <= updated, "invalid_state")?;
    check(
        if t["status"] == "done" {
            (created..=updated).contains(&done)
        } else {
            done == 0
        },
        "invalid_state",
    )?;
    steps(&t["steps"], false)?;
    let comments = bounded(&t["comments"], 256)?;
    row_ids(comments)?;
    for note in comments {
        shape(note, &["id", "text", "created"], &[])?;
        check(
            !text(&note["text"], 16 * 1024, true)?.trim().is_empty(),
            "invalid_request",
        )?;
        check(number(&note["created"], MAX_TIME)? > 0, "invalid_state")?;
    }
    links(t)
}

// Views are keyed by strings in the UI. Only canonical decimal references
// can round-trip to a numeric id without producing two filters for one label.
fn matches_id(raw: &str, keys: &HashSet<u64>) -> bool {
    !raw.starts_with('0')
        && raw.bytes().all(|b| b.is_ascii_digit())
        && raw.parse::<u64>().is_ok_and(|key| keys.contains(&key))
}

fn view(item: &Value, labels: &HashSet<u64>, sprints: &HashSet<u64>) -> Result<(), String> {
    shape(item, &["id", "name", "mode", "scope", "filters"], &[])?;
    check(
        matches!(string(&item["mode"])?, "board" | "list"),
        "invalid_state",
    )?;
    let scope = string(&item["scope"])?;
    check(
        matches!(
            scope,
            "all" | "today" | "tomorrow" | "starred" | "blocked" | "completed" | "archive" | "s0"
        ) || scope
            .strip_prefix('s')
            .is_some_and(|s| matches_id(s, sprints))
            || scope
                .strip_prefix('l')
                .is_some_and(|s| matches_id(s, labels)),
        "invalid_reference",
    )?;
    let filters = &item["filters"];
    shape(
        filters,
        &["query", "status", "priority", "label", "blocked", "sort"],
        &[],
    )?;
    text(&filters["query"], 1024, false)?;
    let label = string(&filters["label"])?;
    check(
        label.is_empty() || matches_id(label, labels),
        "invalid_reference",
    )?;
    let status = string(&filters["status"])?;
    check(
        (status.is_empty() || STATUSES.contains(&status))
            && matches!(
                string(&filters["priority"])?,
                "" | "0" | "1" | "2" | "3" | "4"
            )
            && matches!(
                string(&filters["sort"])?,
                "" | "priority" | "due" | "updated"
            )
            && filters["blocked"].is_boolean(),
        "invalid_state",
    )
}

fn template(item: &Value, labels: &HashSet<u64>) -> Result<(), String> {
    shape(item, &["id", "name", "fields"], &[])?;
    let fields = &item["fields"];
    shape(
        fields,
        &[
            "title",
            "description",
            "priority",
            "estimate",
            "steps",
            "labels",
        ],
        &[],
    )?;
    // An empty title invites the author to enter a specific one on creation.
    text(&fields["title"], 512, false)?;
    text(&fields["description"], 64 * 1024, true)?;
    check(properties(fields)?.is_subset(labels), "invalid_reference")?;
    steps(&fields["steps"], true)
}

fn saved_items(state: &Value, labels: &HashSet<u64>, sprints: &HashSet<u64>) -> Result<(), String> {
    for collection in ["views", "templates"] {
        let Some(value) = state.get(collection) else {
            continue;
        };
        let items = bounded(value, 128)?;
        row_ids(items)?;
        let mut names = HashSet::new();
        for item in items {
            check(
                names.insert(name(&item["name"], 128)?.trim().to_lowercase()),
                "duplicate",
            )?;
            if collection == "views" {
                view(item, labels, sprints)?;
            } else {
                template(item, labels)?;
            }
        }
    }
    Ok(())
}

/// Iterative topological traversal handles long imported chains without
/// risking a stack overflow. Each relationship is visited a bounded number of times.
fn validate_graph(tasks: &[Value], keys: &HashSet<u64>) -> Result<(), String> {
    let mut counts = HashMap::new();
    let mut waiting: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut ready = Vec::new();
    let mut pairs = HashSet::new();
    for task in tasks {
        let key = id(&task["id"])?;
        for other in ids(&task["related"], 128)? {
            check(other != key && keys.contains(&other), "invalid_reference")?;
            pairs.insert((key, other));
        }
        let blockers = ids(&task["blockedBy"], 128)?;
        if blockers.is_empty() {
            ready.push(key);
        } else {
            counts.insert(key, blockers.len());
            for blocker in blockers {
                check(
                    keys.contains(&blocker) && blocker != key,
                    "invalid_reference",
                )?;
                waiting.entry(blocker).or_default().push(key);
            }
        }
    }
    check(
        pairs.iter().all(|&(a, b)| pairs.contains(&(b, a))),
        "invalid_reference",
    )?;
    let mut visited = 0;
    while let Some(key) = ready.pop() {
        visited += 1;
        if let Some(dependants) = waiting.remove(&key) {
            for child in dependants {
                let remaining = counts.get_mut(&child).ok_or("invalid_reference")?;
                *remaining -= 1;
                if *remaining == 0 {
                    ready.push(child);
                }
            }
        }
    }
    check(visited == keys.len(), "dependency_cycle")
}

fn history(entries: &Value, next_key: u64, sprints: &HashSet<u64>) -> Result<(), String> {
    for event in bounded(entries, HISTORY_LIMIT)? {
        // The original archive events lack flags. All seven original values
        // are read with checked types below.
        only(
            event,
            &[
                "task",
                "kind",
                "at",
                "previousStatus",
                "previousSprint",
                "status",
                "sprint",
            ],
            &["archived", "previousArchived"],
        )
        .map_err(|_| "invalid_state")?;
        for key in ["archived", "previousArchived"] {
            check(
                event.get(key).is_none_or(Value::is_boolean),
                "invalid_state",
            )?;
        }
        let task = number(&event["task"], next_key - 1)?;
        check(number(&event["at"], MAX_TIME)? > 0, "invalid_state")?;
        let kind = string(&event["kind"])?;
        if task == 0 {
            check(
                PROJECT_ACTIONS.contains(&kind)
                    && event["previousStatus"] == ""
                    && event["status"] == ""
                    && event["previousSprint"] == 0
                    && event["sprint"] == 0,
                "invalid_state",
            )?;
            continue;
        }
        check(
            matches!(
                kind,
                "create"
                    | "update"
                    | "move"
                    | "archive"
                    | "delete"
                    | "comment"
                    | "removeComment"
                    | "close"
                    | "deleteLabel"
                    | "bulk"
            ),
            "invalid_state",
        )?;
        for key in ["previousStatus", "status"] {
            let s = string(&event[key])?;
            check(s.is_empty() || STATUSES.contains(&s), "invalid_state")?;
        }
        for key in ["previousSprint", "sprint"] {
            let sprint = number(&event[key], MAX_ID)?;
            check(
                sprint == 0 || sprints.contains(&sprint),
                "invalid_reference",
            )?;
        }
    }
    Ok(())
}

pub fn validate(state: &Value) -> Result<(), String> {
    // All original fields are required by the checks below. Only the two
    // saved collections can be absent in an earlier schema 1 snapshot.
    only(
        state,
        &[
            "schema",
            "name",
            "prefix",
            "nextId",
            "activeSprint",
            "tasks",
            "labels",
            "sprints",
            "activity",
        ],
        &["views", "templates"],
    )
    .map_err(|_| "invalid_state")?;
    check(state["schema"] == 1, "invalid_state")?;
    name(&state["name"], 128)?;
    let prefix = string(&state["prefix"])?;
    check(
        (1..=12).contains(&prefix.len())
            && prefix.as_bytes()[0].is_ascii_uppercase()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()),
        "invalid_prefix",
    )?;
    let labels = bounded(&state["labels"], 256)?;
    let label_ids = row_ids(labels)?;
    let mut names = HashSet::new();
    for label in labels {
        shape(label, &["id", "name", "color"], &[])?;
        check(
            names.insert(name(&label["name"], 96)?.trim().to_lowercase()),
            "duplicate",
        )?;
        let color = string(&label["color"])?;
        check(
            color.len() == 7
                && color.starts_with('#')
                && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
            "invalid_state",
        )?;
    }
    let sprints = bounded(&state["sprints"], 1024)?;
    let sprint_ids = row_ids(sprints)?;
    let mut closed = HashSet::new();
    names.clear();
    for sprint in sprints {
        shape(
            sprint,
            &["id", "name", "start", "end", "goal", "closed"],
            &[],
        )?;
        check(
            names.insert(name(&sprint["name"], 128)?.trim().to_lowercase()),
            "duplicate",
        )?;
        text(&sprint["goal"], 4096, true)?;
        let start = string(&sprint["start"])?;
        let end = string(&sprint["end"])?;
        check(date(start) && date(end) && start <= end, "invalid_date")?;
        if sprint["closed"].as_bool().ok_or("invalid_state")? {
            closed.insert(id(&sprint["id"])?);
        }
    }
    let active = number(&state["activeSprint"], MAX_ID)?;
    saved_items(state, &label_ids, &sprint_ids)?;
    check(
        active == 0 || (sprint_ids.contains(&active) && !closed.contains(&active)),
        "invalid_reference",
    )?;
    let next_key = id(&state["nextId"])?;
    let tasks = bounded(&state["tasks"], 10_000)?;
    let keys = row_ids(tasks)?;
    check(keys.iter().all(|&key| key < next_key), "invalid_reference")?;
    for task in tasks {
        validate_task(task, &label_ids, &sprint_ids, &closed)?;
    }
    validate_graph(tasks, &keys)?;
    history(&state["activity"], next_key, &sprint_ids)
}
