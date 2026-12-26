//! Bounded driver values shared across independently implemented adapters.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_ROWS: usize = 1000;
pub const MAX_COLUMNS: usize = 256;
pub const MAX_BYTES: usize = 384 * 1024;
pub const MAX_SQL: usize = 128 * 1024;
pub const MAX_PARAMS: usize = 512;
pub const MAX_BINARY_PARAMETER: usize = 64 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub name: String,
    pub data_type: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    pub affected: u64,
    pub truncated: bool,
    #[serde(skip)]
    pub bytes: usize,
}

pub trait Driver: Send {
    /// False after an adapter discarded a physical connection whose protocol is uncertain.
    fn is_connected(&self) -> bool {
        true
    }
    fn query(
        &mut self,
        sql: &str,
        params: &[Value],
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<QueryResult, String>;
    /// Called only after Session binds a separately reviewed administrative statement to confirmation.
    fn administration(&mut self, sql: &str, cancel: &AtomicBool) -> Result<QueryResult, String> {
        self.query(sql, &[], 100, cancel)
    }
    /// Engines with session-level plan switches implement their own guarded protocol.
    fn explain(
        &mut self,
        _sql: &str,
        _analyze: bool,
        _buffers: bool,
        _cancel: &AtomicBool,
    ) -> Result<Value, String> {
        Err("plan_adapter_unavailable".into())
    }
}

pub fn validate_query(
    sql: &str,
    params: &[Value],
    limit: usize,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    if sql.trim().is_empty()
        || sql.len() > MAX_SQL
        || sql.contains('\0')
        || params.len() > MAX_PARAMS
        || limit == 0
        || limit > MAX_ROWS
    {
        return Err("query_limit_exceeded".into());
    }
    for value in params {
        if value.is_object() {
            binary_parameter(value)?;
        } else if !value.is_null()
            && !value.is_boolean()
            && !value.is_number()
            && !value.is_string()
        {
            return Err("invalid_parameter".into());
        }
    }
    if serde_json::to_vec(params)
        .map_err(|_| "invalid_parameter")?
        .len()
        > MAX_BYTES
    {
        return Err("invalid_parameter".into());
    }
    Ok(())
}

/// The only structured bind value is a bounded, canonical base64 byte sequence.
/// JSON database parameters are separately encoded as JSON text by the typed caller.
pub fn binary_parameter(value: &Value) -> Result<Option<Vec<u8>>, String> {
    let Some(object) = value.as_object() else {
        return Ok(None);
    };
    let encoded = object
        .get("base64")
        .and_then(Value::as_str)
        .ok_or("invalid_parameter")?;
    if object.len() != 1 || encoded.len() > MAX_BINARY_PARAMETER.div_ceil(3) * 4 {
        return Err("binary_parameter_limit_exceeded".into());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| "invalid_base64")?;
    if bytes.len() > MAX_BINARY_PARAMETER || STANDARD.encode(&bytes) != encoded {
        return Err("invalid_base64".into());
    }
    Ok(Some(bytes))
}

impl QueryResult {
    pub fn push(&mut self, row: Vec<Value>, limit: usize) -> Result<bool, String> {
        if self.columns.len() > MAX_COLUMNS || row.len() != self.columns.len() {
            return Err("column_limit_exceeded".into());
        }
        if self.rows.len() >= limit {
            self.truncated = true;
            return Ok(false);
        }
        if self.rows.is_empty() {
            self.bytes = serde_json::to_vec(&self.columns)
                .map_err(|_| "invalid_result")?
                .len()
                + 256;
        }
        let length = serde_json::to_vec(&row)
            .map_err(|_| "invalid_result")?
            .len()
            + 1;
        if self.bytes.saturating_add(length) > MAX_BYTES {
            self.truncated = true;
            return Ok(false);
        }
        self.bytes += length;
        self.rows.push(row);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn binary_parameters_require_exact_tag_canonical_encoding_and_size_bound() {
        assert_eq!(
            binary_parameter(&json!({"base64":"AP8="})).unwrap(),
            Some(vec![0, 255])
        );
        for value in [
            json!({"base64":"AP8=" ,"other":true}),
            json!({"base64":"AP8"}),
            json!({"base64":"@@=="}),
            json!({"json":null}),
        ] {
            assert!(binary_parameter(&value).is_err());
        }
        assert!(
            binary_parameter(&json!({"base64":STANDARD.encode(vec![0; MAX_BINARY_PARAMETER+1])}))
                .is_err()
        );
        assert!(
            validate_query(
                "SELECT ?",
                &[json!({"base64":"AA=="})],
                1,
                &AtomicBool::new(false)
            )
            .is_ok()
        );
    }
}
