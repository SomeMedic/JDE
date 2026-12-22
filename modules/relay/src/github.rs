//! GitHub API requests keep bearer credentials in the host's origin-bound vault.
//! Plans contain only fixed endpoints and validated path components, never arbitrary URLs.

use jde_module_sdk::{Request, Value, json};

#[derive(Clone, Copy)]
pub enum Projection {
    User,
    Pulls,
    Pull,
    Checks,
    Statuses,
    Notifications,
    Repository,
    Raw,
}

pub struct Plan {
    pub request: Request,
    pub projection: Projection,
}

fn slug(raw: &str, max: usize) -> Result<&str, String> {
    if raw.is_empty()
        || raw.len() > max
        || raw == "."
        || raw == ".."
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        Err("invalid_github_repository".into())
    } else {
        Ok(raw)
    }
}

fn origin(raw: &str) -> Result<String, String> {
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    if !raw
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    {
        return Err("invalid_github_origin".into());
    }
    let authority = &raw[8..];
    if authority.is_empty()
        || authority.len() > 253
        || authority
            .bytes()
            .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'-' | b':'))
    {
        return Err("invalid_github_origin".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("invalid_github_origin")?;
            (host, if port == 443 { None } else { Some(port) })
        }
        None => (authority, None),
    };
    if host.split('.').any(|p| {
        p.is_empty()
            || p.len() > 63
            || p.starts_with('-')
            || p.ends_with('-')
            || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return Err("invalid_github_origin".into());
    }
    Ok(format!(
        "https://{}{}",
        host.to_ascii_lowercase(),
        port.map(|p| format!(":{p}")).unwrap_or_default()
    ))
}

pub fn https_origin(url: &str) -> Result<String, String> {
    if !url
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    {
        return Err("invalid_github_origin".into());
    }
    let authority = url[8..]
        .split(['/', '?', '#'])
        .next()
        .ok_or("invalid_github_origin")?;
    origin(&format!("https://{authority}"))
}

pub fn configuration(args: &Value) -> Result<Value, String> {
    if !args.is_object() {
        return Err("invalid_github_configuration".into());
    }
    let raw = if let Some(raw) = args["origin"].as_str() {
        raw.to_owned()
    } else if let Some(host) = args["hostname"].as_str() {
        if host.eq_ignore_ascii_case("github.com") {
            "https://api.github.com".to_owned()
        } else if host.starts_with("https://") {
            host.to_owned()
        } else {
            format!("https://{host}")
        }
    } else {
        "https://api.github.com".to_owned()
    };
    let origin = origin(&raw)?;
    let connection = args["connection"].as_str().unwrap_or("github");
    if !jde_module_sdk::valid_id(connection) {
        return Err("invalid_connection".into());
    }
    let mut result = json!({"origin":origin,"enterprise":origin!="https://api.github.com","connection":connection});
    let authentication = args["gitAuthentication"].as_str().unwrap_or("system");
    if !matches!(authentication, "system" | "connection") {
        return Err("invalid_github_configuration".into());
    }
    result["gitAuthentication"] = json!(authentication);
    for (field, max) in [("owner", 100), ("name", 100)] {
        if let Some(value) = args[field].as_str().filter(|s| !s.is_empty()) {
            result[field] = json!(slug(value, max)?);
        }
    }
    Ok(result)
}

pub fn merged(args: &Value, defaults: &Value) -> Result<Value, String> {
    let mut combined = defaults.as_object().cloned().unwrap_or_default();
    for key in [
        "origin",
        "hostname",
        "connection",
        "owner",
        "name",
        "gitAuthentication",
    ] {
        if let Some(value) = args.get(key) {
            combined.insert(key.into(), value.clone());
        }
    }
    // A newly selected hostname takes precedence over an earlier origin.
    if args.get("hostname").is_some() && args.get("origin").is_none() {
        combined.remove("origin");
    }
    configuration(&Value::Object(combined))
}

