//! One SQLite connection owns its transaction; no implicit commit or attached files.
use crate::{
    driver::{self, Column, Driver, QueryResult},
    model::ConnectionConfig,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{
    Connection, OpenFlags,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as Cell, ValueRef},
};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Box<dyn Driver>, String> {
    config.validate()?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    if config.ssh.is_some() {
        return Err("sqlite_ssh_not_applicable".into());
    }
    let mut db = if config.database == ":memory:" {
        Connection::open_in_memory()
    } else {
        // URI parsing is deliberately absent: the selected exact file is the only database.
        if !std::path::Path::new(&config.database).is_absolute()
            || config.database.starts_with("file:")
        {
            return Err("invalid_database_path".into());
        }
        Connection::open_with_flags(
            &config.database,
            if config.read_only {
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
            } else {
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX
            },
        )
    }
    .map_err(|_| "sqlite_open_failed")?;
    db.busy_timeout(Duration::from_millis(250))
        .map_err(|_| "sqlite_configuration_failed")?;
    for (limit, value) in [
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_LENGTH, 384 * 1024),
        (Limit::SQLITE_LIMIT_COLUMN, 256),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 128 * 1024),
        (Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 512),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 128),
    ] {
        db.set_limit(limit, value)
            .map_err(|_| "sqlite_configuration_failed")?;
    }
    db.execute_batch(
        "PRAGMA trusted_schema = OFF; PRAGMA temp_store = MEMORY; PRAGMA foreign_keys = ON;",
    )
    .map_err(|_| "sqlite_configuration_failed")?;
    if config.read_only {
        db.execute_batch("PRAGMA query_only = ON")
            .map_err(|_| "sqlite_configuration_failed")?;
    }
    let readonly = config.read_only;
    db.authorizer(Some(move |ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension")
                || function_name.eq_ignore_ascii_case("writefile")
                || function_name.eq_ignore_ascii_case("readfile") =>
        {
            Authorization::Deny
        }
        AuthAction::Pragma {
            pragma_name,
            pragma_value,
        } => {
            if matches!(
                pragma_name.to_ascii_lowercase().as_str(),
                "table_info"
                    | "table_xinfo"
                    | "foreign_key_list"
                    | "index_list"
                    | "index_info"
                    | "index_xinfo"
                    | "database_list"
                    | "compile_options"
                    | "page_count"
                    | "page_size"
                    | "freelist_count"
            ) || (pragma_value.is_none()
                && matches!(
                    pragma_name.to_ascii_lowercase().as_str(),
                    "journal_mode"
                        | "foreign_keys"
                        | "query_only"
                        | "schema_version"
                        | "user_version"
                ))
            {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        AuthAction::Select
        | AuthAction::Recursive
        | AuthAction::Read { .. }
        | AuthAction::Function { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. } => Authorization::Allow,
        _ if readonly => Authorization::Deny,
        _ => Authorization::Allow,
    }))
    .map_err(|_| "sqlite_configuration_failed")?;
    Ok(Box::new(Sqlite {
        db,
        timeout: Duration::from_secs(config.timeout_seconds),
        poisoned: false,
    }))
}

struct Sqlite {
    db: Connection,
    timeout: Duration,
    poisoned: bool,
}

fn bind(value: &Value) -> Result<Cell, String> {
    if let Some(bytes) = driver::binary_parameter(value)? {
        return Ok(Cell::Blob(bytes));
    }
    Ok(match value {
        Value::Null => Cell::Null,
        Value::Bool(v) => Cell::Integer(i64::from(*v)),
        Value::Number(v) if v.as_i64().is_some() => Cell::Integer(v.as_i64().unwrap()),
        Value::Number(v) if v.as_u64().is_some() => return Err("integer_out_of_range".into()),
        Value::Number(v) if v.as_f64().is_some() => Cell::Real(v.as_f64().unwrap()),
        Value::String(v) => Cell::Text(v.clone()),
        _ => return Err("invalid_parameter".into()),
    })
}

