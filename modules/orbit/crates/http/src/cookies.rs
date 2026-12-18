//! Process-local only. reqwest calls this store for every hop of an allowed redirect.
use std::cmp::Reverse;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use cookie_store::{Cookie, CookieDomain, CookieExpiration};
use reqwest::Url;
use reqwest::cookie::CookieStore;
use reqwest::header::{HeaderName, HeaderValue};
use serde_json::{Value, json};

pub(super) static JAR: LazyLock<Arc<Jar>> = LazyLock::new(Default::default);

#[derive(Default)]
pub(super) struct Jar(Mutex<State>);

#[derive(Default)]
struct State {
    next_id: u64,
    entries: Vec<Entry>,
}

struct Entry {
    id: u64,
    cookie: Cookie<'static>,
    local_port: Option<u16>,
}

// Local development servers on different ports are often unrelated.
fn local_port(url: &Url) -> Option<u16> {
    let host = url.host_str()?;
    if host == "localhost"
        || host.ends_with(".localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    {
        url.port_or_known_default()
    } else {
        None
    }
}

fn accept(cookie: &Cookie<'_>, url: &Url) -> bool {
    if let CookieDomain::Suffix(domain) = &cookie.domain
        && (url.domain().is_none() || psl::domain(domain.as_bytes()).is_none())
    {
        return false;
    }
    let name = cookie.name().to_ascii_lowercase();
    let secure = cookie.secure() == Some(true);
    HeaderName::from_bytes(name.as_bytes()).is_ok()
        && cookie.path.len() + name.len() <= 2048
        && cookie.partitioned() != Some(true)
        && (!secure || url.scheme() == "https")
        && (secure || !cookie.same_site().is_some_and(|s| s.is_none()))
        && (!name.starts_with("__secure-") || secure)
        && (!name.starts_with("__host-")
            || (secure
                && cookie.path() == Some("/")
                && matches!(cookie.domain, CookieDomain::HostOnly(_))))
        && (!(name.starts_with("__http-") || name.starts_with("__host-http-"))
            || (secure && cookie.http_only() == Some(true)))
}

impl Jar {
    fn live(&self) -> MutexGuard<'_, State> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.entries.retain(|entry| !entry.cookie.is_expired());
        state
    }

    fn manage(&self, event: &Value) -> Value {
        let mut state = self.live();
        match event["operation"].as_str() {
            Some("delete") => state
                .entries
                .retain(|e| Some(e.id) != event["cookieId"].as_u64()),
            Some("clear") => state.entries.clear(),
            _ => {}
        }
        let items: Vec<_> = state.entries.iter().map(|e| {
            let c = &e.cookie;
            let expires = match c.expires {
                CookieExpiration::AtUtc(when) => Some(when.unix_timestamp() * 1000),
                CookieExpiration::SessionEnd => None,
            };
            json!({"cookieId":e.id, "name":c.name(), "domain":c.domain.as_cow(),
                   "hostOnly":matches!(c.domain,CookieDomain::HostOnly(_)), "localPort":e.local_port,
                   "path":c.path.as_ref(), "secure":c.secure().unwrap_or(false),
                   "httpOnly":c.http_only().unwrap_or(false), "expiresMs":expires})
        }).collect();
        json!({"kind":"cookies","items":items})
    }
}

/// The webview can list metadata and delete entries, never read their values.
pub fn manage_cookies(event: &Value) -> Value {
    JAR.manage(event)
}

