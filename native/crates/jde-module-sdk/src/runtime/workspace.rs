//! The wire format uses byte offsets into a single UTF-8 JSON snapshot.
use super::Context;
use crate::{MAX_WORKSPACE_STATE, Request, WORKSPACE_CHUNK, json};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Chunk {
    name: String,
    revision: u64,
    chunk: String,
    last: bool,
}

impl Context<'_> {
    /// Load private state for the active trusted workspace, profile and signed module.
    /// Requires ReadProject or ReadDocuments. Returns {name, revision, value}, initially revision 0 and null.
    /// The display name is never a project identifier or an absolute path.
    pub fn workspace_load(&mut self) -> Result<Value, String> {
        let mut text = String::new();
        let mut revision = None;
        loop {
            let part: Chunk = self.typed(Request::WorkspaceLoad { offset: text.len() })?;
            if part.chunk.is_empty()
                || part.chunk.len() > WORKSPACE_CHUNK
                || text.len() + part.chunk.len() > MAX_WORKSPACE_STATE
                || revision.is_some_and(|r| r != part.revision)
            {
                return Err("invalid_reply".into());
            }
            revision = Some(part.revision);
            text.push_str(&part.chunk);
            if part.last {
                let value: Value = serde_json::from_str(&text).map_err(|_| "invalid_data")?;
                let mut result = json!({"name":part.name,"revision":part.revision});
                result["value"] = value;
                return Ok(result);
            }
        }
    }

    /// Atomically save nonsecret JSON using the last loaded revision. Returns the new revision.
    /// The value can occupy up to 8 MiB of compact JSON. On conflict reload and reconcile.
    pub fn workspace_save(&mut self, revision: u64, value: Value) -> Result<u64, String> {
        self.check_cancelled()?;
        let text = serde_json::to_string(&value).map_err(|_| "invalid_data")?;
        drop(value);
        if text.len() > MAX_WORKSPACE_STATE {
            return Err("limit_exceeded".into());
        }
        let mut offset = 0;
        loop {
            let end = text.floor_char_boundary(offset + WORKSPACE_CHUNK);
            let last = end == text.len();
            let response = self.call(Request::WorkspaceSave {
                revision,
                offset,
                chunk: text[offset..end].to_owned(),
                last,
            })?;
            if last {
                return response
                    .as_u64()
                    .filter(|r| Some(*r) == revision.checked_add(1))
                    .ok_or_else(|| "invalid_reply".into());
            }
            if !response.is_null() {
                return Err("invalid_reply".into());
            }
            offset = end;
        }
    }
}
