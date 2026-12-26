//! Reviewed edits use bound values and a complete optimistic predicate.
use crate::catalog::{identifier, placeholder, qualified};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Deserialize, Serialize)]
pub struct Statement {
    pub sql: String,
    pub params: Vec<Value>,
}

pub fn statements(
    engine: &str,
    schema: &str,
    table: &str,
    structure: &Value,
    changes: &Value,
) -> Result<Vec<Statement>, String> {
    ensure_transactional(engine, structure)?;
    let columns = structure["columns"].as_array().ok_or("invalid_structure")?;
    let primary = columns
        .iter()
        .filter(|c| c["primaryKey"] == true)
        .filter_map(|c| c["name"].as_str())
        .collect::<Vec<_>>();
    if primary.is_empty() {
        return Err("table_has_no_primary_key".into());
    }
    let changes = changes
        .as_array()
        .filter(|c| !c.is_empty() && c.len() <= 100)
        .ok_or("invalid_changes")?;
    let target = qualified(engine, schema, table)?;
    let known = |name: &str| {
        columns
            .iter()
            .find(|c| c["name"] == name)
            .ok_or_else(|| "unknown_column".to_owned())
    };
    let mut statements = Vec::new();
    for change in changes {
        let kind = change["kind"].as_str().ok_or("invalid_changes")?;
        let mut params = Vec::new();
        let mut sql = match kind {
            "insert" | "update" => {
                let values = change["values"]
                    .as_object()
                    .filter(|v| !v.is_empty())
                    .ok_or("invalid_changes")?;
                let mut names = Vec::new();
                let mut assignments = Vec::new();
                let mut placeholders = Vec::new();
                for (name, value) in values {
                    let col = known(name)?;
                    if col["generated"] == true {
                        return Err("generated_column_read_only".into());
                    }
                    let quoted = identifier(engine, name)?;
                    let bind = bind_value(engine, col, value, &mut params)?;
                    names.push(quoted.clone());
                    placeholders.push(bind.clone());
                    assignments.push(format!("{quoted} = {bind}"));
                }
                if kind == "insert" {
                    format!(
                        "INSERT INTO {target} ({}) VALUES ({})",
                        names.join(", "),
                        placeholders.join(", ")
                    )
                } else {
                    format!("UPDATE {target} SET {}", assignments.join(", "))
                }
            }
            "delete" => format!("DELETE FROM {target}"),
            _ => return Err("invalid_change_kind".into()),
        };
        if kind != "insert" {
            let original = change["original"].as_object().ok_or("invalid_original")?;
            // Requiring all visible fields avoids deleting/updating a row whose non-key data changed.
            if columns
                .iter()
                .any(|c| c["name"].as_str().is_none_or(|n| !original.contains_key(n)))
                || primary
                    .iter()
                    .any(|name| original.get(*name).is_none_or(Value::is_null))
            {
                return Err("incomplete_original_row".into());
            }
            let mut predicates = Vec::new();
            for (name, value) in original {
                let column = known(name)?;
                predicates.push(equality(engine, column, value, &mut params)?);
            }
            sql.push_str(" WHERE ");
            sql.push_str(&predicates.join(" AND "));
        }
        if params.len() > 512
            || sql.len() > 128 * 1024
            || serde_json::to_vec(&params)
                .map_err(|_| "invalid_parameter")?
                .len()
                > 256 * 1024
        {
            return Err("query_limit_exceeded".into());
        }
        statements.push(Statement { sql, params });
    }
    Ok(statements)
}