impl CookieStore for Jar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let mut state = self.live();
        let port = local_port(url);
        for text in headers
            .filter_map(|h| h.to_str().ok())
            .filter(|s| s.len() <= 4096)
        {
            let Ok(cookie) = Cookie::parse(text, url) else {
                continue;
            };
            if !accept(&cookie, url) {
                continue;
            }
            if url.scheme() != "https"
                && state.entries.iter().any(|e| {
                    e.cookie.secure() == Some(true)
                        && e.cookie.name() == cookie.name()
                        && e.cookie.domain.matches(url)
                        && e.local_port == port
                })
            {
                continue;
            }
            let previous = state.entries.iter().position(|e| {
                e.cookie.name() == cookie.name()
                    && e.cookie.path.as_ref() == cookie.path.as_ref()
                    && e.cookie.domain.as_cow() == cookie.domain.as_cow()
                    && e.local_port == port
            });
            if cookie.is_expired() {
                if let Some(i) = previous {
                    state.entries.remove(i);
                }
                continue;
            }
            state.next_id += 1;
            let entry = Entry {
                id: state.next_id,
                cookie: cookie.into_owned(),
                local_port: port,
            };
            if let Some(i) = previous {
                state.entries[i] = entry;
            } else {
                if state.entries.len() >= 128 {
                    state.entries.remove(0);
                }
                state.entries.push(entry);
            }
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let state = self.live();
        let port = local_port(url);
        let mut matches: Vec<_> = state
            .entries
            .iter()
            .filter(|e| {
                e.local_port == port
                    && e.cookie.matches(url)
                    && (url.scheme() == "https" || e.cookie.secure() != Some(true))
            })
            .collect();
        matches.sort_by_key(|e| Reverse(e.cookie.path.len()));
        let mut out = String::new();
        for entry in matches {
            let c = &entry.cookie;
            if out.len() + c.name().len() + c.value().len() + 3 > 16 * 1024 {
                break;
            }
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(c.name());
            out.push('=');
            out.push_str(c.value());
        }
        if out.is_empty() {
            return None;
        }
        let mut header = HeaderValue::from_str(&out).ok()?;
        header.set_sensitive(true);
        Some(header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(jar: &Jar, url: &str, values: &[&str]) {
        let headers: Vec<_> = values
            .iter()
            .map(|text| HeaderValue::from_str(text).unwrap())
            .collect();
        jar.set_cookies(&mut headers.iter(), &Url::parse(url).unwrap());
    }

    fn send(jar: &Jar, url: &str) -> String {
        jar.cookies(&Url::parse(url).unwrap())
            .map(|h| h.to_str().unwrap().to_owned())
            .unwrap_or_default()
    }

    #[test]
    fn host_domain_path_public_suffix_prefix_and_expiry() {
        let jar = Jar::default();
        const URL: &str = "https://api.example.co.uk/private/auth";
        set(
            &jar,
            URL,
            &[
                "a=host; Path=/; HttpOnly",
                "b=domain; Domain=example.co.uk; Secure; Path=/",
                "a=path; Secure; Max-Age=120",
                "bad=third; Domain=other.co.uk",
                "bad=parent; Domain=co.uk",
                "bad=old; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
                "bad=partitioned; Secure; Partitioned",
                "__Host-bad=1; Secure",
                "__Secure-bad=1",
                "__Host-good=1; Secure; Path=/",
            ],
        );
        assert_eq!(send(&jar, URL), "a=path; a=host; b=domain; __Host-good=1");
        assert_eq!(send(&jar, "https://example.co.uk/private"), "b=domain");
        assert_eq!(
            send(&jar, "https://api.example.co.uk/privately"),
            "a=host; b=domain; __Host-good=1"
        );
        assert_eq!(send(&jar, "http://api.example.co.uk/private"), "a=host");
        set(
            &jar,
            "http://api.example.co.uk/private",
            &["b=evil; Domain=example.co.uk; Path=/", "bad=clear; Secure"],
        );
        set(&jar, URL, &["a=delete; Path=/private; Max-Age=0"]);
        assert_eq!(send(&jar, URL), "a=host; b=domain; __Host-good=1");
    }

    #[test]
    fn scoped_delete_clear_and_metadata_only() {
        let jar = Jar::default();
        const URL: &str = "http://127.0.0.1:8081/test";
        set(&jar, URL, &["a=private-token; Max-Age=60; HttpOnly", "b=2"]);
        assert!(send(&jar, "http://127.0.0.1:8082/test").is_empty());
        let reply = jar.manage(&json!({"operation":"list"}));
        assert!(!reply.to_string().contains("private-token"));
        let first = &reply["items"][0];
        assert_eq!(first["httpOnly"], true);
        assert!(first["expiresMs"].is_number());
        jar.manage(&json!({"operation":"delete","cookieId":first["cookieId"]}));
        assert_eq!(send(&jar, URL), "b=2");
        jar.manage(&json!({"operation":"clear"}));
        assert!(send(&jar, URL).is_empty());
    }
}
