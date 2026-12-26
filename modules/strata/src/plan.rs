//! EXPLAIN is estimated; ANALYZE is execution and needs its own explicit consent.
use serde_json::{Value, json};
pub fn first_keyword(sql: &str) -> Result<String, String> {
    let mut rest = sql.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("--") {
            rest = after
                .split_once('\n')
                .map_or("", |(_, tail)| tail)
                .trim_start();
        } else if let Some(after) = rest.strip_prefix("/*") {
            let mut depth = 1usize;
            let mut pos = 0usize;
            let bytes = after.as_bytes();
            while pos + 1 < bytes.len() && depth > 0 {
                if &bytes[pos..pos + 2] == b"/*" {
                    depth += 1;
                    pos += 2;
                } else if &bytes[pos..pos + 2] == b"*/" {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err("invalid_sql".into());
            }
            rest = after[pos..].trim_start();
        } else {
            break;
        }
    }
    let word = rest
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    if word.is_empty() {
        Err("invalid_sql".into())
    } else {
        Ok(word)
    }
}

pub fn query(
    engine: &str,
    sql: &str,
    analyze: bool,
    buffers: bool,
    confirmed: bool,
) -> Result<(String, &'static str), String> {
    if analyze && !confirmed {
        return Err("analyze_confirmation_required".into());
    }
    let keyword = first_keyword(sql)?;
    if !matches!(
        keyword.as_str(),
        "SELECT" | "WITH" | "INSERT" | "UPDATE" | "DELETE" | "VALUES"
    ) {
        return Err("statement_cannot_be_explained".into());
    }
    Ok(match engine {
        "postgres" => (
            format!(
                "EXPLAIN (FORMAT JSON, ANALYZE {}, BUFFERS {}) {sql}",
                if analyze { "TRUE" } else { "FALSE" },
                if analyze && buffers { "TRUE" } else { "FALSE" }
            ),
            "postgres-json",
        ),
        "mysql" | "mariadb" if !analyze => (format!("EXPLAIN FORMAT=JSON {sql}"), "mysql-json"),
        "mysql" if analyze => (format!("EXPLAIN ANALYZE {sql}"), "text"),
        "mariadb" if analyze => (format!("ANALYZE FORMAT=JSON {sql}"), "mysql-json"),
        "sqlite" if !analyze => (format!("EXPLAIN QUERY PLAN {sql}"), "sqlite"),
        "sqlite" => return Err("sqlite_analyze_plan_unavailable".into()),
        // SQL Server SHOWPLAN and Oracle PLAN_TABLE have session-level side effects;
        // these must be implemented by the corresponding adapter, never faked as PostgreSQL.
        _ => return Err("plan_adapter_unavailable".into()),
    })
}

pub fn normalized(result: &crate::driver::QueryResult, format: &str, analyze: bool) -> Value {
    let raw = result
        .rows
        .first()
        .and_then(|r| r.first())
        .cloned()
        .unwrap_or(Value::Null);
    let raw = raw
        .as_object()
        .filter(|o| o.len() == 1 && o.contains_key("json"))
        .map_or_else(|| raw.clone(), |o| o["json"].clone());
    let plan = if format.ends_with("json") {
        raw.as_str()
            .and_then(|v| serde_json::from_str::<Value>(v).ok())
            .unwrap_or(raw)
    } else {
        serde_json::to_value(result).unwrap_or(Value::Null)
    };
    json!({"estimated":!analyze,"analyze":analyze,"format":format,"plan":plan,"result":result})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_never_hide_transaction_control() {
        assert_eq!(
            first_keyword("/* a /* nested */ b */ -- end\nCOMMIT").unwrap(),
            "COMMIT"
        );
        assert!(first_keyword("/*unfinished").is_err());
    }
    #[test]
    fn actual_plan_requires_explicit_consent() {
        assert!(query("postgres", "SELECT 1", true, true, false).is_err());
        let (q, _) = query("postgres", "SELECT 1", false, true, false).unwrap();
        assert!(q.contains("ANALYZE FALSE, BUFFERS FALSE"));
    }
    #[test]
    fn json_plan_unwraps_typed_projection_without_losing_the_document() {
        let result = crate::driver::QueryResult {
            rows: vec![vec![json!({"json":[{"Plan":{"Node Type":"Result"}}]})]],
            ..Default::default()
        };
        assert_eq!(
            normalized(&result, "postgres-json", false)["plan"][0]["Plan"]["Node Type"],
            "Result"
        );
    }
}