pub(crate) fn ensure_transactional(engine: &str, safety: &Value) -> Result<(), String> {
    if matches!(engine, "mysql" | "mariadb") {
        return match safety["writeSafety"].as_str() {
            Some("transactional") => Ok(()),
            Some("non-transactional") => Err("non_transactional_table_read_only".into()),
            _ => Err("transaction_safety_unknown".into()),
        };
    }
    Ok(())
}
fn data_type(column: &Value) -> String {
    column["dataType"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase()
}

pub(crate) fn equality(
    engine: &str,
    column: &Value,
    value: &Value,
    params: &mut Vec<Value>,
) -> Result<String, String> {
    let quoted = identifier(engine, column["name"].as_str().ok_or("invalid_structure")?)?;
    if value.is_null() {
        return Ok(format!("{quoted} IS NULL"));
    }
    let bind = bind_value(engine, column, value, params)?;
    let kind = data_type(column);
    Ok(
        if engine == "oracle" && matches!(kind.as_str(), "BLOB" | "CLOB" | "NCLOB") {
            format!("DBMS_LOB.COMPARE({quoted}, {bind}) = 0")
        } else if engine == "postgres" && kind == "JSON" {
            format!("CAST({quoted} AS JSONB) = CAST({bind} AS JSONB)")
        } else {
            format!("{quoted} = {bind}")
        },
    )
}

fn bind_value(
    engine: &str,
    column: &Value,
    value: &Value,
    params: &mut Vec<Value>,
) -> Result<String, String> {
    let kind = data_type(column);
    let json_type = matches!(kind.as_str(), "JSON" | "JSONB");
    let normalized = if value.is_null() {
        Value::Null
    } else if json_type {
        // A tag distinguishes a JSON literal null from a SQL NULL. Query projection
        // tags every non-SQLNULL JSON value, including JSON strings and numbers.
        let serialized = if let Some(object) = value
            .as_object()
            .filter(|o| o.len() == 1 && o.contains_key("json"))
        {
            serde_json::to_string(&object["json"]).map_err(|_| "invalid_json_cell")?
        } else if let Some(text) = value.as_str() {
            serde_json::from_str::<Value>(text).map_err(|_| "invalid_json_cell")?;
            // SQLite and MariaDB can store JSON as text. Reformatting an original
            // value would make an unchanged row fail its optimistic predicate.
            text.to_owned()
        } else {
            serde_json::to_string(value).map_err(|_| "invalid_json_cell")?
        };
        Value::String(serialized)
    } else if let Some(object) = value.as_object() {
        if object.get("truncated") == Some(&Value::Bool(true)) {
            return Err("truncated_cell_not_editable".into());
        }
        let encoded = object
            .get("base64")
            .and_then(Value::as_str)
            .or_else(|| {
                if object.get("encoding").and_then(Value::as_str) == Some("base64") {
                    object.get("data").and_then(Value::as_str)
                } else {
                    None
                }
            })
            .ok_or("cell_type_not_editable")?;
        let binary = json!({"base64":encoded});
        crate::driver::binary_parameter(&binary)?;
        binary
    } else if value.is_boolean() || value.is_number() || value.is_string() {
        value.clone()
    } else {
        return Err("cell_type_not_editable".into());
    };
    params.push(normalized);
    let bind = placeholder(engine, params.len());
    if value.is_null() {
        return Ok(bind);
    }
    if engine == "mysql" && json_type {
        return Ok(format!("CAST({bind} AS JSON)"));
    }
    if engine != "oracle" {
        return Ok(bind);
    }
    let text = value.as_str().unwrap_or_default();
    Ok(if kind == "DATE" {
        format!("TO_DATE({bind}, 'YYYY-MM-DD HH24:MI:SS')")
    } else if kind.starts_with("TIMESTAMP") {
        let fraction = if text.contains('.') { ".FF9" } else { "" };
        if kind.contains("WITH TIME ZONE") {
            format!("TO_TIMESTAMP_TZ({bind}, 'YYYY-MM-DD HH24:MI:SS{fraction} TZH:TZM')")
        } else {
            format!("TO_TIMESTAMP({bind}, 'YYYY-MM-DD HH24:MI:SS{fraction}')")
        }
    } else if kind.starts_with("INTERVAL DAY") {
        format!("TO_DSINTERVAL({bind})")
    } else if kind.starts_with("INTERVAL YEAR") {
        format!("TO_YMINTERVAL({bind})")
    } else if matches!(kind.as_str(), "BLOB" | "CLOB" | "NCLOB") {
        format!("TO_{kind}({bind})")
    } else {
        bind
    })
}

pub fn review_value(id: &str, statements: &[Statement]) -> Value {
    json!({"reviewId":id,"statements":statements,"changes":statements.len(),"autoCommit":false})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn structure() -> Value {
        json!({"columns":[{"name":"id","primaryKey":true},{"name":"note","primaryKey":false}]})
    }
    #[test]
    fn null_predicate_and_quoted_identifiers_never_interpolate_values() {
        let s=statements("postgres","public","odd\"table",&structure(),&json!([{"kind":"update","original":{"id":4,"note":null},"values":{"note":"'); DROP TABLE orders;--"}}])).unwrap();
        assert!(s[0].sql.contains("\"odd\"\"table\""));
        assert!(s[0].sql.contains("\"note\" IS NULL"));
        assert!(!s[0].sql.contains("DROP"));
        assert_eq!(s[0].params[0], "'); DROP TABLE orders;--");
    }
    #[test]
    fn partial_or_null_identity_cannot_target_a_mutation() {
        for original in [json!({"id":1}), json!({"id":null,"note":"x"})] {
            assert!(
                statements(
                    "sqlite",
                    "main",
                    "orders",
                    &structure(),
                    &json!([{"kind":"delete","original":original}])
                )
                .is_err()
            );
        }
    }

    #[test]
    fn json_literal_null_and_sql_null_remain_distinct_bound_values() {
        let structure =
            json!({"columns":[{"name":"id","primaryKey":true},{"name":"doc","dataType":"jsonb"}]});
        let changes = json!([
            {"kind":"insert","values":{"id":1,"doc":{"json":null}}},
            {"kind":"insert","values":{"id":2,"doc":null}},
            {"kind":"update","original":{"id":1,"doc":{"json":{"a":"quoted'"}}},"values":{"doc":{"json":[1,null]}}}
        ]);
        let statements = statements("postgres", "public", "docs", &structure, &changes).unwrap();
        assert!(statements[0].params.contains(&json!("null")));
        assert!(!statements[0].params.contains(&Value::Null));
        assert!(statements[1].params.contains(&Value::Null));
        assert_eq!(statements[2].params[0], "[1,null]");
        assert!(statements[2].params.contains(&json!("{\"a\":\"quoted'\"}")));
    }

    #[test]
    fn oracle_temporal_and_lob_predicates_use_explicit_conversions() {
        let structure = json!({"columns":[{"name":"id","primaryKey":true},{"name":"created","dataType":"TIMESTAMP(6) WITH TIME ZONE"},{"name":"payload","dataType":"BLOB"}]});
        let statements=statements("oracle","USER","ITEMS",&structure,&json!([{"kind":"update","original":{"id":1,"created":"2026-01-02 03:04:05.123 +03:00","payload":{"base64":"AA=="}},"values":{"created":"2026-01-03 04:05:06 +03:00"}}])).unwrap();
        assert!(
            statements[0]
                .sql
                .contains("TO_TIMESTAMP_TZ(:1, 'YYYY-MM-DD HH24:MI:SS TZH:TZM')")
        );
        assert!(
            statements[0]
                .sql
                .contains("YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM")
        );
        assert!(
            statements[0]
                .sql
                .contains("DBMS_LOB.COMPARE(\"payload\", TO_BLOB(")
        );
        assert!(statements[0].params.contains(&json!({"base64":"AA=="})));
    }

    #[test]
    fn truncated_binary_previews_cannot_be_submitted_as_original_or_new_cells() {
        let structure =
            json!({"columns":[{"name":"id","primaryKey":true},{"name":"blob","dataType":"BLOB"}]});
        assert!(statements("oracle","USER","ITEMS",&structure,&json!([{"kind":"update","original":{"id":1,"blob":{"base64":"AA==","truncated":true,"kind":"blob"}},"values":{"blob":{"base64":"AQ=="}}}])).is_err());
    }

    #[test]
    fn nontransactional_or_unknown_mysql_storage_cannot_generate_grid_writes() {
        for safety in ["non-transactional", "unknown"] {
            let mut structure = structure();
            structure["writeSafety"] = json!(safety);
            assert!(statements("mysql","strata_test","items",&structure,&json!([{"kind":"update","original":{"id":1,"note":"old"},"values":{"note":"new"}}])).is_err());
        }
    }
}