fn execute(
    db: &Connection,
    sql: &str,
    params: &[Value],
    limit: usize,
) -> Result<QueryResult, String> {
    let values = params.iter().map(bind).collect::<Result<Vec<_>, _>>()?;
    let mut statement = db.prepare(sql).map_err(sqlite_error)?;
    if statement.parameter_count() != params.len() {
        return Err("parameter_count_mismatch".into());
    }
    let columns = statement
        .columns()
        .map(|column| Column {
            name: column.name().into(),
            data_type: column.decl_type().unwrap_or("dynamic").into(),
        })
        .collect::<Vec<_>>();
    if columns.len() > driver::MAX_COLUMNS {
        return Err("column_limit_exceeded".into());
    }
    let readonly = statement.readonly();
    if columns.is_empty() {
        let affected = statement
            .execute(params_from_iter(values))
            .map_err(sqlite_error)?;
        return Ok(QueryResult {
            affected: affected as u64,
            ..Default::default()
        });
    }
    let mut result = QueryResult {
        columns,
        ..Default::default()
    };
    let mut rows = statement
        .query(params_from_iter(values))
        .map_err(sqlite_error)?;
    while let Some(row) = rows.next().map_err(sqlite_error)? {
        if result.rows.is_empty() {
            // SQLite may reprepare after a concurrent schema change on first step.
            result.columns = row
                .as_ref()
                .columns()
                .map(|column| Column {
                    name: column.name().into(),
                    data_type: column.decl_type().unwrap_or("dynamic").into(),
                })
                .collect();
        }
        let mut cells = Vec::with_capacity(result.columns.len());
        for i in 0..result.columns.len() {
            let cell = match row.get_ref(i).map_err(sqlite_error)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(v) => {
                    if v.unsigned_abs() > 9_007_199_254_740_991 {
                        json!(v.to_string())
                    } else {
                        json!(v)
                    }
                }
                ValueRef::Real(v) => json!(v),
                ValueRef::Text(v) => json!(String::from_utf8_lossy(v)),
                ValueRef::Blob(v) => json!({"base64":STANDARD.encode(v)}),
            };
            cells.push(cell);
        }
        if !result.push(cells, limit)? && readonly {
            break;
        }
        // Writes with RETURNING must drain to actual completion before reporting success.
    }
    drop(rows);
    if result.rows.is_empty() {
        result.columns = statement
            .columns()
            .map(|column| Column {
                name: column.name().into(),
                data_type: column.decl_type().unwrap_or("dynamic").into(),
            })
            .collect();
    }
    if !readonly {
        result.affected = db.changes();
    }
    Ok(result)
}

fn sqlite_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(
            rusqlite::ErrorCode::ReadOnly | rusqlite::ErrorCode::AuthorizationForStatementDenied,
        ) => "read_only_or_forbidden".into(),
        Some(rusqlite::ErrorCode::OperationInterrupted) => "query_cancelled".into(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            "database_busy".into()
        }
        Some(rusqlite::ErrorCode::ConstraintViolation) => "constraint_violation".into(),
        _ => "sqlite_query_failed".into(),
    }
}

impl Driver for Sqlite {
    fn is_connected(&self) -> bool {
        !self.poisoned
    }
    fn query(
        &mut self,
        sql: &str,
        params: &[Value],
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<QueryResult, String> {
        if self.poisoned {
            return Err("connection_lost".into());
        }
        driver::validate_query(sql, params, limit, cancel)?;
        let was_in_transaction = !self.db.is_autocommit();
        let deadline = Instant::now() + self.timeout;
        self.db
            .progress_handler(1000, Some(move || Instant::now() >= deadline))
            .map_err(|_| "sqlite_configuration_failed")?;
        let done = AtomicBool::new(false);
        let interrupt = self.db.get_interrupt_handle();
        let result = std::thread::scope(|scope| {
            let monitor = scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                        interrupt.interrupt();
                        break;
                    }
                    std::thread::park_timeout(Duration::from_millis(5));
                }
            });
            let result = execute(&self.db, sql, params, limit);
            done.store(true, Ordering::Release);
            monitor.thread().unpark();
            result
        });
        self.db
            .progress_handler(0, None::<fn() -> bool>)
            .map_err(|_| "sqlite_configuration_failed")?;
        // SQLite can implicitly roll back on FULL/IOERR/NOMEM/BUSY, or an
        // explicit RAISE(ROLLBACK). Never reuse that connection with Session
        // still believing a pinned transaction is open: a later write could
        // otherwise run in autocommit mode.
        if result.is_err() && was_in_transaction && self.db.is_autocommit() {
            self.poisoned = true;
        }
        if cancel.load(Ordering::Acquire)
            || Instant::now() >= deadline
            || result.as_ref().is_err_and(|e| e == "query_cancelled")
        {
            self.poisoned = true;
            return Err(if Instant::now() >= deadline {
                "query_timeout"
            } else {
                "query_cancelled"
            }
            .into());
        }
        result
    }
}
