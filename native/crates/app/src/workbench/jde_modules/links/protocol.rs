//! A closed set of panel-to-panel messages. No arbitrary commands, credentials,
//! headers, request bodies or executable SQL cross this boundary.
use super::manager::{BURAN, CASSINI, HORIZON, MISSION, NEXUS, ORBIT, PIONEER, RELAY, STRATA};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    action: String,
    target: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Value,
}

fn exact(data: &Value, fields: &[&str]) -> bool {
    data.as_object().is_some_and(|obj| {
        obj.len() == fields.len() && fields.iter().all(|key| obj.contains_key(*key))
    })
}

fn text(v: &Value, max: usize) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
}

fn reference(module: &str, data: &Value) -> bool {
    if !exact(data, &["type", "id", "label"])
        || !text(&data["id"], 2048)
        || !text(&data["label"], 256)
    {
        return false;
    }
    let kind = data["type"].as_str().unwrap_or_default();
    let id = data["id"].as_str().unwrap_or_default();
    match (module, kind) {
        (RELAY, "branch")
        | (ORBIT, "request")
        | (PIONEER, "server")
        | (HORIZON, "page")
        | (STRATA | NEXUS, "connection")
        | (NEXUS, "query")
        | (BURAN, "container") => true,
        (RELAY, "commit") => {
            (7..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
        }
        (CASSINI, "document") => id.split_once(':').is_some_and(|(page, path)| {
            let (page, revision) = page
                .split_once('@')
                .map_or((page, None), |(p, rev)| (p, Some(rev)));
            page.bytes().all(|b| b.is_ascii_digit())
                && page.parse::<u32>().is_ok_and(|n| n > 0)
                && revision.is_none_or(|rev| {
                    rev.len() == 16
                        && rev
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
                && ::jde_modules::is_document_path(path)
        }),
        _ => false,
    }
}

fn branch(data: &Value) -> bool {
    exact(data, &["task", "branch"])
        && text(&data["branch"], 255)
        && data["task"]
            .as_str()
            .and_then(|s| s.split_once('-'))
            .is_some_and(|(prefix, n)| {
                (1..=12).contains(&prefix.len())
                    && prefix.bytes().all(|b| b.is_ascii_alphanumeric())
                    && !n.starts_with('0')
                    && n.bytes().all(|b| b.is_ascii_digit())
                    && n.parse::<u64>().is_ok_and(|k| k <= 9_007_199_254_740_991)
            })
}

fn web(v: &Value, local: bool) -> bool {
    if !text(v, 4096) {
        return false;
    }
    let raw = v.as_str().unwrap();
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !raw.contains('\\')
        && !raw.split('/').nth(2).unwrap_or_default().contains('@')
        && url.port_or_known_default().is_some_and(|p| p > 0)
        && (!local || (url.host_str() == Some("127.0.0.1") && url.path() == "/"))
}

fn session(s: &Value) -> bool {
    s.as_str()
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn seq(id: &Value) -> bool {
    id.as_u64()
        .is_some_and(|id| (1..=9_007_199_254_740_991).contains(&id))
}

fn request(data: &Value) -> bool {
    if !session(&data["session"]) || !seq(&data["id"]) {
        return false;
    }
    let full = exact(data, &["session", "id", "op", "container"]);
    match data["op"].as_str() {
        Some("list") => (full && data["container"] == "") || exact(data, &["session", "id", "op"]),
        Some("logs" | "start" | "stop" | "restart" | "pause" | "unpause") => {
            full && data["container"]
                .as_str()
                .is_some_and(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        }
        _ => false,
    }
}

fn result(data: &Value) -> bool {
    session(&data["session"])
        && seq(&data["id"])
        && data["ok"].is_boolean()
        && data.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "id" | "session" | "ok" | "containers" | "logs" | "error"
                )
            })
        })
        && data
            .get("error")
            .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 2048))
        && data
            .get("logs")
            .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 200 * 1024))
        && data.get("containers").is_none_or(|v| {
            v.as_array().is_some_and(|rows| {
                rows.len() <= 512
                    && rows.iter().all(|row| {
                        exact(row, &["id", "name", "image", "status", "state"])
                            && row["id"].as_str().is_some_and(|id| {
                                id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
                            })
                            && ["name", "image", "state", "status"]
                                .iter()
                                .all(|k| row[k].as_str().is_some_and(|s| s.len() <= 512))
                    })
            })
        })
}

impl Link {
    pub fn destination(&self, source: &str) -> Option<&'static str> {
        if self.action != "jde_link" {
            return None;
        }
        let target = super::manager::BUILTINS
            .iter()
            .find(|entry| entry.alias == self.target)?
            .id;
        let d = &self.data;
        let valid = match (source, target, self.kind.as_str()) {
            (MISSION, RELAY, "branch") | (RELAY, MISSION, "branchCreated") => branch(d),
            (BURAN, STRATA | NEXUS, "connection") => {
                exact(d, &["engine", "host", "port", "name"])
                    && d["host"] == "127.0.0.1"
                    && text(&d["name"], 256)
                    && d["port"].as_u64().is_some_and(|p| (1..=65535).contains(&p))
                    && matches!(
                        (target, d["engine"].as_str()),
                        (
                            STRATA,
                            Some("postgres" | "mysql" | "mariadb" | "sqlserver" | "oracle")
                        ) | (NEXUS, Some("redis" | "mongodb"))
                    )
            }
            (BURAN, HORIZON, "open") => exact(d, &["url"]) && web(&d["url"], true),
            (HORIZON, ORBIT, "request") => {
                exact(d, &["method", "url"])
                    && web(&d["url"], false)
                    && matches!(
                        d["method"].as_str(),
                        Some("GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS")
                    )
            }
            (PIONEER, BURAN, "docker") => {
                exact(d, &["session", "name"]) && session(&d["session"]) && text(&d["name"], 256)
            }
            (BURAN, PIONEER, "dockerRequest") => request(d),
            (PIONEER, BURAN, "dockerResult") => result(d),
            (PIONEER, BURAN, "dockerClosed") | (BURAN, PIONEER, "dockerClosed") => {
                exact(d, &["session"]) && session(&d["session"])
            }
            (_, MISSION, "attach") => reference(source, d),
            (MISSION, _, "resource") => reference(target, d),
            _ => false,
        };
        valid.then_some(target)
    }
}