pub fn same_account(args: &Value, defaults: &Value) -> Result<(), String> {
    let saved = configuration(defaults)?;
    let requested = merged(args, defaults)?;
    if ["origin", "connection", "gitAuthentication"]
        .into_iter()
        .any(|key| saved[key] != requested[key])
    {
        return Err("repository_account_changed".into());
    }
    Ok(())
}

pub fn same_repository(args: &Value, defaults: &Value) -> Result<(), String> {
    let saved = configuration(defaults)?;
    let requested = merged(args, defaults)?;
    if ["owner", "name"]
        .into_iter()
        .any(|key| saved[key] != requested[key])
    {
        return Err("repository_identity_changed".into());
    }
    Ok(())
}

/// Infer repository identity only from the public host or the configured
/// Enterprise host. An unrelated remote must never inherit another repo's PRs.
pub fn from_remote(remote: &str, defaults: &Value) -> Option<Value> {
    let mut config = configuration(defaults).ok()?;
    let configured = config["origin"].as_str()?;
    let web = if configured == "https://api.github.com" {
        "https://github.com"
    } else {
        configured
    };
    let authority = web.strip_prefix("https://")?;
    let host = authority.split(':').next()?;
    let https = https_origin(remote).ok();
    let https_path = remote
        .get(8..)
        .and_then(|remainder| remainder.split_once('/'))
        .map(|(_, path)| path);
    let mut identity = if https.as_deref() == Some(web) {
        https_path
    } else {
        None
    }
    .or_else(|| remote.strip_prefix(&format!("git@{host}:")))
    .or_else(|| remote.strip_prefix(&format!("ssh://git@{host}/")));
    if identity.is_none() {
        identity = if https.as_deref() == Some("https://github.com") {
            https_path
        } else {
            None
        }
        .or_else(|| remote.strip_prefix("git@github.com:"))
        .or_else(|| remote.strip_prefix("ssh://git@github.com/"));
        if identity.is_some() {
            config["origin"] = json!("https://api.github.com");
            config["enterprise"] = json!(false);
            config["gitAuthentication"] = json!("system");
        }
    }
    let identity = identity?;
    let identity = identity.strip_suffix(".git").unwrap_or(identity);
    let (owner, name) = identity.split_once('/')?;
    slug(owner, 100).ok()?;
    slug(name, 100).ok()?;
    config["owner"] = json!(owner);
    config["name"] = json!(name);
    Some(config)
}

fn encoded(raw: &str) -> String {
    let mut result = String::new();
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            result.push(char::from(byte));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

fn plain(args: &Value, key: &str, max: usize) -> Result<String, String> {
    let text = args[key].as_str().ok_or("invalid_request")?;
    if text.is_empty() || text.len() > max || text.contains('\0') {
        return Err("invalid_request".into());
    }
    Ok(text.into())
}

fn number(args: &Value) -> Result<u64, String> {
    args["number"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= i32::MAX as u64)
        .ok_or_else(|| "invalid_pull_request".into())
}

pub fn host_action(operation: &str, args: &Value, defaults: &Value) -> Result<Value, String> {
    let mut config = merged(args, defaults)?;
    match operation {
        "github_login" => {
            config["gitAuthentication"] = json!("connection");
            Ok(
                json!({"hostAction":{"action":"connect","name":config["connection"],"origin":config["origin"]},"configuration":config}),
            )
        }
        "github_logout" => {
            Ok(json!({"hostAction":{"action":"disconnect","name":config["connection"]}}))
        }
        "open_host" => {
            let owner = slug(
                config["owner"]
                    .as_str()
                    .ok_or("github_repository_required")?,
                100,
            )?;
            let name = slug(
                config["name"]
                    .as_str()
                    .ok_or("github_repository_required")?,
                100,
            )?;
            let web = config["origin"].as_str().ok_or("invalid_github_origin")?;
            let web = if web == "https://api.github.com" {
                "https://github.com"
            } else {
                web
            };
            let suffix = match args["target"].as_str().unwrap_or("repository") {
                "repository" => String::new(),
                "pull_request" | "pr" => format!("/pull/{}", number(args)?),
                "commit" => {
                    let oid = args["commit"].as_str().ok_or("invalid_commit")?;
                    if !(7..=64).contains(&oid.len()) || !oid.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err("invalid_commit".into());
                    }
                    format!("/commit/{oid}")
                }
                _ => return Err("invalid_request".into()),
            };
            Ok(
                json!({"hostAction":{"action":"relay_open_external","url":format!("{web}/{owner}/{name}{suffix}")}}),
            )
        }
        _ => Err("unsupported_operation".into()),
    }
}

