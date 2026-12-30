//! Only explicit connection descriptions and query text live in the active profile.
//! Bind Keychain values to the original destination as well as the connection ID.
use jde_module_sdk::{Context, Value, json, valid_id};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub auth_db: String,
    #[serde(default)]
    pub tls: bool,
    pub read_only: bool,
    #[serde(default)]
    pub has_password: bool,
}
impl Config {
    fn valid(&self) -> bool {
        let host = self.host.trim();
        valid_id(&self.id)
            && self.id.len() <= 56
            && self.port != 0
            && !host.is_empty()
            && host.len() <= 253
            && host == self.host
            && (host.parse::<std::net::IpAddr>().is_ok()
                || host.split('.').all(|l| {
                    !l.is_empty()
                        && l.len() <= 63
                        && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        && !l.starts_with('-')
                        && !l.ends_with('-')
                }))
            && !self.name.trim().is_empty()
            && [&self.name, &self.database, &self.username, &self.auth_db]
                .iter()
                .all(|s| s.len() <= 192 && !s.chars().any(char::is_control))
            && match self.engine.as_str() {
                "mongo" => self.database.len() <= 63 && self.auth_db.len() <= 63,
                "redis" => self.database.parse::<u16>().is_ok(),
                _ => false,
            }
    }
    fn key(&self) -> String {
        format!("connection.{}", self.id)
    }
    fn endpoint(&self) -> Value {
        json!([
            self.engine,
            self.host,
            self.port,
            self.username,
            self.database,
            self.auth_db,
            self.tls
        ])
    }
    fn stored_secret(&self, ctx: &mut Context<'_>) -> Result<String, String> {
        let secret = ctx
            .secret_get(self.key())
            .map_err(|_| "keychain_failed")?
            .ok_or("password_required")?;
        let v: Value = serde_json::from_str(&secret).map_err(|_| "password_required")?;
        if v["endpoint"] != self.endpoint() {
            return Err("password_required".into());
        }
        v["password"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "password_required".into())
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Workspace {
    #[serde(default)]
    connections: Vec<Config>,
    #[serde(default)]
    saved: Vec<Query>,
    #[serde(default)]
    history: Vec<Query>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Query {
    // Legacy entries only have an "at" timestamp. Keep them readable without
    // changing the stored profile until the user actually saves an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    code: String,
    database: String,
    collection: String,
    at: u64,
}
fn valid_query_id(id: &str) -> bool {
    if let Some(key) = id.strip_prefix("q-") {
        return key.len() == 24
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    // Numeric IDs preserve links to queries created before stable IDs.
    !id.starts_with('0')
        && id.bytes().all(|b| b.is_ascii_digit())
        && id
            .parse::<u64>()
            .is_ok_and(|n| (1..=9_007_199_254_740_991).contains(&n))
}
fn queries(v: &Value, max: usize) -> Result<Vec<Query>, String> {
    let entries: Vec<Query> = serde_json::from_value(v.clone()).map_err(|_| "invalid_state")?;
    if entries
        .iter()
        .any(|q| q.id.as_deref().is_some_and(|id| !valid_query_id(id)))
    {
        return Err("invalid_state".into());
    }
    if entries.len() > max
        || entries.iter().any(|q| {
            q.code.len() > 32768
                || q.name.len() > 512
                || q.database.len() > 192
                || q.collection.len() > 512
        })
    {
        return Err("limit_exceeded".into());
    }
    Ok(entries)
}
fn config(args: &Value) -> Result<Config, String> {
    let config: Config =
        serde_json::from_value(args["config"].clone()).map_err(|_| "invalid_connection")?;
    if !config.valid() {
        return Err("invalid_connection".into());
    }
    Ok(config)
}
fn supplied(args: &Value) -> Result<&str, String> {
    let v = match args.get("password") {
        None => "",
        Some(v) => v.as_str().ok_or("invalid_connection")?,
    };
    if v.len() > 1024 || v.contains('\0') {
        return Err("invalid_connection".into());
    }
    Ok(v)
}
impl Workspace {
    pub fn load(ctx: &mut Context<'_>) -> Result<Self, String> {
        let state = ctx.load("workspace")?;
        if state.is_null() {
            return Ok(Self::default());
        }
        let mut next = Self::default();
        let all: Vec<Config> =
            serde_json::from_value(state["connections"].clone()).map_err(|_| "invalid_state")?;
        if state["version"] != 1 || all.len() > 32 || all.iter().any(|c| !c.valid()) {
            return Err("invalid_state".into());
        }
        next.connections = all;
        next.saved = queries(&state["saved"], 32)?;
        next.history = queries(&state["history"], 30)?;
        Ok(next)
    }
    pub fn persist(&mut self, ctx: &mut Context<'_>, state: &Value) -> Result<(), String> {
        let next = Self {
            connections: self.connections.clone(),
            saved: queries(&state["saved"], 32)?,
            history: queries(&state["history"], 30)?,
        };
        next.write(ctx)?;
        *self = next;
        Ok(())
    }
    fn write(&self, ctx: &mut Context<'_>) -> Result<(), String> {
        let data = json!({"version":1,"connections":self.connections,"saved":self.saved,"history":self.history});
        if data.to_string().len() > 448 * 1024 {
            return Err("limit_exceeded".into());
        }
        ctx.store("workspace", data)
    }
    pub fn credentials(
        &self,
        ctx: &mut Context<'_>,
        args: &Value,
    ) -> Result<(Config, String), String> {
        let cfg = config(args)?;
        let plain = supplied(args)?;
        let password = if !plain.is_empty() || !cfg.has_password {
            plain.to_string()
        } else {
            let prev = self
                .connections
                .iter()
                .find(|c| c.id == cfg.id && c.has_password)
                .ok_or("password_required")?;
            if prev.endpoint() != cfg.endpoint() {
                return Err("password_required".into());
            }
            cfg.stored_secret(ctx)?
        };
        Ok((cfg, password))
    }
    pub fn change(
        &mut self,
        ctx: &mut Context<'_>,
        args: &Value,
        remove: bool,
    ) -> Result<Value, String> {
        let mut updated = self.connections.clone();
        let mut set = None;
        let mut forget = None;
        if remove {
            let id = args["id"].as_str().ok_or("invalid_connection")?;
            let old = updated
                .iter()
                .find(|c| c.id == id)
                .ok_or("invalid_connection")?;
            if old.has_password {
                forget = Some(old.key())
            }
            updated.retain(|c| c.id != id);
        } else {
            let mut cfg = config(args)?;
            let old = updated.iter().find(|c| c.id == cfg.id);
            let password = supplied(args)?;
            let remember = old.is_some_and(|c| c.has_password);
            cfg.has_password = !password.is_empty() || (remember && args["forgetPassword"] != true);
            if !password.is_empty() {
                set = Some((
                    cfg.key(),
                    json!({"endpoint":cfg.endpoint(),"password":password}).to_string(),
                ));
            } else if remember {
                if !cfg.has_password {
                    forget = Some(cfg.key())
                } else if old.is_none_or(|c| c.endpoint() != cfg.endpoint()) {
                    return Err("password_required".into());
                }
            }
            if let Some(slot) = updated.iter_mut().find(|c| c.id == cfg.id) {
                *slot = cfg
            } else if updated.len() < 32 {
                updated.push(cfg)
            } else {
                return Err("connection_limit".into());
            }
        }
        // Change the credential first, then persist metadata. Restore the old value
        // if the profile rejects the new state (quota, I/O error, or cancellation).
        let key = set.as_ref().map(|(key, _)| key).or(forget.as_ref());
        let previous = match key {
            Some(k) => ctx.secret_get(k.clone()).map_err(|_| "keychain_failed")?,
            None => None,
        };
        if let Some((k, value)) = &set {
            ctx.secret_store(k.clone(), value.clone())
                .map_err(|_| "keychain_failed")?
        }
        if let Some(k) = &forget {
            ctx.secret_delete(k.clone())
                .map_err(|_| "keychain_failed")?
        }
        let prior = std::mem::replace(&mut self.connections, updated);
        if let Err(e) = self.write(ctx) {
            self.connections = prior;
            if let Some(k) = key {
                match previous {
                    Some(value) => ctx.secret_store(k.clone(), value),
                    None => ctx.secret_delete(k.clone()),
                }
                .map_err(|_| "keychain_failed")?;
            }
            return Err(e);
        }
        Ok(json!({"connections":self.connections}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_secret_or_uri_in_profile() {
        let mut input = json!({"config":{"engine":"mongo","host":"db.test","port":27017,"name":"Dev","id":"dev","readOnly":true}});
        assert!(config(&input).is_ok());
        input["config"]["password"] = json!("not-for-storage");
        assert!(config(&input).is_err());
        input["config"].as_object_mut().unwrap().remove("password");
        for s in [
            "user@host",
            "db:27017",
            "a/?tls=no",
            "a,b",
            "../x",
            "a\0b",
            "a#pw",
            "",
        ] {
            input["config"]["host"] = json!(s);
            assert!(config(&input).is_err());
        }
    }
}
