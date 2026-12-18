//! A CSV or JSON upload is queried as table "data" in a private, in-memory
//! SQLite database. A file: URL is a display name only. The UI supplies bytes.
use super::Table;
use crate::{MAX_INPUT, error, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as Cell, ValueRef},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use url::Url;

async fn download(url: Url, req: &Value) -> Result<String, String> {
    let options = &req["options"];
    if url.scheme() == "file" {
        let content = options["fileData"]
            .as_str()
            .ok_or("Select a CSV or JSON file")?;
        if content.len() > MAX_INPUT {
            return Err("File exceeds 512 KiB".into());
        }
        return Ok(content.to_owned());
    }
    let mut client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none());
    if let Some(ca) = options["caCert"].as_str().filter(|s| !s.is_empty()) {
        client = client
            .add_root_certificate(reqwest::Certificate::from_pem(ca.as_bytes()).map_err(error)?);
    }
    let mut request = client.build().map_err(error)?.get(url);
    if let Some(fields) = req["headers"].as_object() {
        for (key, value) in fields {
            request = request.header(key, value.as_str().ok_or("Invalid header")?);
        }
    }
    if let Some(user) = options["username"].as_str().filter(|s| !s.is_empty()) {
        request = request.basic_auth(user, options["password"].as_str());
    }
    let mut response = request.send().await.map_err(|e| error(e.without_url()))?;
    if !response.status().is_success() {
        return Err(format!("Download failed: {}", response.status()));
    }
    let mut content = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| error(e.without_url()))? {
        if content.len() + chunk.len() > MAX_INPUT {
            return Err("File exceeds 512 KiB".into());
        }
        content.extend_from_slice(&chunk);
    }
    String::from_utf8(content).map_err(|_| "Expected a UTF-8 data file".into())
}

struct Interrupt(Arc<AtomicBool>);

impl Drop for Interrupt {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub(super) async fn query(
    url: Url,
    req: &Value,
    sql: &str,
    rows: usize,
    discover: bool,
) -> Result<Table, String> {
    let format = text(&req["options"]["format"]);
    let format = if format.is_empty() {
        url.path().rsplit('.').next().unwrap_or_default()
    } else {
        format
    }
    .to_ascii_lowercase();
    if !matches!(format.as_str(), "csv" | "json") {
        return Err("Expected CSV or JSON. Set format for a URL without an extension.".into());
    }
    let content = download(url, req).await?;
    let sql = sql.to_owned();
    let interrupt = Interrupt(Arc::new(AtomicBool::new(false)));
    let stop = interrupt.0.clone();
    tokio::task::spawn_blocking(move || {
        let mut db = Connection::open_in_memory().map_err(error)?;
        for (limit, value) in [
            (Limit::SQLITE_LIMIT_ATTACHED, 0),
            (Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024),
            (Limit::SQLITE_LIMIT_COLUMN, 256),
            (Limit::SQLITE_LIMIT_EXPR_DEPTH, 64),
            (Limit::SQLITE_LIMIT_VDBE_OP, 100_000),
            (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 32),
        ] {
            db.set_limit(limit, value).map_err(error)?;
        }
        db.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA trusted_schema = OFF;")
            .map_err(error)?;
        let mut steps = 0u32;
        db.progress_handler(
            1000,
            Some(move || {
                steps += 1;
                steps > 50_000 || stop.load(Ordering::Acquire)
            }),
        )
        .map_err(error)?;
        let (columns, records) = parse(&format, &content)?;
        import(&mut db, &columns, records)?;
        if discover {
            let mut result = Table::new(vec!["table_name".into(), "column_name".into()], rows)?;
            for name in columns {
                if !result.push(|i| Ok(if i == 0 { json!("data") } else { json!(name) }))? {
                    break;
                }
            }
            return Ok(result);
        }
        db.execute_batch("PRAGMA query_only = ON;").map_err(error)?;
        db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Select | AuthAction::Recursive | AuthAction::Read { .. } => {
                Authorization::Allow
            }
            AuthAction::Function { function_name }
                if !function_name.eq_ignore_ascii_case("load_extension") =>
            {
                Authorization::Allow
            }
            _ => Authorization::Deny,
        }))
        .map_err(error)?;
        select(&db, &sql, rows)
    })
    .await
    .map_err(error)?
}

