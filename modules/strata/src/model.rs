//! Connection descriptions contain no serializable credentials.
use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}
fn timeout() -> u64 {
    30
}
fn tls_mode() -> String {
    "verify-full".into()
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub engine: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    pub database: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing)]
    pub password: String,
    #[serde(default = "yes")]
    pub read_only: bool,
    #[serde(default)]
    pub tls: TlsConfig,
    #[serde(default)]
    pub ssh: Option<SshConfig>,
    #[serde(default = "timeout")]
    pub timeout_seconds: u64,
    #[serde(default)]
    pub oracle_client_path: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TlsConfig {
    #[serde(default = "tls_mode")]
    pub mode: String,
    #[serde(default)]
    pub ca_pem: String,
    #[serde(default)]
    pub certificate_pem: String,
    #[serde(default, skip_serializing)]
    pub private_key_pem: String,
}
impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            mode: tls_mode(),
            ca_pem: String::new(),
            certificate_pem: String::new(),
            private_key_pem: String::new(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default, skip_serializing)]
    pub password: String,
    #[serde(default, skip_serializing)]
    pub private_key: String,
    pub host_key: String,
}

impl ConnectionConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.engine.as_str(),
            "postgres" | "mysql" | "mariadb" | "sqlite" | "sqlserver" | "oracle"
        ) {
            return Err("unsupported_engine".into());
        }
        for field in [&self.id, &self.name, &self.database] {
            if field.is_empty() || field.len() > 4096 || field.contains(char::is_control) {
                return Err("invalid_connection".into());
            }
        }
        if self.id.len() > 64
            || !jde_module_sdk::valid_id(&self.id)
            || self.name.len() > 160
            || self.username.len() > 255
            || self.username.contains(char::is_control)
            || self.oracle_client_path.len() > 4096
            || self.oracle_client_path.contains(char::is_control)
            || self.timeout_seconds == 0
            || self.timeout_seconds > 300
        {
            return Err("invalid_connection".into());
        }
        if self.engine != "sqlite"
            && (self.host.is_empty()
                || self.host.len() > 255
                || self.host.contains(char::is_control)
                || self.username.is_empty())
        {
            return Err("invalid_connection".into());
        }
        if !matches!(self.tls.mode.as_str(), "verify-full" | "disable") {
            return Err("invalid_tls_mode".into());
        }
        if self.tls.ca_pem.len() > 128 * 1024
            || self.tls.certificate_pem.len() > 128 * 1024
            || self.tls.private_key_pem.len() > 128 * 1024
            || self.password.len() > 8192
        {
            return Err("limit_exceeded".into());
        }
        if let Some(ssh) = &self.ssh {
            if ssh.host.is_empty()
                || ssh.host.len() > 255
                || ssh.host.contains(char::is_control)
                || ssh.username.is_empty()
                || ssh.username.len() > 255
                || ssh.username.contains(char::is_control)
                || ssh.port == 0
                || !ssh.host_key.starts_with("SHA256:")
                || ssh.host_key.len() < 20
                || ssh.host_key.len() > 128
                || ssh.host_key.contains(char::is_control)
            {
                return Err("ssh_host_key_required".into());
            }
            if ssh.password.len() > 8192 || ssh.private_key.len() > 128 * 1024 {
                return Err("limit_exceeded".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_never_serialize() {
        let c:ConnectionConfig=serde_json::from_value(serde_json::json!({"id":"a","name":"A","engine":"sqlite","database":":memory:","password":"secret","tls":{"privateKeyPem":"key"},"ssh":{"host":"host","port":22,"username":"user","password":"sshsecret","privateKey":"sshkey","hostKey":"SHA256:abcdefghijklmnop"}})).unwrap();
        let s = serde_json::to_string(&c).unwrap();
        for secret in ["secret", "sshsecret", "sshkey", "privateKeyPem", "password"] {
            assert!(!s.contains(secret));
        }
    }

    #[test]
    fn connection_ids_and_ssh_inputs_match_host_storage_bounds() {
        let valid =
            serde_json::json!({"id":"a","name":"A","engine":"sqlite","database":":memory:"});
        for id in ["../escape".to_owned(), "a".repeat(65), "has space".into()] {
            let mut value = valid.clone();
            value["id"] = serde_json::json!(id);
            let config: ConnectionConfig = serde_json::from_value(value).unwrap();
            assert!(config.validate().is_err());
        }
        let mut value = valid;
        value["ssh"] = serde_json::json!({"host":"host\nother","port":22,"username":"user","hostKey":"SHA256:abcdefghijklmnop"});
        let config: ConnectionConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());
    }
}