pub fn plan(operation: &str, args: &Value, defaults: &Value) -> Result<Plan, String> {
    let config = merged(args, defaults)?;
    let origin = config["origin"].as_str().ok_or("invalid_github_origin")?;
    let api = if config["enterprise"] == true {
        format!("{origin}/api/v3")
    } else {
        origin.into()
    };
    let repository = || -> Result<String, String> {
        let owner = slug(
            config["owner"]
                .as_str()
                .ok_or("github_repository_required")?,
            100,
        )?;
        let name = slug(
            config["name"]
                .as_str()
                .ok_or("github_repository_required")?,
            100,
        )?;
        Ok(format!("/repos/{owner}/{name}"))
    };
    let mut method = "GET";
    let mut body = Value::Null;
    let (endpoint, projection) = match operation {
        "github_status" => ("/user".into(), Projection::User),
        "pull_requests" => {
            let page = args["page"].as_u64().unwrap_or(1);
            if !(1..=10000).contains(&page) {
                return Err("invalid_request".into());
            }
            let state = args["state"].as_str().unwrap_or("open");
            if !matches!(state, "open" | "closed" | "all") {
                return Err("invalid_request".into());
            }
            (
                format!(
                    "{}/pulls?state={state}&sort=updated&direction=desc&per_page=5&page={page}",
                    repository()?
                ),
                Projection::Pulls,
            )
        }
        "pull_request_details" => (
            format!("{}/pulls/{}", repository()?, number(args)?),
            Projection::Pull,
        ),
        "create_pull_request" => {
            method = "POST";
            body = json!({"title":plain(args,"title",1024)?,"head":plain(args,"head",1024)?,"base":plain(args,"base",1024)?,
                "body":args["body"].as_str().unwrap_or(""),"draft":args["draft"].as_bool().unwrap_or(true)});
            if body["body"].as_str().is_some_and(|s| s.len() > 60000) {
                return Err("limit_exceeded".into());
            }
            (format!("{}/pulls", repository()?), Projection::Pull)
        }
        "checks" | "statuses" => {
            let reference = plain(args, "commit", 1024)?;
            if reference.chars().any(char::is_control) {
                return Err("invalid_commit".into());
            }
            let suffix = if operation == "checks" {
                "check-runs?per_page=100"
            } else {
                "status"
            };
            (
                format!("{}/commits/{}/{suffix}", repository()?, encoded(&reference)),
                if operation == "checks" {
                    Projection::Checks
                } else {
                    Projection::Statuses
                },
            )
        }
        "notifications" => (
            "/notifications?all=false&per_page=50".into(),
            Projection::Notifications,
        ),
        "publish_repository" => {
            if args["confirmed"] != true {
                return Err("confirmation_required".into());
            }
            method = "POST";
            let name = slug(
                args["name"].as_str().ok_or("invalid_github_repository")?,
                100,
            )?;
            let description = args["description"].as_str().unwrap_or("");
            if description.len() > 350 || description.contains('\0') {
                return Err("invalid_request".into());
            }
            body = json!({"name":name,"description":description,"private":args["private"].as_bool().unwrap_or(true),"auto_init":false});
            let endpoint =
                if let Some(org) = args["organization"].as_str().filter(|s| !s.is_empty()) {
                    format!("/orgs/{}/repos", slug(org, 100)?)
                } else {
                    "/user/repos".into()
                };
            (endpoint, Projection::Repository)
        }
        "fork_repository" => {
            if args["confirmed"] != true {
                return Err("confirmation_required".into());
            }
            method = "POST";
            body =
                json!({"default_branch_only":args["defaultBranchOnly"].as_bool().unwrap_or(false)});
            if let Some(org) = args["organization"].as_str().filter(|s| !s.is_empty()) {
                body["organization"] = json!(slug(org, 100)?);
            }
            (format!("{}/forks", repository()?), Projection::Repository)
        }
        "rerun_checks" => {
            if args["confirmed"] != true {
                return Err("confirmation_required".into());
            }
            let run = args["runId"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("invalid_request")?;
            method = "POST";
            (
                format!("{}/actions/runs/{run}/rerun", repository()?),
                Projection::Raw,
            )
        }
        _ => return Err("unsupported_operation".into()),
    };
    Ok(Plan {
        request: Request::ConnectedHttp {
            url: format!("{api}{endpoint}"),
            method: method.into(),
            body: if body.is_null() {
                String::new()
            } else {
                body.to_string()
            },
            connection: config["connection"]
                .as_str()
                .ok_or("invalid_connection")?
                .into(),
            headers: json!({"Accept":"application/vnd.github+json","X-GitHub-Api-Version":"2022-11-28","Content-Type":"application/json"}),
        },
        projection,
    })
}

fn pull(value: &Value) -> Value {
    json!({"number":value["number"],"title":value["title"],"body":value["body"],"state":value["state"],"draft":value["draft"],
        "url":value["html_url"],"author":value["user"]["login"],"updatedAt":value["updated_at"],"mergeable":value["mergeable"],
        "head":value["head"]["ref"],"headOid":value["head"]["sha"],"base":value["base"]["ref"],
        "headRepository":value["head"]["repo"]["full_name"],"headCloneUrl":value["head"]["repo"]["clone_url"],
        "checks":value["statuses_url"],"additions":value["additions"],"deletions":value["deletions"],"changedFiles":value["changed_files"]})
}

pub fn project(projection: Projection, response: Value) -> Result<Value, String> {
    let status = response["status"]
        .as_u64()
        .ok_or("invalid_github_response")?;
    if !(200..300).contains(&status) {
        return Err(match status {
            401 => "github_authentication_required",
            403 => "github_forbidden_or_rate_limited",
            404 => "github_not_found",
            409 => "github_conflict",
            422 => "github_validation_failed",
            429 => "github_rate_limited",
            500..=599 => "github_unavailable",
            _ => "github_request_failed",
        }
        .into());
    }
    let raw = response["body"].as_str().ok_or("invalid_github_response")?;
    if raw.len() > 128 * 1024 {
        return Err("limit_exceeded".into());
    }
    let value = if status == 204 {
        Value::Null
    } else {
        serde_json::from_str::<Value>(raw).map_err(|_| "invalid_github_response")?
    };
    Ok(match projection {
        Projection::User => {
            if !value["login"].is_string() {
                return Err("invalid_github_response".into());
            }
            json!({"authenticated":true,"login":value["login"],"name":value["name"],"url":value["html_url"]})
        }
        Projection::Pulls => {
            let list = value.as_array().ok_or("invalid_github_response")?;
            if list.len() > 5 {
                return Err("invalid_github_response".into());
            }
            json!({"pull_requests":list.iter().map(pull).collect::<Vec<_>>(),"hasMore":list.len()==5,"pageSize":5})
        }
        Projection::Pull => {
            if !value["number"].is_u64() {
                return Err("invalid_github_response".into());
            }
            pull(&value)
        }
        Projection::Checks => {
            let list = value["check_runs"]
                .as_array()
                .ok_or("invalid_github_response")?;
            if list.len() > 100 {
                return Err("invalid_github_response".into());
            }
            json!({"checks":list.iter().map(|run|json!({"id":run["id"],"name":run["name"],"status":run["status"],"conclusion":run["conclusion"],"url":run["details_url"],"startedAt":run["started_at"],"completedAt":run["completed_at"]})).collect::<Vec<_>>(),"total":value["total_count"]})
        }
        Projection::Repository => {
            let name = value["name"].as_str().ok_or("invalid_github_response")?;
            let full_name = value["full_name"]
                .as_str()
                .ok_or("invalid_github_response")?;
            let (owner, repository) = full_name.split_once('/').ok_or("invalid_github_response")?;
            if slug(owner, 100).is_err()
                || slug(repository, 100).is_err()
                || repository != name
                || !value["clone_url"].is_string()
                || !value["private"].is_boolean()
            {
                return Err("invalid_github_response".into());
            }
            json!({"repository":{"name":value["name"],"fullName":value["full_name"],"cloneUrl":value["clone_url"],"sshUrl":value["ssh_url"],"url":value["html_url"],"private":value["private"],"defaultBranch":value["default_branch"]},"gitConfigured":false})
        }
        Projection::Notifications => {
            let list = value.as_array().ok_or("invalid_github_response")?;
            json!({"notifications":list.iter().take(50).map(|v|json!({"id":v["id"],"reason":v["reason"],"unread":v["unread"],"repository":v["repository"]["full_name"],"title":v["subject"]["title"],"type":v["subject"]["type"],"updatedAt":v["updated_at"]})).collect::<Vec<_>>()})
        }
        Projection::Statuses => {
            let statuses = value["statuses"]
                .as_array()
                .ok_or("invalid_github_response")?;
            if statuses.len() > 100 {
                return Err("limit_exceeded".into());
            }
            json!({"state":value["state"],"statuses":statuses.iter().map(|status|json!({"id":status["id"],"state":status["state"],"context":status["context"],"description":status["description"],"url":status["target_url"],"updatedAt":status["updated_at"]})).collect::<Vec<_>>()})
        }
        Projection::Raw => json!({"accepted":true,"status":status}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Value {
        json!({"owner":"sample","name":"repository"})
    }

    #[test]
    fn public_and_enterprise_use_fixed_paths_and_origin_bound_connection() {
        let public = plan("pull_requests", &args(), &json!({})).unwrap();
        let Request::ConnectedHttp {
            url, connection, ..
        } = public.request
        else {
            panic!()
        };
        assert!(url.starts_with("https://api.github.com/repos/sample/repository/pulls?"));
        assert_eq!(connection, "github");
        assert!(url.contains("per_page=5&page=1"));
        let enterprise=plan("pull_request_details",&json!({"hostname":"git.example.test:8443","owner":"sample","name":"repository","number":7}),&json!({})).unwrap();
        let Request::ConnectedHttp { url, .. } = enterprise.request else {
            panic!()
        };
        assert_eq!(
            url,
            "https://git.example.test:8443/api/v3/repos/sample/repository/pulls/7"
        );
    }

    #[test]
    fn deny_origin_and_path_injection() {
        for raw in [
            "http://api.github.com",
            "https://user@api.github.com",
            "https://api.github.com/evil",
            "https://api.github.com?token=x",
            "https://api.github.com#x",
            "https://api.github.com\\evil",
            "https://-bad.test",
            "https://a.test:0",
        ] {
            assert!(configuration(&json!({"origin":raw})).is_err(), "{raw}");
        }
        for owner in ["..", "a/b", "a%2fb", "a?b", "a\nb", ""] {
            assert!(
                plan(
                    "pull_requests",
                    &json!({"owner":owner,"name":"repo"}),
                    &json!({})
                )
                .is_err()
            );
        }
    }

    #[test]
    fn login_never_exposes_or_persists_a_token() {
        let value = host_action(
            "github_login",
            &json!({"hostname":"github.com","token":"never-copy-me"}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(value["hostAction"]["origin"], "https://api.github.com");
        assert_eq!(value["configuration"]["gitAuthentication"], "connection");
        assert!(!value.to_string().contains("never-copy-me"));
        let config =
            configuration(&json!({"owner":"a","name":"b","token":"never-copy-me"})).unwrap();
        assert!(!config.to_string().contains("never-copy-me"));
    }

    #[test]
    fn mutations_require_validation_and_create_pr_defaults_to_draft() {
        assert_eq!(
            plan("publish_repository", &args(), &json!({}))
                .err()
                .unwrap(),
            "confirmation_required"
        );
        let plan = plan(
            "create_pull_request",
            &json!({"owner":"a","name":"b","title":"Fix","head":"feature/example","base":"main"}),
            &json!({}),
        )
        .unwrap();
        let Request::ConnectedHttp { method, body, .. } = plan.request else {
            panic!()
        };
        assert_eq!(method, "POST");
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["draft"], true);
    }

    #[test]
    fn status_errors_are_explicit_and_never_echo_response_secrets() {
        for (status, error) in [
            (401, "github_authentication_required"),
            (403, "github_forbidden_or_rate_limited"),
            (404, "github_not_found"),
            (429, "github_rate_limited"),
            (500, "github_unavailable"),
        ] {
            assert_eq!(
                project(Projection::User, json!({"status":status,"body":"secret"})).unwrap_err(),
                error
            );
        }
        assert!(project(Projection::User, json!({"status":200,"body":"not JSON"})).is_err());
        assert!(project(Projection::User, json!({"status":200,"body":"{}"})).is_err());
        assert!(project(Projection::Repository, json!({"status":201,"body":"{}"})).is_err());
    }

    #[test]
    fn pull_request_projection_preserves_fork_identity_without_raw_payload() {
        let value=project(Projection::Pull,json!({"status":200,"body":json!({"number":42,"title":"Fix","head":{"ref":"feature","repo":{"full_name":"fork/repo","clone_url":"https://github.com/fork/repo.git"}},"user":{"login":"author"},"token":"secret"}).to_string()})).unwrap();
        assert_eq!(value["number"], 42);
        assert_eq!(value["headRepository"], "fork/repo");
        assert!(value["token"].is_null());
    }

    #[test]
    fn refs_are_encoded_as_one_path_component_and_links_are_constrained() {
        let plan = plan(
            "checks",
            &json!({"owner":"a","name":"b","commit":"feature/a?x=1"}),
            &json!({}),
        )
        .unwrap();
        let Request::ConnectedHttp { url, .. } = plan.request else {
            panic!()
        };
        assert!(url.ends_with("/commits/feature%2Fa%3Fx%3D1/check-runs?per_page=100"));
        assert!(
            host_action(
                "open_host",
                &json!({"owner":"a","name":"b","target":"commit","commit":"../x"}),
                &json!({})
            )
            .is_err()
        );
        assert_eq!(
            host_action(
                "open_host",
                &json!({"owner":"a","name":"b","target":"pr","number":12}),
                &json!({})
            )
            .unwrap()["hostAction"]["url"],
            "https://github.com/a/b/pull/12"
        );
    }

    #[test]
    fn infer_repository_only_from_recognized_public_or_enterprise_remote() {
        for remote in [
            "https://github.com/sample/repo.git",
            "git@github.com:sample/repo.git",
            "ssh://git@github.com/sample/repo.git",
        ] {
            let config = from_remote(remote, &json!({"owner":"old","name":"wrong"})).unwrap();
            assert_eq!(config["owner"], "sample");
            assert_eq!(config["name"], "repo");
        }
        let config = from_remote(
            "git@git.example.test:team/work.git",
            &json!({"origin":"https://git.example.test:8443","connection":"enterprise"}),
        )
        .unwrap();
        assert_eq!(config["name"], "work");
        assert_eq!(config["connection"], "enterprise");
        for remote in [
            "https://github.com.evil.test/sample/repo.git",
            "https://other.test/team/work.git",
            "https://github.com/sample/repo.git?token=bad",
            "https://github.com/sample/nested/repo.git",
        ] {
            assert!(from_remote(remote, &json!({})).is_none());
        }
    }
}