type Records = (Vec<String>, Vec<Vec<Cell>>);

fn parse(format: &str, content: &str) -> Result<Records, String> {
    let mut records = Vec::new();
    let mut columns = Vec::new();
    let check_size = |width: usize, count: usize| {
        if width == 0 || width > 256 || count * width > 100_000 {
            Err("Expected 1–256 columns and up to 100,000 values")
        } else {
            Ok(())
        }
    };
    if format == "csv" {
        let mut reader = csv::Reader::from_reader(content.as_bytes());
        columns.extend(reader.headers().map_err(error)?.iter().map(str::to_owned));
        check_size(columns.len(), 0)?;
        for row in reader.records() {
            check_size(columns.len(), records.len() + 1)?;
            let row = row.map_err(error)?;
            records.push(
                row.iter()
                    .map(|s| {
                        serde_json::from_str::<serde_json::Number>(s)
                            .map(|n| cell(&Value::Number(n)))
                            .unwrap_or_else(|_| Cell::Text(s.to_owned()))
                    })
                    .collect(),
            );
        }
    } else {
        let items: Vec<serde_json::Map<String, Value>> =
            serde_json::from_str(content).map_err(error)?;
        for item in &items {
            for name in item.keys() {
                if !columns.contains(name) {
                    columns.push(name.clone());
                    check_size(columns.len(), items.len())?;
                }
            }
        }
        check_size(columns.len(), items.len())?;
        for item in items {
            records.push(
                columns
                    .iter()
                    .map(|key| item.get(key).map(cell).unwrap_or(Cell::Null))
                    .collect(),
            );
        }
    }
    if columns
        .iter()
        .any(|name| name.trim().is_empty() || name.len() > 256 || name.contains('\0'))
    {
        return Err("Column names must be nonempty and up to 256 bytes".into());
    }
    Ok((columns, records))
}

fn cell(value: &Value) -> Cell {
    match value {
        Value::Null => Cell::Null,
        Value::Bool(v) => Cell::Integer(i64::from(*v)),
        Value::Number(v) if v.is_i64() => Cell::Integer(v.as_i64().unwrap()),
        Value::Number(v) if v.is_f64() => Cell::Real(v.as_f64().unwrap()),
        Value::String(s) => Cell::Text(s.clone()),
        _ => Cell::Text(value.to_string()),
    }
}

fn import(db: &mut Connection, names: &[String], records: Vec<Vec<Cell>>) -> Result<(), String> {
    // Bind all cell values. Quote column identifiers independently of SQL values.
    let fields = names
        .iter()
        .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(",");
    let params = vec!["?"; names.len()].join(",");
    let transaction = db.transaction().map_err(error)?;
    transaction
        .execute(&format!("CREATE TABLE data ({fields})"), [])
        .map_err(error)?;
    {
        let mut stmt = transaction
            .prepare(&format!("INSERT INTO data VALUES ({params})"))
            .map_err(error)?;
        for record in records {
            stmt.execute(params_from_iter(record)).map_err(error)?;
        }
    }
    transaction.commit().map_err(error)
}

fn select(db: &Connection, sql: &str, limit: usize) -> Result<Table, String> {
    let mut stmt = db.prepare(sql).map_err(error)?;
    let names = stmt.column_names().map(str::to_owned).collect();
    let mut table = Table::new(names, limit)?;
    let mut rows = stmt.query([]).map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        let added = table.push(|index| {
            Ok(match row.get_ref(index).map_err(error)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(i) => json!(i),
                ValueRef::Real(f) => json!(f),
                ValueRef::Text(s) => json!(String::from_utf8_lossy(s)),
                ValueRef::Blob(b) => json!(STANDARD.encode(b)),
            })
        })?;
        if !added {
            break;
        }
    }
    Ok(table)
}
