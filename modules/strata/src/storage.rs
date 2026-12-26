//! Only validated connection descriptions and bounded SQL drafts leave process memory.
use jde_strata::model::ConnectionConfig;
use serde_json::{Value, json};

pub fn workspace(source: &Value) -> Result<Value, String> {
    if source.is_null() {
        return Ok(json!({"version":1,"connections":[],"drafts":{},"history":[]}));
    }
    if !source.is_object() || source.get("version").is_some_and(|v| v != 1) {
        return Err("unsupported_state_version".into());
    }
    let mut result = workspace(&Value::Null)?;
    if let Some(connections) = source.get("connections") {
        let list = connections.as_array().ok_or("invalid_state")?;
        if list.len() > 32 {
            return Err("connection_limit_exceeded".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        for value in list {
            let config: ConnectionConfig =
                serde_json::from_value(value.clone()).map_err(|_| "invalid_connection")?;
            config.validate()?;
            if !ids.insert(config.id.clone()) {
                return Err("duplicate_connection".into());
            }
            result["connections"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::to_value(config).map_err(|_| "invalid_connection")?);
        }
    }
    if let Some(drafts) = source.get("drafts") {
        let map = drafts.as_object().ok_or("invalid_draft")?;
        if map.len() > 64 {
            return Err("draft_limit_exceeded".into());
        }
        for (key, value) in map {
            if key.is_empty() || key.len() > 160 || key.contains(char::is_control) {
                return Err("invalid_draft".into());
            }
            // Drafts are SQL text, never arbitrary browser objects that could contain credentials.
            let sql = value.as_str().ok_or("invalid_draft")?;
            if sql.len() > 128 * 1024 || sql.contains('\0') {
                return Err("draft_limit_exceeded".into());
            }
            result["drafts"][key] = json!(sql);
        }
    }
    if serde_json::to_vec(&result)
        .map_err(|_| "invalid_state")?
        .len()
        > 384 * 1024
    {
        return Err("storage_limit_exceeded".into());
    }
    Ok(result)
}

pub fn save_connection(state: &mut Value, value: &Value) -> Result<Value, String> {
    let config: ConnectionConfig =
        serde_json::from_value(value.clone()).map_err(|_| "invalid_connection")?;
    config.validate()?;
    let encoded = serde_json::to_value(&config).map_err(|_| "invalid_connection")?;
    let mut next = state.clone();
    let list = next["connections"].as_array_mut().ok_or("invalid_state")?;
    if let Some(saved) = list.iter_mut().find(|saved| saved["id"] == config.id) {
        *saved = encoded.clone();
    } else {
        list.push(encoded.clone());
    }
    *state = workspace(&next)?;
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_never_persists_transient_connection_credentials() {
        let source = json!({"connections":[{"id":"local","name":"Local","engine":"sqlite","database":":memory:","password":"do-not-save","tls":{"privateKeyPem":"private"},"ssh":{"host":"example.test","port":22,"username":"user","password":"ssh-secret","privateKey":"key","hostKey":"SHA256:abcdefghijklmnopqr"}}],"drafts":{"query":"SELECT 1"}});
        let text = workspace(&source).unwrap().to_string();
        for secret in [
            "do-not-save",
            "private",
            "ssh-secret",
            "privateKey",
            "password",
        ] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains("SELECT 1"));
    }
    #[test]
    fn rejects_duplicate_connections_and_opaque_browser_drafts() {
        let c = json!({"id":"a","name":"A","engine":"sqlite","database":":memory:"});
        assert!(workspace(&json!({"connections":[c.clone(),c]})).is_err());
        assert!(workspace(&json!({"drafts":{"query":{"password":"never"}}})).is_err());
        assert!(workspace(&json!({"version":2})).is_err());
    }

    #[test]
    fn a_connection_over_the_limit_does_not_replace_saved_state() {
        let connections = (0..32)
            .map(|id| json!({"id":format!("db-{id}"),"name":"Local","engine":"sqlite","database":":memory:"}))
            .collect::<Vec<_>>();
        let mut state = workspace(&json!({"connections":connections})).unwrap();
        let before = state.clone();
        let extra = json!({"id":"extra","name":"Extra","engine":"sqlite","database":":memory:"});
        assert_eq!(
            save_connection(&mut state, &extra).unwrap_err(),
            "connection_limit_exceeded"
        );
        assert_eq!(state, before);
    }
}
