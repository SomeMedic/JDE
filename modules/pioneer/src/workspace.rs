//! Profiles contain display and routing data only. Credential lookup is bound to
//! the verified endpoint, including the host key, so editing a host can't redirect a saved key.
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use jde_module_sdk::{Context, Value, json};
use serde::{Deserialize, Serialize};

const STORE: &str = "pioneer.v1";
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pin: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub saved: bool,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub favorites: Vec<Favorite>,
    #[serde(default)]
    pub forwards: Vec<Forward>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    path: String,
    at: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    name: String,
    command: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Forward {
    id: String,
    name: String,
    local_port: u16,
    host: String,
    port: u16,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Credential {
    pub password: String,
    pub key: String,
}
fn bounded(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn identifier(s: &str) -> bool {
    bounded(s, 64)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
impl Server {
    pub fn parse(value: Value) -> Result<Self> {
        let c: Server = serde_json::from_value(value).map_err(|_| "invalid_connection")?;
        if !identifier(&c.id)
            || !bounded(&c.name, 96)
            || !bounded(&c.user, 128)
            || !bounded(&c.host, 255)
            || !c
                .host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".:_%-".contains(&b))
            || c.port == 0
            || !c.pin.strip_prefix("SHA256:").is_some_and(|s| {
                s.len() == 43 && STANDARD_NO_PAD.decode(s).is_ok_and(|v| v.len() == 32)
            })
            || (!c.group.is_empty() && !bounded(&c.group, 96))
            || !matches!(
                c.platform.as_str(),
                "" | "server" | "ubuntu" | "linux" | "docker" | "mac"
            )
            || c.projects.len() > 32
            || c.projects
                .iter()
                .any(|p| !bounded(&p.path, 1024) || !p.path.starts_with('/'))
            || c.favorites.len() > 24
            || c.favorites
                .iter()
                .any(|f| !bounded(&f.name, 100) || !bounded(&f.command, 2048))
            || c.forwards.len() > 16
            || c.forwards.iter().any(|p| {
                !identifier(&p.id) || !bounded(&p.name, 96) || !bounded(&p.host, 255) || p.port == 0
            })
        {
            return Err("invalid_connection".into());
        }
        Ok(c)
    }
    fn slot(&self) -> String {
        let key = json!([self.id, self.host, self.port, self.user, self.pin]).to_string();
        format!("ssh.{}", crate::files::digest(key.as_bytes()))
    }
}

#[derive(Default)]
pub struct Workspace {
    pub servers: Vec<Server>,
}
impl Workspace {
    pub fn load(ctx: &mut Context<'_>) -> Result<Self> {
        let raw = ctx.load(STORE)?;
        if raw.is_null() {
            return Ok(Self::default());
        }
        let servers = raw
            .as_array()
            .ok_or("invalid_profile")?
            .iter()
            .cloned()
            .map(Server::parse)
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { servers })
    }
    pub fn get(&self, id: &str) -> Result<Server> {
        self.servers
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or("unknown_server".into())
    }
    pub fn credentials(
        &self,
        ctx: &mut Context<'_>,
        s: &Server,
        args: &Value,
    ) -> Result<Credential> {
        if let Some(raw) = args.get("credentials").filter(|v| !v.is_null()) {
            return serde_json::from_value(raw.clone()).map_err(|_| "invalid_connection".into());
        }
        if !s.saved {
            return Err("credentials_required".into());
        }
        let raw = ctx.secret_get(s.slot())?.ok_or("credentials_required")?;
        serde_json::from_str(&raw).map_err(|_| "credentials_required".into())
    }
    pub fn update(
        &mut self,
        ctx: &mut Context<'_>,
        op: &str,
        args: &Value,
        connected: Option<&str>,
    ) -> Result<Value> {
        let mut servers = self.servers.clone();
        let id = args["id"].as_str().ok_or("invalid_request")?;
        let old = self.get(id).ok();
        if op == "forget" || op == "remove_server" {
            let s = old.as_ref().ok_or("unknown_server")?;
            if op == "remove_server" && connected == Some(id) {
                return Err("disconnect_first".into());
            }
            if s.saved {
                ctx.secret_delete(s.slot())?
            }
            if op == "remove_server" {
                servers.retain(|c| c.id != id)
            } else if let Some(c) = servers.iter_mut().find(|c| c.id == id) {
                c.saved = false
            }
        } else {
            let mut c = Server::parse(args["config"].clone())?;
            if c.id != id {
                return Err("invalid_request".into());
            }
            let same = old.as_ref().is_some_and(|o| o.slot() == c.slot());
            if !same && connected == Some(id) {
                return Err("disconnect_first".into());
            }
            c.saved = same && old.as_ref().is_some_and(|o| o.saved);
            let credentials = args.get("credentials").filter(|v| !v.is_null());
            if credentials.is_some() {
                c.saved = true
            }
            if let Some(row) = servers.iter_mut().find(|row| row.id == id) {
                *row = c.clone()
            } else {
                servers.push(c.clone())
            }
            if servers.len() > 128 || json!(servers).to_string().len() > 400 * 1024 {
                return Err("limit_exceeded".into());
            }
            if let Some(raw) = credentials {
                let secret: Credential =
                    serde_json::from_value(raw.clone()).map_err(|_| "invalid_request")?;
                if secret.password.is_empty() && secret.key.is_empty() {
                    return Err("credentials_required".into());
                }
                ctx.secret_store(c.slot(), json!(secret).to_string())?;
            }
            if !same && let Some(o) = old.filter(|o| o.saved) {
                ctx.secret_delete(o.slot())?
            }
        }
        ctx.store(STORE, json!(servers))?;
        self.servers = servers;
        Ok(json!(self.servers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Value {
        json!({"id":"loop","name":"Test","host":"localhost","user":"me","port":22,"pin":format!("SHA256:{}",STANDARD_NO_PAD.encode([7;32]))})
    }
    #[test]
    fn credentials_outside_json() {
        let mut s = demo();
        s["password"] = json!("forbidden");
        assert!(Server::parse(s).is_err());
        let mut s = demo();
        s["pin"] = json!("");
        assert!(Server::parse(s).is_err());
    }
    #[test]
    fn slot_tracks_endpoint_not_display_name() {
        let c = Server::parse(demo()).unwrap();
        let mut d = c.clone();
        d.name.push('a');
        assert_eq!(c.slot(), d.slot());
        d.host.push('x');
        assert_ne!(c.slot(), d.slot());
        d = c.clone();
        d.port += 1;
        assert_ne!(c.slot(), d.slot());
        d = c.clone();
        d.pin.push('x');
        assert_ne!(c.slot(), d.slot());
    }
}
