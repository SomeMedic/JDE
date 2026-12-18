//! Data requests produce rectangular result sets, including column names for
//! an empty result. Never materialize an entire unbounded query in memory.
mod database;
mod file;

use crate::{MAX_BODY, Reply, error, reply, text};
use serde_json::{Value, json};
use url::Url;

struct Table {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    remaining: usize,
    limit: usize,
    truncated: bool,
    affected: u64,
}

impl Table {
    fn new(columns: Vec<String>, limit: usize) -> Result<Self, String> {
        let header = serde_json::to_vec(&columns).map_err(error)?.len() + 128;
        if header >= MAX_BODY || columns.len() > 1024 {
            return Err("Result columns exceed the display limit".into());
        }
        Ok(Self {
            columns,
            rows: Vec::new(),
            remaining: MAX_BODY - header,
            limit,
            truncated: false,
            affected: 0,
        })
    }

    // Decode lazily so repeating a large value across many columns cannot
    // expand into an unbounded allocation before we notice the result limit.
    fn push(
        &mut self,
        mut value: impl FnMut(usize) -> Result<Value, String>,
    ) -> Result<bool, String> {
        if self.rows.len() == self.limit || self.truncated {
            self.truncated = true;
            return Ok(false);
        }
        let mut row = Vec::with_capacity(self.columns.len());
        let mut size = 2;
        for index in 0..self.columns.len() {
            let item = value(index)?;
            size += serde_json::to_vec(&item).map_err(error)?.len() + 1;
            if size > self.remaining {
                self.truncated = true;
                return Ok(false);
            }
            row.push(item);
        }
        self.remaining -= size;
        self.rows.push(row);
        Ok(true)
    }

    fn finish(self) -> Reply {
        let body = json!({
            "columns":self.columns, "rows":self.rows,
            "truncated":self.truncated, "affected":self.affected,
        });
        reply(
            200,
            "OK",
            json!({"content-type":"application/json"}),
            body.to_string(),
        )
    }
}

pub(super) async fn query(req: &Value, emit: &mut dyn FnMut(Value)) -> Reply {
    let url = Url::parse(text(&req["url"])).map_err(|_| "Invalid data source URL")?;
    let options = &req["options"];
    let rows = options["maxRows"].as_u64().unwrap_or(1000).clamp(1, 10000) as usize;
    let sql = text(&req["body"]).trim();
    let discover = options["discover"] == true;
    if !discover && (sql.is_empty() || sql.len() > 64 * 1024 || sql.contains('\0')) {
        return Err("Provide a single SQL query up to 64 KiB".into());
    }
    let table = match url.scheme() {
        "postgres" | "postgresql" | "mysql" => {
            database::query(&url, options, sql, rows, discover, emit).await?
        }
        "file" | "http" | "https" => file::query(url, req, sql, rows, discover).await?,
        _ => return Err("Use postgresql://, mysql://, file:, http:// or https://".into()),
    };
    table.finish()
}

#[cfg(test)]
mod tests;
