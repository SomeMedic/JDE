//! Static contributions are visible to the host without launching third-party code.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Localized, plain text labels for the two JDE display languages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub en: String,
    pub ru: String,
}

impl Text {
    pub fn get(&self, ru: bool) -> &str {
        if ru { &self.ru } else { &self.en }
    }
}

/// A declared permission still needs a grant from the user in the active profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ReadProject,
    /// List project folders and read bounded PDF, DOC, DOCX and ODT files only.
    ReadDocuments,
    WriteProject,
    /// List project directories and read binary chunks. Separate from UTF-8 grants.
    ProjectUpload,
    /// Create folders and stage new downloads without replacing local files.
    ProjectDownload,
    Network,
    RunProcess,
    Connections,
    InvokeModule,
    /// A signed editor page with a private, bounded JSON message channel.
    Interactive,
    /// Outbound IP sockets from the sandbox, including loopback and LAN addresses.
    Outbound,
    LoopbackListener,
    /// Host-controlled Git operations in a trusted workspace, including configured
    /// hooks, signing tools and authenticated remote synchronization.
    Git,
    /// Control a local Docker daemon, including trusted Compose workloads, exec and the Buran VM.
    Containers,
    /// Access only local files independently selected and approved in JDE.
    LocalFiles,
    /// Store credentials in the host's publisher/profile-scoped vault.
    Secrets,
}

impl Permission {
    /// The stable identifier used in the manifest and protocol.
    pub fn id(&self) -> &'static str {
        match self {
            Self::ReadDocuments => "read_documents",
            Self::ReadProject => "read_project",
            Self::WriteProject => "write_project",
            Self::ProjectUpload => "project_upload",
            Self::ProjectDownload => "project_download",
            Self::Network => "network",
            Self::RunProcess => "run_process",
            Self::Connections => "connections",
            Self::InvokeModule => "invoke_module",
            Self::Interactive => "interactive",
            Self::Outbound => "outbound",
            Self::LoopbackListener => "loopback_listener",
            Self::Git => "git",
            Self::Containers => "containers",
            Self::LocalFiles => "local_files",
            Self::Secrets => "secrets",
        }
    }
}

/// Where JDE should present the command's response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    #[default]
    Message,
    Panel,
    Tab,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// Local to this module.
    pub id: String,
    pub title: Text,
    #[serde(default)]
    pub surface: Surface,
    #[serde(default)]
    pub shortcut: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub id: String,
    pub title: Text,
    /// Determines the type of the setting. Use a string, number, or boolean.
    pub default: Value,
}

fn any_version() -> String {
    "*".into()
}

/// Signed package metadata. Validate before using any identifier as a path or registering commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub protocol: u32,
    /// Semver requirement on the host JDE version.
    #[serde(default = "any_version")]
    pub jde: String,
    pub os: String,
    pub arch: String,
    pub name: Text,
    pub description: Text,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// External tools or services that must be provisioned separately.
    #[serde(default)]
    pub requires: Vec<String>,
    pub commands: Vec<Command>,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

/// Identifiers double as individual path components and are case-insensitive across profiles.
pub fn valid_id(id: &str) -> bool {
    let edge = |b: &u8| b.is_ascii_alphanumeric();
    id.len() <= 80
        && id.as_bytes().first().is_some_and(edge)
        && id.as_bytes().last().is_some_and(edge)
        && !id.contains("..")
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
}

fn label(value: &str, max_bytes: usize) -> bool {
    value.len() <= max_bytes
        && !value.trim().is_empty()
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Validate a plain-text prompt before displaying it. An empty list requests free text.
/// The label and each choice must fit in 240 UTF-8 bytes. At most 100 unique choices are allowed.
pub fn valid_prompt(title: &str, items: &[String]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    items.len() <= 100
        && label(title, 240)
        && items
            .iter()
            .all(|item| label(item, 240) && seen.insert(item.as_str()))
}

fn localized(text: &Text, limit: usize) -> bool {
    label(&text.en, limit) && label(&text.ru, limit)
}

fn shortcut(key: &str) -> bool {
    if !label(key, 64) || !key.is_ascii() {
        return false;
    }
    let lower = key.to_ascii_lowercase();
    let mut keys = lower.split('+');
    let Some(last) = keys.next_back() else {
        return false;
    };
    let mut modifiers = std::collections::BTreeSet::new();
    keys.all(|k| matches!(k, "cmd" | "ctrl" | "alt" | "shift") && modifiers.insert(k))
        && modifiers.iter().any(|&k| k != "shift")
        && !matches!(last, "cmd" | "ctrl" | "alt" | "shift")
        && !last.is_empty()
        && last
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-=[]\\;',./`".contains(&c))
}

impl Manifest {
    /// Check syntax and declaration limits before installation.
    /// The manager separately checks OS, architecture, JDE version, signature, and grants.
    pub fn validate(&self) -> Result<(), String> {
        use std::collections::BTreeSet;
        if !valid_id(&self.id) {
            return Err("Invalid module ID".into());
        }
        if self.version.len() > 96
            || semver::Version::parse(&self.version).is_err()
            || self.jde.is_empty()
            || self.jde.len() > 128
            || semver::VersionReq::parse(&self.jde).is_err()
        {
            return Err("Invalid module version or JDE requirement".into());
        }
        if self.protocol == 0 || !valid_id(&self.os) || !valid_id(&self.arch) {
            return Err("Invalid protocol or platform".into());
        }
        if !localized(&self.name, 160) || !localized(&self.description, 2048) {
            return Err("Supply a name and description in English and Russian".into());
        }
        if self.permissions.len() > 10
            || self.permissions.iter().collect::<BTreeSet<_>>().len() != self.permissions.len()
        {
            return Err("Duplicate module permission".into());
        }
        if self.requires.len() > 32
            || self.requires.iter().any(|tool| !label(tool, 128))
            || self.requires.iter().collect::<BTreeSet<_>>().len() != self.requires.len()
        {
            return Err("Invalid or duplicate external requirement".into());
        }
        if self.commands.is_empty() || self.commands.len() > 128 || self.settings.len() > 128 {
            return Err("Expected 1–128 commands and at most 128 settings".into());
        }
        let mut commands = BTreeSet::new();
        let mut shortcuts = BTreeSet::new();
        for command in &self.commands {
            if !valid_id(&command.id)
                || !commands.insert(&command.id)
                || !localized(&command.title, 160)
            {
                return Err("Invalid or duplicate module command".into());
            }
            if let Some(key) = &command.shortcut
                && (!shortcut(key) || !shortcuts.insert(key.to_ascii_lowercase()))
            {
                return Err("Invalid or duplicate keyboard shortcut".into());
            }
        }
        let mut settings = BTreeSet::new();
        for setting in &self.settings {
            let scalar = match &setting.default {
                Value::Bool(_) | Value::Number(_) => true,
                Value::String(s) => s.len() <= 4096 && !s.chars().any(char::is_control),
                _ => false,
            };
            if !valid_id(&setting.id)
                || !settings.insert(&setting.id)
                || !localized(&setting.title, 160)
                || !scalar
            {
                return Err("Invalid or duplicate module setting".into());
            }
        }
        Ok(())
    }
}
