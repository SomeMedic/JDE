//! Only bounded review drafts and preferences belong in profile storage.

use jde_module_sdk::{Value, json};

const MAX_BYTES: usize = 240 * 1024;

pub fn repository_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 4096
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != ".." && !part.eq_ignore_ascii_case(".git"))
}

fn text(value: &Value, max: usize) -> Value {
    value
        .as_str()
        .filter(|s| s.len() <= max && !s.contains('\0'))
        .map_or(Value::Null, |s| json!(s))
}

/// A view cannot expand its grants by persisting another repository path.
/// Each restored path still goes through the host's canonical workspace check.
pub fn workspace(input: &Value) -> Result<Value, String> {
    let source = input.as_object().ok_or("invalid_state")?;
    if source.get("version").is_some_and(|version| version != 1) {
        return Err("unsupported_state_version".into());
    }
    for (field, valid) in [
        (
            "repositories",
            source.get("repositories").is_none_or(Value::is_array),
        ),
        (
            "activeRepository",
            source.get("activeRepository").is_none_or(Value::is_string),
        ),
        ("drafts", source.get("drafts").is_none_or(Value::is_object)),
        (
            "githubRepositories",
            source
                .get("githubRepositories")
                .is_none_or(Value::is_object),
        ),
        (
            "preferences",
            source.get("preferences").is_none_or(Value::is_object),
        ),
    ] {
        if !valid {
            return Err(if field == "drafts" {
                "invalid_draft"
            } else {
                "invalid_state"
            }
            .into());
        }
    }
    let mut result = json!({"version":1,"repositories":[],"activeRepository":".","drafts":{},"preferences":{},"githubRepositories":{}});
    if let Some(paths) = source.get("repositories").and_then(Value::as_array) {
        if paths.len() > 64 {
            return Err("limit_exceeded".into());
        }
        let mut repositories = Vec::<String>::new();
        for path in paths {
            let path = path.as_str().ok_or("invalid_state")?;
            if !repository_path(path) {
                return Err("invalid_repository".into());
            }
            if !repositories.iter().any(|known| known == path) {
                repositories.push(path.to_owned());
            }
        }
        result["repositories"] = json!(repositories);
    }
    if let Some(path) = source.get("activeRepository").and_then(Value::as_str) {
        if !repository_path(path) {
            return Err("invalid_repository".into());
        }
        result["activeRepository"] = json!(path);
    }
    if let Some(drafts) = source.get("drafts").and_then(Value::as_object) {
        if drafts.len() > 64 {
            return Err("limit_exceeded".into());
        }
        for (path, draft) in drafts {
            if !repository_path(path) || !draft.is_object() {
                return Err("invalid_state".into());
            }
            for (field, limit) in [
                ("summary", 4096),
                ("description", 32768),
                ("coauthors", 8192),
            ] {
                if draft
                    .get(field)
                    .is_some_and(|value| !value.is_null() && text(value, limit).is_null())
                {
                    return Err("invalid_draft".into());
                }
            }
            result["drafts"][path] = json!({
                "summary":text(&draft["summary"],4096),
                "description":text(&draft["description"],32768),
                "coauthors":text(&draft["coauthors"],8192)
            });
        }
    }
    if let Some(preferences) = source.get("preferences").and_then(Value::as_object) {
        for (key, value) in preferences {
            match key.as_str() {
                "diffMode" if matches!(value.as_str(), Some("unified" | "split")) => {
                    result["preferences"][key] = value.clone();
                }
                "view"
                    if matches!(
                        value.as_str(),
                        Some(
                            "changes"
                                | "history"
                                | "branches"
                                | "pulls"
                                | "prs"
                                | "stashes"
                                | "tags"
                                | "remotes"
                                | "conflicts"
                        )
                    ) =>
                {
                    result["preferences"][key] = value.clone();
                }
                "terminalCollapsed" if value.is_boolean() => {
                    result["preferences"][key] = value.clone();
                }
                "theme"
                    if matches!(
                        value.as_str(),
                        Some("host" | "moon" | "eclipse" | "sea" | "frost" | "pine")
                    ) =>
                {
                    result["preferences"][key] = value.clone();
                }
                _ => {}
            }
        }
    }
    if let Some(github) = source.get("github") {
        result["github"] = crate::github::configuration(github)?;
    }
    if let Some(repositories) = source.get("githubRepositories").and_then(Value::as_object) {
        if repositories.len() > 64 {
            return Err("limit_exceeded".into());
        }
        for (path, configuration) in repositories {
            if !repository_path(path) {
                return Err("invalid_repository".into());
            }
            result["githubRepositories"][path] = crate::github::configuration(configuration)?;
        }
    }
    if serde_json::to_vec(&result)
        .map_err(|_| "invalid_state")?
        .len()
        > MAX_BYTES
    {
        return Err("limit_exceeded".into());
    }
    Ok(result)
}

pub fn empty() -> Value {
    json!({"version":1,"repositories":["."],"activeRepository":".","drafts":{},"preferences":{}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_only_review_data_and_safe_paths() {
        let data = workspace(&json!({
            "repositories":[".","examples/пример","."],"activeRepository":"examples/пример",
            "drafts":{".":{"summary":"Fix parser","description":"Why this matters","token":"secret"}},
            "preferences":{"diffMode":"split","authorization":"secret"},"token":"secret"
        })).unwrap();
        assert_eq!(data["repositories"], json!([".", "examples/пример"]));
        assert_eq!(data["drafts"]["."]["summary"], "Fix parser");
        assert!(data["token"].is_null());
        assert!(data["drafts"]["."]["token"].is_null());
        assert!(data["preferences"]["authorization"].is_null());
    }

    #[test]
    fn reject_parent_absolute_control_and_git_metadata_paths() {
        for bad in [
            "",
            "/tmp/repo",
            "../repo",
            "a/../b",
            "a/.git",
            "a/.GiT/config",
            "a\\b",
            "a\nrepo",
            "a//b",
        ] {
            assert!(!repository_path(bad), "{bad:?}");
            assert!(workspace(&json!({"repositories":[bad]})).is_err());
        }
        assert!(repository_path("."));
        assert!(repository_path("подпапка/repo"));
    }

    #[test]
    fn reject_unbounded_state_without_silently_truncating_drafts() {
        assert_eq!(
            workspace(&json!({"repositories":vec!["repo";65]})).unwrap_err(),
            "limit_exceeded"
        );
        let mut drafts = serde_json::Map::new();
        for n in 0..10 {
            drafts.insert(format!("repo{n}"), json!({"description":"x".repeat(32768)}));
        }
        assert_eq!(
            workspace(&json!({"drafts":drafts})).unwrap_err(),
            "limit_exceeded"
        );
        assert!(workspace(&Value::Null).is_err());
    }

    #[test]
    fn unsupported_versions_and_malformed_drafts_are_never_reset_silently() {
        for version in [json!(2), json!("1"), Value::Null] {
            assert_eq!(
                workspace(&json!({"version":version,"drafts":{".":{"summary":"keep"}}}))
                    .unwrap_err(),
                "unsupported_state_version"
            );
        }
        for drafts in [
            json!([]),
            json!({".":{"summary":42}}),
            json!({".":{"description":"x".repeat(32769)}}),
            json!({".":{"coauthors":"x".repeat(8193)}}),
            json!({".":{"summary":"x\0y"}}),
        ] {
            assert_eq!(
                workspace(&json!({"drafts":drafts})).unwrap_err(),
                "invalid_draft"
            );
        }
        assert_eq!(
            workspace(&json!({"drafts":{".":{"summary":"keep","description":null}}})).unwrap()["drafts"]
                ["."]["summary"],
            "keep"
        );
    }
}
